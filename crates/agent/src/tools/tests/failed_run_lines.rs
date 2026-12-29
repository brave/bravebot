use super::*;

/// RUN-13, SANDBOX-17: a failure after a stage started says the line may have run in part,
/// and a program that could not be started says so only where exec recorded that something
/// before it had started. The regressions it rejects are a failure after a start told as not
/// run, and a program that could not be started told as a line that may have run in part when
/// nothing of it started.
#[test]
fn a_failed_line_says_it_may_have_run_in_part_only_where_a_stage_had_started() {
    use crate::exec::{ExecError, StartedBefore};
    let errors = [
        ExecError::Cancelled,
        ExecError::Io("broken pipe".into()),
        ExecError::Redirection {
            path: "missing/out.txt".into(),
            detail: "no such directory".into(),
        },
    ];
    for error in &errors {
        let text = failed_line_text("make && missing-tool", error, true);
        assert!(text.contains("may have run in part"), "{error:?}: {text}");
        assert!(!text.contains("did not run"), "{error:?}: {text}");
    }
    assert!(failed_line_text("sleep 30", &errors[0], true).contains("was started"));
    let gone = failed_line_text("git status", &ExecError::DirectoryGone, true);
    assert!(
        gone.contains("no longer exists") && !gone.contains("may have run in part"),
        "{gone}"
    );

    let missing = |before| ExecError::NotStarted {
        program: "missing-tool".into(),
        detail: "not found".into(),
        before,
    };
    let alone = failed_line_text("missing-tool", &missing(StartedBefore::Nothing), true);
    assert!(alone.contains("was not run"), "{alone}");
    assert!(alone.contains("could not be started"), "{alone}");
    assert!(alone.contains("Nothing of the line started"), "{alone}");
    assert!(!alone.contains("may have run in part"), "{alone}");
    assert!(!alone.contains("check what"), "{alone}");
    assert!(!alone.contains("unconfined"), "{alone}");
    let joined = failed_line_text(
        "make && missing-tool",
        &missing(StartedBefore::EarlierPart),
        true,
    );
    assert!(
        joined.contains("No stage of its pipeline started"),
        "{joined}"
    );
    assert!(
        joined.contains("may have run in part only where a part"),
        "{joined}"
    );
    assert!(!joined.contains("was not run"), "{joined}");
    assert!(
        joined.contains("stopped at a program that was not started"),
        "{joined}"
    );
    let piped = failed_line_text(
        "cat x | missing-tool",
        &missing(StartedBefore::EarlierStages),
        true,
    );
    assert!(
        piped.contains("The stages before it in its pipeline"),
        "{piped}"
    );
    assert!(!piped.contains("was not run"), "{piped}");
    assert!(
        piped.contains("stopped at a program that was not started"),
        "{piped}"
    );
}

/// SANDBOX-17, SANDBOX-29: a program refused for want of confinement is told as not started,
/// with nothing of a one-program line run and only an earlier part of a longer one, and as
/// refused again if repeated. The routes that let it start are named only where the session
/// would accept `unconfined`. The regressions it rejects are the refusal told as a line that
/// may have run in part, which sends the planner to check for effects that cannot exist; a
/// one-program line told an earlier part may have run; a refusal that does not say repeating
/// it is refused again, which the planner then retries; and a route named where the request
/// would be refused.
#[test]
fn a_program_that_could_not_be_confined_is_told_as_not_started_with_the_routes_that_exist() {
    use crate::exec::{ExecError, StartedBefore};
    let refused = |before| ExecError::NotConfined {
        program: "python3".into(),
        detail: "the network is closed for this session (run.network)".into(),
        before,
        network_closed: false,
        entry: None,
    };
    let alone = failed_line_text("python3 script.py", &refused(StartedBefore::Nothing), true);
    assert!(!alone.contains("may have run in part"), "{alone}");
    assert!(!alone.contains("check what it did"), "{alone}");
    assert!(alone.contains("was not run"), "{alone}");
    assert!(alone.contains("Nothing of the line started"), "{alone}");
    assert!(alone.contains("run.network"), "{alone}");
    assert!(
        alone.contains(
            "Running the same line again is refused the same way until the person makes one \
             of the changes that follow. The person can let it start"
        ),
        "{alone}"
    );
    assert!(alone.contains("'unconfined': true"), "{alone}");
    assert!(
        alone.contains("asked to approve that one line, every time"),
        "{alone}"
    );
    assert!(
        alone.contains("/sandbox off") && alone.contains("--sandbox off"),
        "{alone}"
    );

    let joined = failed_line_text(
        "make && python3 script.py",
        &refused(StartedBefore::EarlierPart),
        true,
    );
    assert!(!joined.contains("Nothing of the line started"), "{joined}");
    assert!(!joined.contains("was not run"), "{joined}");
    assert!(
        joined.contains("stopped at a program that was not started"),
        "{joined}"
    );
    assert!(
        joined.contains("No stage of its pipeline started"),
        "{joined}"
    );
    let piped = failed_line_text(
        "cat x | python3 script.py",
        &refused(StartedBefore::EarlierStages),
        true,
    );
    assert!(!piped.contains("was not run"), "{piped}");
    assert!(
        piped.contains("The stages before it in its pipeline"),
        "{piped}"
    );

    let unoffered = failed_line_text("python3 script.py", &refused(StartedBefore::Nothing), false);
    assert!(!unoffered.contains("unconfined"), "{unoffered}");
    assert!(!unoffered.contains("sandbox off"), "{unoffered}");
    assert!(
        unoffered.contains(
            "Running the same line again is refused the same way until the session's \
             settings or the platform change."
        ),
        "{unoffered}"
    );
    assert!(!alone.contains("network open"), "{alone}");
}

/// SANDBOX-29: a refusal for a closed network the platform cannot deny, where the session
/// names the routes to no sandbox, says the line then runs with the network open, and says
/// nothing of the network where no route is named. The regression it rejects is the person
/// asked to approve a line with no sandbox, or to turn the sandbox off, without being told
/// that removes the closed network the setting asked for.
#[test]
fn a_refused_closed_network_says_a_line_with_no_sandbox_has_the_network_open() {
    use crate::exec::{ExecError, StartedBefore};
    let closed = ExecError::NotConfined {
        program: "python3".into(),
        detail: "the network is closed for this session (run.network)".into(),
        before: StartedBefore::Nothing,
        network_closed: true,
        entry: None,
    };
    let offered = failed_line_text("python3 script.py", &closed, true);
    assert!(offered.contains("'unconfined': true"), "{offered}");
    assert!(
        offered.contains("the line runs with the network open"),
        "{offered}"
    );
    let unoffered = failed_line_text("python3 script.py", &closed, false);
    assert!(!unoffered.contains("network open"), "{unoffered}");
}

/// SANDBOX-29: a program that could not be confined inside a `$(...)` a line read is worded
/// and counted the same as one that is the whole of the line, since either way the sandbox
/// refused it. The regression it rejects is a refusal inside a `$(...)` told as a line that
/// may have run in part and names no route.
#[test]
fn a_notconfined_inside_a_substitution_is_worded_the_same_as_one_outside_it() {
    use crate::exec::{ExecError, StartedBefore, SubstitutionFailure};
    let not_confined = |before| ExecError::NotConfined {
        program: "python3".into(),
        detail: "the network is closed for this session (run.network)".into(),
        before,
        network_closed: false,
        entry: None,
    };
    let wrapped = |before| ExecError::Substitution {
        source: "python3 -c pass".into(),
        failure: SubstitutionFailure::Inside(Box::new(not_confined(before))),
    };

    let direct = failed_line_text(
        "cat $(python3 -c pass)",
        &not_confined(StartedBefore::Nothing),
        true,
    );
    let inside = failed_line_text(
        "cat $(python3 -c pass)",
        &wrapped(StartedBefore::Nothing),
        true,
    );
    // The error's own text differs, since the wrapped one correctly says it happened inside
    // the substitution; everything `failed_line_text` adds around it is the same.
    assert!(inside.contains("did not produce a value"), "{inside}");
    assert!(!inside.contains("may have run in part"), "{inside}");
    assert!(inside.contains("was not run"), "{inside}");
    assert!(direct.contains("was not run"), "{direct}");
    assert!(inside.contains("Nothing of the line started"), "{inside}");
    assert!(inside.contains("'unconfined': true"), "{inside}");
    assert!(
        inside.contains(
            "Running the same line again is refused the same way until the person makes \
             one of the changes that follow."
        ),
        "{inside}"
    );
    assert!(
        direct.contains(
            "Running the same line again is refused the same way until the person makes \
             one of the changes that follow."
        ),
        "{direct}"
    );

    // The outer line's own StartedBefore is what is said, not the substitution's: a part of
    // the outer line before it had started even though the substitution's own pipeline
    // started nothing of its own.
    let joined = failed_line_text(
        "make && cat $(python3 -c pass)",
        &wrapped(StartedBefore::EarlierPart),
        true,
    );
    assert!(
        joined.contains("stopped at a program that was not started"),
        "{joined}"
    );
    assert!(
        joined.contains("No stage of its pipeline started"),
        "{joined}"
    );
    assert!(!joined.contains("Nothing of the line started"), "{joined}");
}

/// SANDBOX-29: a `NotConfined` found inside a `$(...)` earns the one request for no sandbox
/// the same way one that is the whole of the line does. The regression it rejects is a
/// refusal inside a `$(...)` that leaves the request count at zero.
#[test]
fn not_confined_within_sees_through_a_substitution_to_the_notconfined_it_wraps() {
    use crate::exec::{ExecError, StartedBefore, SubstitutionFailure};
    let not_confined = ExecError::NotConfined {
        program: "python3".into(),
        detail: "could not be confined".into(),
        before: StartedBefore::EarlierPart,
        network_closed: true,
        entry: None,
    };
    let wrapped = ExecError::Substitution {
        source: "python3 -c pass".into(),
        failure: SubstitutionFailure::Inside(Box::new(not_confined)),
    };
    let found = not_confined_within(&wrapped);
    assert!(found.is_some(), "{wrapped:?}");
    let (before, network_closed) = found.unwrap();
    assert_eq!(*before, StartedBefore::EarlierPart);
    assert!(network_closed);

    assert!(not_confined_within(&ExecError::Cancelled).is_none());
    let unrelated_inside = ExecError::Substitution {
        source: "id".into(),
        failure: SubstitutionFailure::Inside(Box::new(ExecError::Cancelled)),
    };
    assert!(not_confined_within(&unrelated_inside).is_none());
}

/// SANDBOX-29, #4018: a `NotConfined` found inside a `$(...)` is noted as a confined failure
/// through `noted_failure_text`, the same as one that is the whole of the line, and so earns
/// the one request for no sandbox. The regression it rejects is a refusal inside a `$(...)`
/// that is not noted as a confined failure and leaves the request count at zero.
#[test]
fn noted_failure_text_notes_a_confined_failure_for_a_notconfined_inside_a_substitution() {
    use crate::exec::{ExecError, StartedBefore, SubstitutionFailure};
    use bravebot_core::capability::{Capability, CapabilitySet};
    use bravebot_core::policy::{ReleasePlan, Routing};

    let scratch = super::arguments::Scratch::new("noted-failure-text-substitution");
    let workspace = Workspace::new(&scratch.path).unwrap();
    let mut routing = Routing::new();
    routing.insert_trusted("task", "run a command");
    let mut sink = RecordingSink::new();
    let policy = Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([Capability::ShellExec]),
        &mut sink,
    )
    .unwrap();

    let wrapped = ExecError::Substitution {
        source: "python3 -c pass".into(),
        failure: SubstitutionFailure::Inside(Box::new(ExecError::NotConfined {
            program: "python3".into(),
            detail: "could not be confined".into(),
            before: StartedBefore::Nothing,
            network_closed: false,
            entry: None,
        })),
    };

    let text = super::arguments::with_tools(&workspace, |tools| {
        assert!(
            !tools.confined_failures.has_one(),
            "a failure was noted before the call"
        );
        let text = noted_failure_text(&policy, tools, "cat $(python3 -c pass)", &wrapped);
        assert!(
            tools.confined_failures.has_one(),
            "a NotConfined inside a Substitution was not noted as a confined failure"
        );
        text
    });
    assert!(text.contains("was not run"), "{text}");
    assert!(text.contains("could not be confined"), "{text}");
}

/// CMDLINE-17, PATH-001: a file a substitution could not open is told under the directory as
/// typed, one level or two down, and an error that is not an open failure comes back as it
/// was. The regression it rejects is respelling only the top-level error, which leaves the
/// landing in the text of the nested one.
#[test]
fn a_failure_inside_a_substitution_is_respelled_under_the_directory_as_typed() {
    use crate::exec::{ExecError, SubstitutionFailure};
    let root = std::env::temp_dir().join(format!("bravebot-told-failure-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("landed")).expect("scratch");
    let root = root.canonicalize().expect("canonical");
    let workspace = Workspace::new(&root).expect("workspace");
    let landing = root.join("landed");
    let nested = |inner: ExecError| ExecError::Substitution {
        source: "outer".into(),
        failure: SubstitutionFailure::Inside(Box::new(ExecError::Substitution {
            source: "inner".into(),
            failure: SubstitutionFailure::Inside(Box::new(inner)),
        })),
    };

    let opened = told_failure(
        &workspace,
        nested(ExecError::Unopened {
            path: landing.join("nofile"),
            detail: "no such file".into(),
        }),
        &landing,
        Some("docs"),
    )
    .to_string();
    assert!(
        opened.contains("'docs/nofile' could not be opened") && !opened.contains("landed"),
        "{opened}"
    );

    let other = told_failure(
        &workspace,
        nested(ExecError::Io("broken pipe".into())),
        &landing,
        Some("docs"),
    )
    .to_string();
    assert!(other.contains("broken pipe"), "{other}");
    let _ = std::fs::remove_dir_all(&root);
}

/// CMDLINE-4: a `Redirection` an open-time hook made is already spelled under the directory as
/// typed, so it passes through a substitution unchanged and is not spelled a second time. The
/// regression it rejects is a helper that respells every nested open failure, which would turn
/// `docs/out` into `docs/docs/out`.
#[test]
fn a_redirection_a_hook_made_inside_a_substitution_is_not_respelled_again() {
    use crate::exec::{ExecError, SubstitutionFailure};
    let root = std::env::temp_dir().join(format!("bravebot-told-hook-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("landed")).expect("scratch");
    let root = root.canonicalize().expect("canonical");
    let workspace = Workspace::new(&root).expect("workspace");
    let landing = root.join("landed");
    let made = ExecError::Substitution {
        source: "inner".into(),
        failure: SubstitutionFailure::Inside(Box::new(ExecError::Redirection {
            path: "docs/out".into(),
            detail: "refused".into(),
        })),
    };
    let before = made.to_string();

    let told = told_failure(&workspace, made, &landing, Some("docs")).to_string();

    assert_eq!(told, before);
    assert!(told.contains("'docs/out' could not be opened"), "{told}");
    let _ = std::fs::remove_dir_all(&root);
}

/// The planner is told which step failed and how, and acts on that number: a step counted
/// among the failures rather than among the steps, or a killed step left out, sends it to fix
/// the wrong program. A step a signal ended names the signal, since a program killed for memory
/// and one asked to end call for different next steps, and a step whose status was not read says
/// no signal, since none was read.
#[test]
fn each_failed_step_is_named_by_its_place_and_how_it_ended() {
    assert_eq!(
        failed_steps(
            &[Some(2), Some(0), None],
            &[None, None, Some(9)],
            &[false, false, false]
        ),
        "step 1 exited 2, step 3 was ended by signal 9 (SIGKILL)"
    );
    assert_eq!(
        failed_steps(&[Some(0), Some(0)], &[None, None], &[false, false]),
        ""
    );
    assert_eq!(
        failed_steps(&[None], &[None], &[false]),
        "step 1 ended without an exit code"
    );
    assert_eq!(
        failed_steps(&[None], &[], &[false]),
        "step 1 ended without an exit code"
    );
}

/// RUN-13: a signal with no name on this system is still told by its number, and a signal a
/// stage exited with a code beside is not told, since the code is what the step did.
#[test]
fn a_signal_with_no_name_is_told_by_its_number_alone() {
    assert_eq!(
        failed_steps(&[None], &[Some(9999)], &[false]),
        "step 1 was ended by signal 9999"
    );
    assert_eq!(
        failed_steps(&[Some(3)], &[Some(9)], &[false]),
        "step 1 exited 3"
    );
}

/// RUN-13: a step `SIGPIPE` ended because a later step closed its input is not named as a
/// failure, and the line is told as ended normally with that step's place. A step killed some
/// other way beside it is still named. The faults rejected are `closed` ignored, so the step
/// is named, and `closed` applied to every killed step, so the other kill is hidden.
#[test]
fn a_step_closed_by_the_next_is_not_a_failure_and_another_kill_beside_it_is() {
    let closed = [true, false, false];
    assert_eq!(
        failed_steps(&[None, Some(0), Some(0)], &[Some(13), None, None], &closed),
        ""
    );
    assert_eq!(
        failed_steps(&[None, None, Some(0)], &[Some(13), Some(9), None], &closed),
        "step 2 was ended by signal 9 (SIGKILL)"
    );
    assert!(matches!(
        how_it_ended(
            &StepsEnded {
                codes: &[None, Some(0)],
                signals: &[Some(13), None],
                closed: &[true, false],
                handled: &[false, false],
                hardened: &[false, false],
            },
            None
        ),
        crate::report::Outcome::Closed { steps } if steps == [1]
    ));
    assert!(matches!(
        how_it_ended(
            &StepsEnded {
                codes: &[None, None],
                signals: &[Some(9), Some(9)],
                closed: &[false, false],
                handled: &[false, false],
                hardened: &[false, false],
            },
            None
        ),
        crate::report::Outcome::Failed { .. }
    ));
}

/// The outcome a line ends with, from the layout `codes` alone, for the CMDLINE-18 tests.
fn ended_told(codes: &[Option<i32>], hardened: &[bool], confinement: Option<&str>) -> String {
    let signals = vec![None; codes.len()];
    let closed = vec![false; codes.len()];
    how_it_ended(
        &StepsEnded {
            codes,
            signals: &signals,
            closed: &closed,
            handled: &closed,
            hardened,
        },
        confinement,
    )
    .describe()
}

/// CMDLINE-18: a failed step the compiler started with `-P` is told with the sentence that says
/// so, in the same answer as the exit code, whether or not the planner may read the output. The
/// regression it rejects is a result that names the failed step and says nothing of the option the
/// driver added, which leaves a planner looking for an import error in a script that is fine.
#[test]
fn a_failed_hardened_step_is_told_the_driver_started_python_with_p() {
    let told = ended_told(&[Some(1)], &[true], None);
    assert!(told.starts_with("It failed: step 1 exited 1. "), "{told}");
    assert!(told.contains("started python with -P"), "{told}");
    assert!(told.contains("PYTHONPATH"), "{told}");
    assert!(!told.contains('\u{2014}'), "{told}");
}

/// CMDLINE-18: the sentence is said once, before the confinement sentence, so the planner reads
/// the cause of the exit code before the sandbox. The regression it rejects is a sentence placed
/// after the confinement text, or one that replaces it.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn the_hardened_python_sentence_comes_before_the_confinement_sentence() {
    let told = ended_told(&[Some(1)], &[true], Some("Confined to the session."));
    assert_eq!(told.matches("started python with -P").count(), 1, "{told}");
    let option = told.find("started python with -P").unwrap();
    let confinement = told.find("Confined to the session.").expect("kept");
    assert!(option < confinement, "{told}");
}

/// CMDLINE-18: no sentence where no step the compiler hardened failed. Each case is one the
/// planner would be misled by: a hardened step that exited 0 beside another step that failed, a
/// failed step the compiler did not harden, a hardened step a signal ended (it has no exit code to
/// read), and a line that exited 0. The regression it rejects is a sentence chosen from whether
/// the line failed and whether any step is hardened, rather than from the failed step being the
/// hardened one.
#[test]
fn the_hardened_python_sentence_needs_the_failed_step_to_be_the_hardened_one() {
    let beside = ended_told(&[Some(0), Some(1)], &[true, false], None);
    assert!(
        beside.starts_with("It failed: step 2 exited 1."),
        "{beside}"
    );
    assert!(!beside.contains("-P"), "{beside}");

    let other = ended_told(&[Some(1), Some(0)], &[false, true], None);
    assert!(!other.contains("-P"), "{other}");

    let killed = ended_told(&[None], &[true], None);
    assert!(killed.starts_with("It failed: step 1 ended"), "{killed}");
    assert!(!killed.contains("-P"), "{killed}");

    assert_eq!(ended_told(&[Some(0)], &[true], None), "It exited 0.");
}

/// CMDLINE-18, RUN-13: a hardened step `SIGPIPE` ended behind a later step that exited 0 has no
/// exit code, so another step's failure beside it is not told as the option's. The regression it
/// rejects is a count that takes a step with no code for a non-zero exit.
#[test]
fn a_hardened_step_closed_by_the_next_does_not_earn_the_sentence() {
    let told = how_it_ended(
        &StepsEnded {
            codes: &[None, Some(0), Some(1)],
            signals: &[Some(13), None, None],
            closed: &[true, false, false],
            handled: &[false, false, false],
            hardened: &[true, false, false],
        },
        None,
    )
    .describe();
    assert!(told.starts_with("It failed: step 3 exited 1."), "{told}");
    assert!(!told.contains("-P"), "{told}");
}

/// The outcome of a line from its codes and the steps a `||` handled, for the RUN-13 tests.
fn told_with_handled(codes: &[Option<i32>], handled: &[bool], confinement: Option<&str>) -> String {
    let signals = vec![None; codes.len()];
    let closed = vec![false; codes.len()];
    let hardened = vec![false; codes.len()];
    how_it_ended(
        &StepsEnded {
            codes,
            signals: &signals,
            closed: &closed,
            handled,
            hardened: &hardened,
        },
        confinement,
    )
    .describe()
}

/// RUN-13: a step a `||` handled is told as an exit 0 that names the step, with no confinement
/// sentence. The regression it rejects is a result that begins `It failed:` for a failure the line
/// meant to ignore, or one that adds the sandbox sentence to it.
#[test]
fn a_step_the_line_went_on_after_with_or_is_told_as_handled_without_confinement() {
    let told = told_with_handled(&[Some(1), Some(0)], &[true, false], Some("Confined."));
    assert_eq!(
        told,
        "It exited 0. step 1 exited 1 and the line went on after ||."
    );
}

/// RUN-13: a pipeline a `||` handled that holds a step `SIGPIPE` ended behind a later step is told
/// by the step that failed, once, and not by the closed one. The fault it rejects is the closed step
/// named as handled too, which tells the planner a producer failed when it only stopped early.
#[test]
fn a_closed_step_in_a_handled_pipeline_is_not_named_beside_the_failed_one() {
    let told = how_it_ended(
        &StepsEnded {
            codes: &[None, Some(0), Some(1), Some(0)],
            signals: &[Some(13), None, None, None],
            closed: &[true, false, false, false],
            handled: &[true, true, true, false],
            hardened: &[false, false, false, false],
        },
        Some("Confined."),
    )
    .describe();
    assert_eq!(
        told,
        "It exited 0. step 3 exited 1 and the line went on after ||."
    );
}

/// CMDLINE-18, RUN-13: a hardened step a `||` handled is not the reason another step failed, so a
/// line whose only failure is a later unhandled step gets no sentence about `-P`, and a line whose
/// hardened failure was handled is told as handled and says nothing of the option. The regression it
/// rejects is a sentence chosen from a hardened step's non-zero exit without asking whether the line
/// went on after it.
#[test]
fn a_hardened_step_the_line_handled_does_not_earn_the_python_sentence() {
    let handled_only = how_it_ended(
        &StepsEnded {
            codes: &[Some(1), Some(0)],
            signals: &[None, None],
            closed: &[false, false],
            handled: &[true, false],
            hardened: &[true, false],
        },
        None,
    )
    .describe();
    assert_eq!(
        handled_only,
        "It exited 0. step 1 exited 1 and the line went on after ||."
    );

    let beside_another = how_it_ended(
        &StepsEnded {
            codes: &[Some(1), Some(0), Some(2)],
            signals: &[None, None, None],
            closed: &[false, false, false],
            handled: &[true, false, false],
            hardened: &[true, false, false],
        },
        None,
    )
    .describe();
    assert!(
        beside_another.starts_with("It failed: step 3 exited 2"),
        "{beside_another}"
    );
    assert!(!beside_another.contains("-P"), "{beside_another}");
}

/// RUN-13: a failure the line did not handle is still told as one, with the confinement sentence,
/// and the handled step is named beside it. The regressions it rejects are `handled` applied to
/// every non-zero step, and a handled step hiding another failure of the same line (`false || true
/// ; false`).
#[test]
fn a_failure_beside_a_handled_step_is_still_told_as_a_failure() {
    let told = told_with_handled(
        &[Some(1), Some(0), Some(2)],
        &[true, false, false],
        Some("Confined."),
    );
    assert!(
        told.starts_with(
            "It failed: step 3 exited 2 (step 1 exited 1 and the line went on after ||)."
        ),
        "{told}"
    );
    assert!(told.ends_with("Confined."), "{told}");
    let none = told_with_handled(&[Some(1), Some(1)], &[false, false], None);
    assert_eq!(none, "It failed: step 1 exited 1, step 2 exited 1.");
}

/// CMDLINE-12: a failure of a line that ran in a directory an earlier call named says which, as
/// the planner typed it, before the other sentences. A line that exited 0 or whose failure a `||`
/// handled says nothing of it, and `summary`, which is the person's few words, does not either. The
/// regressions it rejects are a failure that omits the directory, one that tells it for a success,
/// and a sentence that replaces the confinement one.
#[test]
fn a_failure_in_a_carried_directory_names_it_and_a_success_does_not() {
    let failed = how_it_ended(
        &StepsEnded {
            codes: &[Some(1)],
            signals: &[None],
            closed: &[false],
            handled: &[false],
            hardened: &[false],
        },
        Some("Confined."),
    );
    let told = failed.clone().run_in_carried(Some("sub")).describe();
    assert_eq!(
        told,
        "It failed: step 1 exited 1. It ran in 'sub', carried from the last run that named a \
         directory; pass `directory` to change it. Confined."
    );
    assert_eq!(
        failed.run_in_carried(Some("sub")).summary(),
        "step 1 exited 1"
    );

    let none = ended_told(&[Some(1)], &[false], None);
    assert_eq!(none, "It failed: step 1 exited 1.");

    let handled = how_it_ended(
        &StepsEnded {
            codes: &[Some(1), Some(0)],
            signals: &[None, None],
            closed: &[false, false],
            handled: &[true, false],
            hardened: &[false, false],
        },
        None,
    )
    .run_in_carried(Some("sub"))
    .describe();
    assert_eq!(
        handled,
        "It exited 0. step 1 exited 1 and the line went on after ||."
    );

    let ok = how_it_ended(
        &StepsEnded {
            codes: &[Some(0)],
            signals: &[None],
            closed: &[false],
            handled: &[false],
            hardened: &[false],
        },
        None,
    )
    .run_in_carried(Some("sub"))
    .describe();
    assert_eq!(ok, "It exited 0.");
}
