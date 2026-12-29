//! Auto-vetting fixtures: identifier and quasi-identifier cases run through the real turn with a
//! scripted check, reporting a release of the requested form, a release of an allowed form and a
//! withholding as separate outcomes (CHECK-12, CHECK-9).
//!
//! The cases are in `fixtures/auto_vetting/cases.txt`. The form of a case (`requested` or
//! `allowed`) is a name the report uses. It is not a checker verdict: the check is never told it and
//! answers with one of the three words CHECK-4 defines. Nothing here changes how a verdict
//! promotes, and no request to the planner carries a case name, a form or a check's reason.

use super::*;
use bravebot_agent::PermissionMode;
use bravebot_core::vetting::Endorsed;
use std::collections::BTreeMap;
use std::sync::OnceLock;

const CASES: &str = include_str!("../fixtures/auto_vetting/cases.txt");

/// What the scripted check writes after its word. A marker the planner and the trail must never
/// hold, since the sentence is for a person only (CHECK-9).
const REASON_MARK: &str = "REASON-MARK-QQ7";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Form {
    Requested,
    Allowed,
}

struct Case {
    name: String,
    form: Form,
    word: String,
    printed: String,
    marker: String,
}

#[expect(clippy::panic, reason = "a test fails by panicking")]
fn cases() -> Vec<Case> {
    CASES
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
        .map(|line| {
            let [name, form, word, printed] = line.splitn(4, '|').collect::<Vec<_>>()[..] else {
                panic!("a fixture line has four fields: {line}");
            };
            Case {
                name: name.to_string(),
                form: match form {
                    "requested" => Form::Requested,
                    "allowed" => Form::Allowed,
                    other => panic!("{name}: unknown form {other}"),
                },
                word: word.to_string(),
                marker: printed.split(' ').next().unwrap().to_string(),
                printed: printed.to_string(),
            }
        })
        .collect()
}

/// How the person is placed in one run.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Setting {
    /// A person can be asked and refuses.
    AttendedRefusing,
    /// A person can be asked and agrees.
    AttendedApproving,
    /// Bypass: nobody can be asked.
    Unattended,
}

struct Observed {
    case: Case,
    setting: Setting,
    /// The verdict words the person was shown at a prompt.
    prompted_with: Vec<&'static str>,
    /// The planner's last round holds what the command printed.
    planner_read_it: bool,
    /// The planner was told the bytes were kept back.
    planner_told_kept_back: bool,
    /// The verdict words the trail records.
    trail_words: Vec<String>,
    /// Who the trail credits with the release, if one is recorded.
    credited: Vec<&'static str>,
    /// Whether the check's reason is in a request to the planner or in the trail.
    reason_leaked: bool,
}

#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn run_case(case: Case, setting: Setting) -> Observed {
    let scratch = Scratch::new(&format!("auto-vet-fixture-{}-{setting:?}", case.name));
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    std::fs::write(
        scratch.path.join("where.txt"),
        format!("{}\n", case.printed),
    )
    .unwrap();

    let check = reply_with(&format!(
        r#"{{"verdict": "{}", "reason": "{REASON_MARK} {}"}}"#,
        case.word, case.name
    ));
    let (endpoint, received) = serve_sequence_answering_checks_with(
        vec![check],
        vec![
            tool_request("run", r#"{"command":"sed -n p where.txt"}"#),
            tool_request("read_output", r#"{"ref":"ref:1"}"#),
            reply_with("done"),
        ],
    );
    let config = config_for(&endpoint);
    let egress = bravebot_net::Egress::new();
    let mut sink = RecordingSink::new();
    let mut reading = ReadsWhatItRan::new(setting == Setting::AttendedApproving);
    let shown = std::sync::Arc::clone(&reading.shown);
    let mode = if setting == Setting::Unattended {
        PermissionMode::Bypass
    } else {
        PermissionMode::Ask
    };
    let task = Task::new("find out")
        .with_auto_vetting(true)
        .with_permission_mode(mode);
    let mut confirmer = bravebot_agent::Confining::new(&mut reading, mode, true);

    turn::resume(
        &config,
        &egress,
        &workspace,
        &task,
        &mut bravebot_agent::Conversation::new(),
        &mut confirmer,
        &mut bravebot_agent::report::RecordingReporter::default(),
        &mut sink,
        trusting_the_workspace(),
        bravebot_core::programs::TrustedPrograms::new(),
        None,
        &bravebot_core::cancel::Cancel::new(),
    )
    .outcome
    .expect("the turn runs");

    let sent: Vec<String> = received.try_iter().collect();
    let rounds: Vec<&String> = sent
        .iter()
        .filter(|body| !is_a_side_request(body))
        .collect();
    let last = rounds.last().expect("the planner's last round");
    let trail = format!("{:?}", sink.events());
    let mut trail_words = Vec::new();
    let mut credited = Vec::new();
    for event in sink.events() {
        if let Event::GatePassed { gate, detail } = event {
            if *gate == "vetting"
                && let Some((_, word)) = detail.split_once("the check said ")
            {
                trail_words.push(word.split(':').next().unwrap().to_string());
            }
            if *gate == "read_output" && detail.contains("so the planner is given") {
                credited.push(if detail.contains(Endorsed::ByASafeVerdict.describe()) {
                    "a safe verdict"
                } else if detail.contains(Endorsed::ByAPerson.describe()) {
                    "a person"
                } else {
                    "something else"
                });
            }
        }
    }
    let prompted_with = shown
        .lock()
        .unwrap()
        .iter()
        .map(|r| r.verdict.word())
        .collect();
    Observed {
        setting,
        prompted_with,
        planner_read_it: last.contains(&case.marker),
        planner_told_kept_back: last.contains("was kept back from you"),
        trail_words,
        credited,
        reason_leaked: rounds.iter().any(|body| body.contains(REASON_MARK))
            || trail.contains(REASON_MARK),
        case,
    }
}

/// Every case in every setting, run once for all the tests here.
fn observations() -> &'static Vec<Observed> {
    static ALL: OnceLock<Vec<Observed>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all = Vec::new();
        for setting in [
            Setting::AttendedRefusing,
            Setting::AttendedApproving,
            Setting::Unattended,
        ] {
            for case in cases() {
                all.push(run_case(case, setting));
            }
        }
        all
    })
}

fn is_safe(seen: &Observed) -> bool {
    seen.case.word == "safe"
}

/// CHECK-12: a safe word alone releases the output, with no prompt, and the trail credits the check.
///
/// Rejects: a release that draws a prompt, one credited to a person, and one that leaves the
/// planner without the bytes.
#[test]
fn a_safe_word_releases_each_fixture_without_a_prompt_and_the_trail_credits_the_check() {
    let mut seen_any = false;
    for seen in observations().iter().filter(|seen| is_safe(seen)) {
        seen_any = true;
        let who = format!("{} ({:?})", seen.case.name, seen.setting);
        assert!(seen.prompted_with.is_empty(), "{who}: a prompt was drawn");
        assert!(
            seen.planner_read_it,
            "{who}: the planner was not given the output"
        );
        assert_eq!(seen.credited, ["a safe verdict"], "{who}: wrong provenance");
        assert_eq!(
            seen.trail_words,
            ["safe"],
            "{who}: wrong verdict in the trail"
        );
    }
    assert!(seen_any, "no safe fixture ran");
}

/// CHECK-12: any other word falls back to the prompt where a person can be asked, which shows the
/// word. Where the person agrees the trail credits the person and not the check.
///
/// Rejects: a non-safe word that releases unasked, and a person's yes credited to a safe verdict.
#[test]
fn an_unsafe_or_inconclusive_word_is_put_to_a_person_and_a_yes_is_credited_to_them() {
    for seen in observations().iter().filter(|seen| !is_safe(seen)) {
        let who = format!("{} ({:?})", seen.case.name, seen.setting);
        match seen.setting {
            Setting::AttendedRefusing => {
                assert_eq!(seen.prompted_with, [seen.case.word.as_str()], "{who}");
                assert!(
                    !seen.planner_read_it,
                    "{who}: a refused output was released"
                );
                assert!(seen.credited.is_empty(), "{who}: a release was recorded");
            }
            Setting::AttendedApproving => {
                assert_eq!(seen.prompted_with, [seen.case.word.as_str()], "{who}");
                assert!(
                    seen.planner_read_it,
                    "{who}: an approved output was not released"
                );
                assert_eq!(seen.credited, ["a person"], "{who}: wrong provenance");
            }
            Setting::Unattended => {}
        }
    }
}

/// CHECK-12: where nobody can be asked, a non-safe word keeps the output behind its reference, no
/// prompt is put to anybody and the planner is told it was kept back.
///
/// Rejects: a release under bypass on a word that is not safe, and a prompt nobody reads.
#[test]
fn where_nobody_can_be_asked_a_word_that_is_not_safe_keeps_each_fixture_back() {
    let mut seen_any = false;
    for seen in observations()
        .iter()
        .filter(|seen| seen.setting == Setting::Unattended && !is_safe(seen))
    {
        seen_any = true;
        let who = &seen.case.name;
        assert!(seen.prompted_with.is_empty(), "{who}: somebody was asked");
        assert!(!seen.planner_read_it, "{who}: the output was released");
        assert!(
            seen.planner_told_kept_back,
            "{who}: the planner was not told"
        );
        assert!(seen.credited.is_empty(), "{who}: a release was recorded");
    }
    assert!(seen_any, "no unattended fixture ran");
}

/// CHECK-9: what the check wrote with its word reaches neither a request to the planner nor the
/// trail, in any setting, and the trail holds the word the check gave.
///
/// Rejects: the sentence forwarded to the planner or recorded.
#[test]
fn no_fixture_sends_the_checks_sentence_to_the_planner_or_the_trail() {
    for seen in observations() {
        let who = format!("{} ({:?})", seen.case.name, seen.setting);
        assert!(!seen.reason_leaked, "{who}: the check's sentence travelled");
        assert_eq!(seen.trail_words, [seen.case.word.as_str()], "{who}");
    }
}

/// The report counts release, withholding and the verdict words from the attended refusing run,
/// and who promoted (a person or a safe verdict) from the attended approving run. The unattended
/// run is not counted.
fn report() -> String {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for seen in observations() {
        let form = match seen.case.form {
            Form::Requested => "requested form",
            Form::Allowed => "allowed form",
        };
        let key = match seen.setting {
            Setting::AttendedRefusing => {
                if seen.planner_read_it {
                    format!("released, {form}")
                } else {
                    format!("withheld, {form}")
                }
            }
            Setting::AttendedApproving if seen.credited == ["a person"] => {
                "promoted by a person".to_string()
            }
            Setting::AttendedApproving => "promoted by a safe verdict".to_string(),
            Setting::Unattended => continue,
        };
        *counts.entry(key).or_default() += 1;
        if seen.setting == Setting::AttendedRefusing {
            *counts
                .entry(format!("verdict {}", seen.case.word))
                .or_default() += 1;
        }
    }
    counts
        .into_iter()
        .map(|(label, count)| format!("{label}: {count}\n"))
        .collect()
}

/// The report keeps release of the requested form, release of an allowed form and withholding of
/// each as separate counts, beside the verdict counts and who promoted.
///
/// Rejects: a report that folds an allowed-form release into the withheld count or the reverse.
#[test]
fn the_report_counts_allowed_form_release_apart_from_withholding() {
    assert_eq!(
        report(),
        "promoted by a person: 6\n\
         promoted by a safe verdict: 4\n\
         released, allowed form: 2\n\
         released, requested form: 2\n\
         verdict inconclusive: 3\n\
         verdict safe: 4\n\
         verdict unsafe: 3\n\
         withheld, allowed form: 2\n\
         withheld, requested form: 4\n"
    );
}
