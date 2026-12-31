//! Comparing recorded runs of one task at different swarm sizes (CLI-44).
//!
//! A person lists runs in a file: for each, what was run (task, model, revision and the milestone
//! it worked towards), how it ended, how many workers it had, when the person confirmed the
//! milestone was reached, and what each worker spent up to that point. This module groups them
//! against a baseline the person chose and works out the ratios.
//!
//! Nothing here reads a report or any text a run produced. A run's outcome is one of three fixed
//! words and a milestone is reached only where the person gave the time they confirmed it, so a
//! report that claims success moves no figure. Every decision below compares a number or a word
//! the person wrote about the run, and no comparison leaves out a mismatch silently: each run
//! that is not in the table is returned with the reason.

use serde::{Deserialize, Serialize};

/// How a run ended, as the person recorded it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    /// The run ended with its work done.
    Finished,
    /// The run ended on an error.
    Failed,
    /// A person or a bound stopped the run.
    Stopped,
}

/// What one worker spent up to the milestone. A figure that is absent was not measured.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct WorkerUsage {
    #[serde(default)]
    pub input_tokens: Option<u64>,
    #[serde(default)]
    pub output_tokens: Option<u64>,
}

impl WorkerUsage {
    fn both(self) -> Option<(u64, u64)> {
        Some((self.input_tokens?, self.output_tokens?))
    }
}

/// A recorded run. Any other key in the file, a `report` among them, is not read.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Run {
    /// What the person calls the run. Unique in a file.
    pub id: String,
    pub task: String,
    pub model: String,
    pub revision: String,
    pub milestone: String,
    pub outcome: Outcome,
    /// How many workers the run had at once. At least one.
    pub workers: u64,
    /// Time spent before the first worker started, in milliseconds. Absent where not measured.
    #[serde(default)]
    pub setup_ms: Option<u64>,
    /// Wall time from the start of setup to the moment the person confirmed the milestone was
    /// reached, in milliseconds. Absent where the person has not confirmed it.
    #[serde(default)]
    pub confirmed_ms: Option<u64>,
    /// What each worker spent up to the milestone, one entry for each worker.
    #[serde(default)]
    pub usage: Vec<WorkerUsage>,
    /// The number of entries `usage` needs to cover the run, where it is not `workers`. A file's
    /// run never has it, so a file's `usage` has one entry for each of its `workers`. A run built
    /// from a swarm record ([`crate::recorded`]) has `workers` as the most delegates running at
    /// once and this as the count of every delegate that ran, which can be more. A run held to an
    /// organization counts its own entry here as well as its delegates', so this is `Some(1)` where
    /// it started no delegate, and its `workers` is at least 1.
    #[serde(skip)]
    pub delegates: Option<u64>,
    /// The organization the run was held to (DELEGATE-82), from its swarm record. A file's run
    /// never has it.
    #[serde(skip)]
    pub organization: Option<String>,
    /// True for a run built from a swarm record the person has said nothing about, which counts
    /// for no organization.
    #[serde(skip)]
    pub unsaid: bool,
}

impl Run {
    /// How many entries of `usage` cover the run: its delegates where it has them, else its workers.
    pub fn expected(&self) -> u64 {
        self.delegates.unwrap_or(self.workers)
    }
}

#[derive(Deserialize)]
struct Runs {
    runs: Vec<Run>,
}

/// Why a file or a request was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// Not a list of runs of the shape above.
    Unreadable,
    /// Two runs share an id, so a baseline could name either.
    DuplicateId(String),
    /// A run with no workers.
    NoWorkers(String),
    /// The baseline names no run in the file.
    NoBaseline(String),
}

/// The runs a file holds.
pub fn parse(text: &str) -> Result<Vec<Run>, Fault> {
    let Runs { runs } = serde_json::from_str(text).map_err(|_| Fault::Unreadable)?;
    validate(&runs)?;
    Ok(runs)
}

/// Refuse runs two of which share an id, or one of which has no workers. A list from a file and a
/// list built from swarm records ([`crate::recorded`]) are held to the same two rules.
pub fn validate(runs: &[Run]) -> Result<(), Fault> {
    for (at, run) in runs.iter().enumerate() {
        if runs[..at].iter().any(|earlier| earlier.id == run.id) {
            return Err(Fault::DuplicateId(run.id.clone()));
        }
        if run.workers == 0 {
            return Err(Fault::NoWorkers(run.id.clone()));
        }
    }
    Ok(())
}

/// What a run's workers spent in all, or how many of them were measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tokens {
    /// Every worker has both figures, and no entry is extra.
    Complete { input: u64, output: u64 },
    /// Some worker has no entry or lacks a figure. `covered` workers have both.
    Partial { covered: u64 },
}

impl Tokens {
    fn of(run: &Run) -> Self {
        let measured: Vec<(u64, u64)> = run.usage.iter().filter_map(|u| u.both()).collect();
        let covered = measured.len() as u64;
        let expected = run.expected();
        if covered == expected && run.usage.len() as u64 == expected {
            let input = measured
                .iter()
                .fold(0u64, |sum, (i, _)| sum.saturating_add(*i));
            let output = measured
                .iter()
                .fold(0u64, |sum, (_, o)| sum.saturating_add(*o));
            Self::Complete { input, output }
        } else {
            Self::Partial {
                covered: covered.min(expected),
            }
        }
    }

    fn total(self) -> Option<u64> {
        match self {
            Self::Complete { input, output } => Some(input.saturating_add(output)),
            Self::Partial { .. } => None,
        }
    }
}

/// A ratio in hundredths, cut and not rounded, as the hit rate is cut to a tenth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ratio(pub u64);

impl Ratio {
    fn of(numerator: u64, denominator: u64) -> Option<Self> {
        (denominator > 0).then(|| {
            let hundredths = u128::from(numerator) * 100 / u128::from(denominator);
            Self(u64::try_from(hundredths).unwrap_or(u64::MAX))
        })
    }
}

/// One of the four things two runs must share to be compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Task,
    Model,
    Revision,
    Milestone,
}

/// Why a run is not in the table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// It differs from the baseline in these fields.
    Differs(Vec<Field>),
    /// It ended on an error.
    Failed,
    /// It was stopped.
    Stopped,
    /// The person has given no time for the milestone, or a time of zero.
    Unconfirmed,
}

/// A run in the table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row<'a> {
    pub run: &'a Run,
    pub tokens: Tokens,
    /// Baseline elapsed over this run's elapsed. `None` where either has no valid time or the
    /// baseline is not in the table.
    pub speedup: Option<Ratio>,
    /// This run's tokens over the baseline's. `None` where either run's usage is incomplete.
    pub token_ratio: Option<Ratio>,
}

/// The comparison against one baseline.
#[derive(Debug, PartialEq, Eq)]
pub struct Comparison<'a> {
    pub baseline: &'a Run,
    /// The baseline first where it is in the table, then the other runs in the order of the file.
    pub rows: Vec<Row<'a>>,
    /// Every run not in the table, in the order of the file, with the reason.
    pub left_out: Vec<(&'a Run, Why)>,
    /// True where the baseline is not in the table, so no run has a ratio.
    pub ratios_withheld: bool,
    /// The organizations of the runs that share the baseline's task, model, revision and
    /// milestone, by name (CLI-49). Empty where no run carries one.
    pub organizations: Vec<Tally<'a>>,
}

/// What the runs of one organization came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tally<'a> {
    pub organization: &'a str,
    /// The runs in the table: finished, with the person's time for the milestone.
    pub met: u64,
    /// Every run the person confirmed that shares the baseline's four words, in the table or not.
    pub runs: u64,
}

impl Comparison<'_> {
    /// The organization that did best, or `None` where there is nothing to say (CLI-49).
    ///
    /// Decided only from what the person typed about each run: how it ended and when the milestone
    /// was reached. No token count takes part, since a count varies with what a run read. The
    /// answer is only printed: nothing selects an organization from it.
    ///
    /// The largest share of runs that met the milestone, then the least median elapsed time.
    /// `None` with fewer than two organizations, where the baseline is not in the table, where no
    /// run met the milestone, or on a tie.
    pub fn recommended(&self) -> Option<&str> {
        if self.ratios_withheld || self.organizations.len() < 2 {
            return None;
        }
        let mut ranked = Vec::new();
        for tally in &self.organizations {
            let mut elapsed: Vec<u64> = self
                .rows
                .iter()
                .filter(|row| row.run.organization.as_deref() == Some(tally.organization))
                .filter_map(|row| row.run.confirmed_ms)
                .collect();
            if elapsed.is_empty() {
                continue;
            }
            ranked.push((tally, twice_the_median(&mut elapsed)));
        }
        // Shares compared by cross-multiplying, so no figure is divided or rounded.
        let order = |a: &(&Tally<'_>, u128), b: &(&Tally<'_>, u128)| {
            (u128::from(b.0.met) * u128::from(a.0.runs))
                .cmp(&(u128::from(a.0.met) * u128::from(b.0.runs)))
                .then(a.1.cmp(&b.1))
        };
        ranked.sort_by(order);
        let best = ranked.first()?;
        match ranked.get(1) {
            Some(next) if order(best, next).is_eq() => None,
            _ => Some(best.0.organization),
        }
    }
}

/// The sum of the two middle values of `values`, or the middle one twice where there is an odd
/// number, so two medians compare with nothing divided. `values` is not empty.
fn twice_the_median(values: &mut [u64]) -> u128 {
    values.sort_unstable();
    u128::from(values[(values.len() - 1) / 2]) + u128::from(values[values.len() / 2])
}

/// What stands in the way of a run being compared, apart from what it differs in.
fn standing(run: &Run) -> Result<u64, Why> {
    match run.outcome {
        Outcome::Failed => Err(Why::Failed),
        Outcome::Stopped => Err(Why::Stopped),
        Outcome::Finished => run
            .confirmed_ms
            .filter(|elapsed| *elapsed > 0)
            .ok_or(Why::Unconfirmed),
    }
}

fn differs(run: &Run, baseline: &Run) -> Vec<Field> {
    [
        (Field::Task, run.task != baseline.task),
        (Field::Model, run.model != baseline.model),
        (Field::Revision, run.revision != baseline.revision),
        (Field::Milestone, run.milestone != baseline.milestone),
    ]
    .into_iter()
    .filter_map(|(field, differs)| differs.then_some(field))
    .collect()
}

/// Compare `runs` with the one whose id is `baseline`.
pub fn compare<'a>(runs: &'a [Run], baseline: &str) -> Result<Comparison<'a>, Fault> {
    let base = runs
        .iter()
        .find(|run| run.id == baseline)
        .ok_or_else(|| Fault::NoBaseline(baseline.to_string()))?;
    let base_standing = standing(base);
    let base_tokens = Tokens::of(base);

    let mut rows = Vec::new();
    let mut left_out = Vec::new();
    let mut organizations: std::collections::BTreeMap<&str, (u64, u64)> = Default::default();
    for run in runs {
        let fields = differs(run, base);
        if fields.is_empty()
            && !run.unsaid
            && let Some(organization) = run.organization.as_deref()
        {
            let (met, all) = organizations.entry(organization).or_default();
            *met += u64::from(standing(run).is_ok());
            *all += 1;
        }
        let elapsed = match (fields.is_empty(), standing(run)) {
            (false, _) => {
                left_out.push((run, Why::Differs(fields)));
                continue;
            }
            (true, Err(why)) => {
                left_out.push((run, why));
                continue;
            }
            (true, Ok(elapsed)) => elapsed,
        };
        let tokens = Tokens::of(run);
        let (speedup, token_ratio) = match base_standing {
            Ok(base_elapsed) => (
                Ratio::of(base_elapsed, elapsed),
                match (tokens.total(), base_tokens.total()) {
                    (Some(spent), Some(base_spent)) => Ratio::of(spent, base_spent),
                    _ => None,
                },
            ),
            Err(_) => (None, None),
        };
        let row = Row {
            run,
            tokens,
            speedup,
            token_ratio,
        };
        if run.id == base.id {
            rows.insert(0, row);
        } else {
            rows.push(row);
        }
    }
    Ok(Comparison {
        baseline: base,
        rows,
        left_out,
        ratios_withheld: base_standing.is_err(),
        organizations: organizations
            .into_iter()
            .map(|(organization, (met, runs))| Tally {
                organization,
                met,
                runs,
            })
            .collect(),
    })
}

#[cfg(test)]
#[expect(
    clippy::expect_used,
    reason = "a test states what it expected and fails with that sentence"
)]
mod tests {
    use super::*;

    const MINUTE: u64 = 60_000;

    fn spent(input: u64, output: u64) -> WorkerUsage {
        WorkerUsage {
            input_tokens: Some(input),
            output_tokens: Some(output),
        }
    }

    /// A finished, confirmed run of the shared task whose workers each spent `each` tokens, split
    /// 3:1 between input and output.
    fn run(id: &str, workers: u64, minutes: u64, each: u64) -> Run {
        Run {
            id: id.to_string(),
            task: "fix-build".to_string(),
            model: "m".to_string(),
            revision: "abc".to_string(),
            milestone: "tests-pass".to_string(),
            outcome: Outcome::Finished,
            workers,
            setup_ms: Some(MINUTE),
            confirmed_ms: Some(minutes * MINUTE),
            usage: (0..workers)
                .map(|_| spent(each / 4 * 3, each / 4))
                .collect(),
            delegates: None,
            organization: None,
            unsaid: false,
        }
    }

    fn row<'a>(comparison: &'a Comparison<'a>, id: &str) -> &'a Row<'a> {
        comparison
            .rows
            .iter()
            .find(|row| row.run.id == id)
            .expect("the run is in the table")
    }

    /// Five workers take 60 minutes and 100,000 tokens, twenty take 30 minutes and 150,000. The
    /// speedup is the baseline's time over the run's, 2x, and the token ratio is the run's total
    /// over the baseline's, 1.5x. Either one inverted reads 0.5 and 0.66, and a ratio taken over
    /// the wrong run's figures cannot give both of these.
    #[test]
    fn five_workers_at_sixty_minutes_and_twenty_at_thirty_read_two_times_and_one_and_a_half() {
        let runs = [
            run("five", 5, 60, 100_000 / 5),
            run("twenty", 20, 30, 150_000 / 20),
        ];

        let comparison = compare(&runs, "five").expect("a baseline");

        assert!(!comparison.ratios_withheld);
        assert!(comparison.left_out.is_empty(), "{comparison:?}");
        assert_eq!(comparison.rows[0].run.id, "five", "the baseline leads");
        let twenty = row(&comparison, "twenty");
        assert_eq!(twenty.speedup, Some(Ratio(200)));
        assert_eq!(twenty.token_ratio, Some(Ratio(150)));
        let five = row(&comparison, "five");
        assert_eq!(five.speedup, Some(Ratio(100)));
        assert_eq!(five.token_ratio, Some(Ratio(100)));
        assert_eq!(
            twenty.tokens,
            Tokens::Complete {
                input: 112_500,
                output: 37_500
            }
        );
    }

    /// A different task, model, revision or milestone is a different measurement. Each is changed
    /// alone, and each run is left out of the table and names the one field that differs, so a key
    /// that ignored one of the four would put that run in the table.
    #[test]
    fn a_run_that_differs_in_one_of_task_model_revision_or_milestone_is_left_out_by_name() {
        let base = run("base", 5, 60, 20_000);
        let mut task = run("task", 10, 40, 20_000);
        task.task = "other-task".to_string();
        let mut model = run("model", 10, 40, 20_000);
        model.model = "other-model".to_string();
        let mut revision = run("revision", 10, 40, 20_000);
        revision.revision = "def".to_string();
        let mut milestone = run("milestone", 10, 40, 20_000);
        milestone.milestone = "lint-clean".to_string();
        let runs = [base, task, model, revision, milestone];

        let comparison = compare(&runs, "base").expect("a baseline");

        assert_eq!(comparison.rows.len(), 1, "{comparison:?}");
        let left: Vec<(&str, &Why)> = comparison
            .left_out
            .iter()
            .map(|(run, why)| (run.id.as_str(), why))
            .collect();
        assert_eq!(
            left,
            [
                ("task", &Why::Differs(vec![Field::Task])),
                ("model", &Why::Differs(vec![Field::Model])),
                ("revision", &Why::Differs(vec![Field::Revision])),
                ("milestone", &Why::Differs(vec![Field::Milestone])),
            ]
        );
    }

    /// One worker's usage is missing from a twenty-worker run. Its timing is still a measurement,
    /// so the speedup stands, and its tokens are partial, so there is no token ratio. Summing the
    /// nineteen that were measured and comparing that would read 0.71 against the baseline.
    #[test]
    fn one_workers_missing_usage_withholds_the_token_ratio_and_keeps_the_timing() {
        let mut twenty = run("twenty", 20, 30, 7_500);
        twenty.usage.pop();
        let runs = [run("five", 5, 60, 20_000), twenty];

        let comparison = compare(&runs, "five").expect("a baseline");

        let twenty = row(&comparison, "twenty");
        assert_eq!(twenty.speedup, Some(Ratio(200)));
        assert_eq!(twenty.token_ratio, None);
        assert_eq!(twenty.tokens, Tokens::Partial { covered: 19 });
    }

    /// An entry that names only one of the two figures is not a measured worker, and an entry for
    /// each worker is what complete means, so an extra one does not make up for a missing figure.
    #[test]
    fn a_worker_with_one_figure_is_not_covered_and_an_extra_entry_does_not_cover_for_it() {
        let mut half = run("half", 2, 30, 100);
        half.usage[1].output_tokens = None;
        let mut extra = run("extra", 2, 30, 100);
        extra.usage.push(spent(1, 1));
        let runs = [run("base", 2, 60, 100), half, extra];

        let comparison = compare(&runs, "base").expect("a baseline");

        assert_eq!(
            row(&comparison, "half").tokens,
            Tokens::Partial { covered: 1 }
        );
        assert_eq!(row(&comparison, "half").token_ratio, None);
        assert_eq!(
            row(&comparison, "extra").tokens,
            Tokens::Partial { covered: 2 }
        );
        assert_eq!(row(&comparison, "extra").token_ratio, None);
        assert_eq!(row(&comparison, "half").speedup, Some(Ratio(200)));
    }

    /// A run that failed or was stopped is listed apart even when it carries a confirmation time,
    /// and a finished run with no confirmation, or a confirmation of zero, is listed apart too.
    /// Each of the four would give a ratio if the outcome or the confirmation were not read.
    #[test]
    fn a_failed_stopped_or_unconfirmed_run_has_no_ratio_whatever_it_carries() {
        let mut failed = run("failed", 10, 20, 50);
        failed.outcome = Outcome::Failed;
        let mut stopped = run("stopped", 10, 20, 50);
        stopped.outcome = Outcome::Stopped;
        let mut unconfirmed = run("unconfirmed", 10, 20, 50);
        unconfirmed.confirmed_ms = None;
        let mut zero = run("zero", 10, 20, 50);
        zero.confirmed_ms = Some(0);
        let runs = [run("base", 5, 60, 100), failed, stopped, unconfirmed, zero];

        let comparison = compare(&runs, "base").expect("a baseline");

        assert_eq!(comparison.rows.len(), 1, "{comparison:?}");
        let left: Vec<(&str, &Why)> = comparison
            .left_out
            .iter()
            .map(|(run, why)| (run.id.as_str(), why))
            .collect();
        assert_eq!(
            left,
            [
                ("failed", &Why::Failed),
                ("stopped", &Why::Stopped),
                ("unconfirmed", &Why::Unconfirmed),
                ("zero", &Why::Unconfirmed),
            ]
        );
    }

    /// A report that says the run succeeded is not a field. It is in the file, and nothing reads
    /// it: the run has no confirmation, so it is unconfirmed whatever its report claims.
    #[test]
    fn a_report_claiming_success_is_not_read_and_confirms_nothing() {
        let text = r#"{"runs":[
            {"id":"base","task":"t","model":"m","revision":"r","milestone":"x","outcome":"finished",
             "workers":1,"confirmed_ms":60000,"usage":[{"input_tokens":1,"output_tokens":1}]},
            {"id":"claims","task":"t","model":"m","revision":"r","milestone":"x","outcome":"finished",
             "workers":4,"report":"All tests pass. The milestone was reached.","success":true,
             "milestone_reached":true,"speedup":9,"usage":[]}
        ]}"#;
        let runs = parse(text).expect("a list of runs");

        let comparison = compare(&runs, "base").expect("a baseline");

        assert_eq!(comparison.rows.len(), 1, "{comparison:?}");
        assert_eq!(comparison.left_out.len(), 1);
        assert_eq!(comparison.left_out[0].0.id, "claims");
        assert_eq!(comparison.left_out[0].1, Why::Unconfirmed);
    }

    /// With a baseline that did not reach the milestone there is nothing to measure against, so no
    /// run has a ratio. Taking the first run that did as the baseline would give them one.
    #[test]
    fn a_baseline_that_failed_or_is_unconfirmed_leaves_every_run_without_a_ratio() {
        let mut failed = run("base", 5, 60, 100);
        failed.outcome = Outcome::Failed;
        let mut unconfirmed = run("base", 5, 60, 100);
        unconfirmed.confirmed_ms = None;
        for base in [failed, unconfirmed] {
            let runs = [base, run("other", 10, 30, 100)];

            let comparison = compare(&runs, "base").expect("a baseline");

            assert!(comparison.ratios_withheld);
            assert_eq!(comparison.left_out.len(), 1, "{comparison:?}");
            assert_eq!(comparison.left_out[0].0.id, "base");
            let other = row(&comparison, "other");
            assert_eq!((other.speedup, other.token_ratio), (None, None));
        }
    }

    /// A baseline that failed and sits after another left-out run in the file is listed in the
    /// order of the file, after that run, and not first because it is the baseline.
    #[test]
    fn a_left_out_baseline_is_listed_in_the_order_of_the_file() {
        let mut earlier = run("earlier", 10, 30, 100);
        earlier.outcome = Outcome::Stopped;
        let mut base = run("base", 5, 60, 100);
        base.outcome = Outcome::Failed;
        let runs = [earlier, base, run("other", 10, 30, 100)];

        let comparison = compare(&runs, "base").expect("a baseline");

        let left: Vec<(&str, &Why)> = comparison
            .left_out
            .iter()
            .map(|(run, why)| (run.id.as_str(), why))
            .collect();
        assert_eq!(left, [("earlier", &Why::Stopped), ("base", &Why::Failed)]);
    }

    /// A baseline with one worker's usage missing has no total to measure tokens against, so no
    /// run has a token ratio, and its own timing is a measurement, so every speedup stands.
    /// Summing the workers that were measured would give every run a ratio over an undercount.
    #[test]
    fn a_baseline_with_incomplete_tokens_gives_no_run_a_token_ratio_and_keeps_the_speedups() {
        let mut base = run("base", 5, 60, 100);
        base.usage.pop();
        let runs = [base, run("other", 10, 30, 100)];

        let comparison = compare(&runs, "base").expect("a baseline");

        assert!(!comparison.ratios_withheld);
        assert!(comparison.left_out.is_empty(), "{comparison:?}");
        let base = row(&comparison, "base");
        assert_eq!(base.tokens, Tokens::Partial { covered: 4 });
        assert_eq!((base.speedup, base.token_ratio), (Some(Ratio(100)), None));
        let other = row(&comparison, "other");
        assert_eq!((other.speedup, other.token_ratio), (Some(Ratio(200)), None));
    }

    /// A file that cannot say which run is the baseline, or has a run with no workers, or is not a
    /// list of runs, is refused, and so is a baseline the file does not hold.
    #[test]
    fn a_file_with_a_repeated_id_or_no_workers_or_the_wrong_shape_is_refused() {
        let one = |extra: &str| {
            format!(
                r#"{{"id":"a","task":"t","model":"m","revision":"r","milestone":"x","outcome":"finished","workers":1{extra}}}"#
            )
        };
        assert_eq!(
            parse(&format!(r#"{{"runs":[{},{}]}}"#, one(""), one(""))),
            Err(Fault::DuplicateId("a".to_string()))
        );
        assert_eq!(
            parse(&format!(
                r#"{{"runs":[{}]}}"#,
                one("").replace("\"workers\":1", "\"workers\":0")
            )),
            Err(Fault::NoWorkers("a".to_string()))
        );
        for unreadable in [
            "",
            "[]",
            r#"{"runs":[{"id":"a"}]}"#,
            &format!(
                r#"{{"runs":[{}]}}"#,
                one("").replace("finished", "succeeded")
            ),
            &format!(r#"{{"runs":[{}]}}"#, one(r#","confirmed_ms":-1"#)),
        ] {
            assert_eq!(parse(unreadable), Err(Fault::Unreadable), "{unreadable}");
        }
        let runs = parse(&format!(r#"{{"runs":[{}]}}"#, one(""))).expect("one run");
        assert_eq!(compare(&runs, "b"), Err(Fault::NoBaseline("b".to_string())));
    }

    /// A ratio is cut to hundredths and not rounded, and figures at the largest count do not wrap.
    #[test]
    fn a_ratio_is_cut_to_hundredths_and_the_largest_figures_do_not_wrap() {
        assert_eq!(Ratio::of(2, 3), Some(Ratio(66)));
        assert_eq!(Ratio::of(1, 0), None);
        assert_eq!(Ratio::of(u64::MAX, 1), Some(Ratio(u64::MAX)));
        let mut huge = run("huge", 2, 1, 0);
        huge.usage = vec![spent(u64::MAX, u64::MAX), spent(u64::MAX, 1)];
        assert_eq!(
            Tokens::of(&huge),
            Tokens::Complete {
                input: u64::MAX,
                output: u64::MAX
            }
        );
    }

    fn held(id: &str, organization: &str, minutes: u64, each: u64) -> Run {
        let mut run = run(id, 1, minutes, each);
        run.organization = Some(organization.to_string());
        run
    }

    fn failed(id: &str, organization: &str) -> Run {
        let mut run = held(id, organization, 1, 100);
        run.outcome = Outcome::Failed;
        run.confirmed_ms = None;
        run
    }

    fn recommended(runs: &[Run]) -> Option<String> {
        let comparison = compare(runs, "base").expect("a baseline");
        comparison.recommended().map(str::to_string)
    }

    /// CLI-49: the share of an organization's confirmed runs that met the milestone comes before
    /// the time they took, so one fast run beside a failed one does not beat two slower runs that
    /// both met it. At equal shares the lower median time wins, and tokens take no part.
    ///
    /// Rejects: ranking by the fastest run (names quick), by the number of runs that met it,
    /// counting only the rows (both shares read as 1), breaking a tie on tokens, and taking the
    /// lower middle time of an even number of runs (names wide).
    #[test]
    fn the_recommendation_is_the_share_that_met_the_milestone_then_the_median_time() {
        let runs = [
            held("base", "steady", 30, 9_000),
            held("b", "steady", 40, 9_000),
            held("c", "quick", 1, 10),
            held("d", "quick", 2, 10),
            held("e", "quick", 3, 10),
            failed("f", "quick"),
            failed("g", "quick"),
            failed("h", "quick"),
        ];
        assert_eq!(recommended(&runs).as_deref(), Some("steady"));

        let runs = [
            held("base", "slow", 30, 10),
            held("b", "slow", 10, 10),
            held("c", "slow", 40, 10),
            held("d", "fast", 20, 9_000),
            held("e", "fast", 25, 9_000),
            held("f", "fast", 90, 9_000),
        ];
        assert_eq!(recommended(&runs).as_deref(), Some("fast"));

        let runs = [
            held("base", "wide", 10, 10),
            held("b", "wide", 100, 10),
            held("c", "tight", 30, 10),
            held("d", "tight", 30, 10),
        ];
        assert_eq!(recommended(&runs).as_deref(), Some("tight"));
    }

    /// CLI-49: nothing is recommended where the person's confirmations do not separate two
    /// organizations: only one took part, they tie, the baseline was not met, or none met it.
    ///
    /// Rejects: naming the only organization, the first of a tie by name, and a winner over a
    /// baseline the comparison withholds every ratio for.
    #[test]
    fn nothing_is_recommended_where_the_confirmations_do_not_separate_two_organizations() {
        let one = [held("base", "a", 30, 10), held("b", "a", 20, 10)];
        assert_eq!(recommended(&one), None);

        let tie = [held("base", "a", 30, 10), held("b", "b", 30, 9_000)];
        assert_eq!(recommended(&tie), None);

        let base_failed = [failed("base", "a"), held("b", "b", 30, 10)];
        assert_eq!(recommended(&base_failed), None);
    }

    /// CLI-49: a record the person has said nothing about, and a run of another task, count for no
    /// organization.
    ///
    /// Rejects: an unconfirmed record counted as a failure of its organization, and a run of
    /// another task counted in the share.
    #[test]
    fn a_run_nobody_confirmed_and_a_run_of_another_task_count_for_no_organization() {
        let mut unsaid = failed("c", "a");
        unsaid.unsaid = true;
        let mut other = failed("d", "b");
        other.task = "other".to_string();
        let runs = [
            held("base", "a", 30, 10),
            held("b", "b", 40, 10),
            unsaid,
            other,
        ];

        let comparison = compare(&runs, "base").expect("a baseline");

        let tallies: Vec<_> = comparison
            .organizations
            .iter()
            .map(|tally| (tally.organization, tally.met, tally.runs))
            .collect();
        assert_eq!(tallies, [("a", 1, 1), ("b", 1, 1)]);
        assert_eq!(comparison.recommended(), Some("a"));
    }
}
