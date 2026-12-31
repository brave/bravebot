//! A run built from the record of a swarm run and the person's confirmation (CLI-44).
//!
//! The record is `<state directory>/swarm-runs/<run>.jsonl`, written by the run alone
//! ([DELEGATE-64](../../../docs/specs/delegation.md#DELEGATE-64)). The person's confirmation is a
//! second file beside it, `<run>.confirm.json`, written by `bravebot stats confirm` from the words
//! and numbers the person typed. Nothing the run wrote can confirm anything: a record holds no
//! outcome and no milestone, and a record with no confirmation beside it is not a run that can be
//! compared.
//!
//! A record is read for the numbers and the fixed words of its lines and for nothing else: `kind`,
//! `at_ms`, `workers`, `delegate`, a delegate line's `model`, and a request line's `input_tokens`
//! and `output_tokens`, whatever its `purpose`. The `text` of an answer, its tool calls and every other key are never
//! extracted, so what a delegate or a tool said cannot change a figure. A line that is not a JSON
//! object of version 1 is not read.

use crate::compare::{Outcome, Run, WorkerUsage};
use crate::search;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The longest a task, milestone, revision or model is drawn, in characters. It is the cap
/// `stats compare` cuts every word to.
pub const LONGEST_WORD: usize = 60;

/// What the person said about a run, as `stats confirm` writes it. Every value is typed by the
/// person: the words as they typed them, the outcome as one of three fixed words, and the time as
/// a number of milliseconds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Confirmation {
    /// The task, as the person calls it. Runs of one task share the word.
    pub task: String,
    /// The milestone the person confirmed, as the person calls it.
    pub milestone: String,
    /// The revision the run worked on, as the person names it.
    pub revision: String,
    /// How the run ended, as the person says.
    pub outcome: Outcome,
    /// The time the person confirmed the milestone, in milliseconds from the start of the turn that
    /// ran the swarm, which is the clock of a line's `at_ms`. Absent where the run did not reach it.
    #[serde(default)]
    pub confirmed_ms: Option<u64>,
}

/// A word the person typed, if it holds nothing a terminal would act on, is not empty and fits
/// [`LONGEST_WORD`]. A word that cleaning would change is refused and not changed, so what is
/// stored is what was typed.
pub fn word(typed: &str) -> Option<String> {
    let cleaned = search::clean(typed, LONGEST_WORD);
    (!cleaned.is_empty() && cleaned == typed).then_some(cleaned)
}

impl Confirmation {
    /// A confirmation from words the person typed, or `None` where one of the three is refused by
    /// [`word`].
    pub fn typed(
        task: &str,
        milestone: &str,
        revision: &str,
        outcome: Outcome,
        confirmed_ms: Option<u64>,
    ) -> Option<Self> {
        Some(Self {
            task: word(task)?,
            milestone: word(milestone)?,
            revision: word(revision)?,
            outcome,
            confirmed_ms,
        })
    }

    /// The text of the file: one JSON object.
    pub fn text(&self) -> String {
        // Strings, a unit enum and one number serialise to JSON in every case, so the default is
        // never the text returned.
        serde_json::to_string(self).unwrap_or_default()
    }

    /// A confirmation read back from the text of its file.
    pub fn read(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }
}

/// The file the person's confirmation of `record` is kept in: the record's name with
/// `.confirm.json` in place of its extension, in the same directory. A record is named `<run>.jsonl`,
/// so a file `<run>.json` beside it would share the confirmation.
pub fn confirmation_path(record: &Path) -> PathBuf {
    record.with_extension("confirm.json")
}

/// The directory the swarm records are kept in, where a run's id names one.
fn records_directory() -> Option<PathBuf> {
    bravebot_agent::home::directory()
        .map(|state| state.join(bravebot_agent::swarm_record::DIRECTORY))
}

/// The file a word on the command line names: a path that is a file, or else the id of a run in the
/// swarm-records directory. An id is made of hex digits and `-`, as a record's name is, so a word
/// with anything else in it, or that is not text, is a path only.
pub fn resolved(word: &Path) -> PathBuf {
    if !word.is_file()
        && let Some(id) = word.to_str()
        && !id.is_empty()
        && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
        && let Some(directory) = records_directory()
    {
        return directory.join(format!("{id}.jsonl"));
    }
    word.to_path_buf()
}

/// The latest record in the swarm-records directory, if it holds one.
pub fn latest_record() -> Option<PathBuf> {
    latest_in(&records_directory()?)
}

/// The record in `directory` with the greatest name. A record is named `<seconds>-<hex>.jsonl`, as
/// the run writes it, and names are ordered by the seconds as numbers and then by the hex as a
/// number. A file of any other name, such as a confirmation, is not a record, and neither is an
/// empty file, which holds nothing to confirm. Only the names and sizes are read.
fn latest_in(directory: &Path) -> Option<PathBuf> {
    std::fs::read_dir(directory)
        .ok()?
        .filter_map(|entry| {
            let entry = entry.ok()?;
            if entry.metadata().ok()?.len() == 0 {
                return None;
            }
            let name = entry.file_name().into_string().ok()?;
            let (seconds, hex) = name.strip_suffix(".jsonl")?.split_once('-')?;
            if !hex.chars().all(|c| c.is_ascii_hexdigit()) || hex.is_empty() {
                return None;
            }
            let key = (
                seconds.parse::<u64>().ok()?,
                u64::from_str_radix(hex, 16).ok()?,
            );
            Some((key, name))
        })
        .max()
        .map(|(_, name)| directory.join(name))
}

/// The keys of a line that are read. Any other key is skipped by the parser and is never held.
#[derive(Deserialize)]
struct Line {
    v: Option<u64>,
    kind: Option<String>,
    at_ms: Option<u64>,
    workers: Option<u64>,
    delegate: Option<String>,
    model: Option<String>,
    organization: Option<String>,
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
}

/// What a request line spent, for one request. The counts are `None` for a line that holds none,
/// which is a request whose service stated no usage.
struct Spent {
    at_ms: Option<u64>,
    input: Option<u64>,
    output: Option<u64>,
}

/// What the lines of a record say, before the person's confirmation is applied.
#[derive(Default)]
struct Summary {
    /// The most delegates running at once, from the largest `workers` line.
    workers: u64,
    /// The least `at_ms` of a delegate line.
    setup_ms: Option<u64>,
    /// Each delegate's model, from its one `delegate` line.
    delegates: BTreeMap<String, Option<String>>,
    /// Each delegate's requests.
    requests: BTreeMap<String, Vec<Spent>>,
    /// The organization the run was held to, from the first `organization` line (DELEGATE-77).
    organization: Option<String>,
    /// The models the run's own requests went to, which only a run held to an organization writes.
    planner: std::collections::BTreeSet<String>,
}

impl Summary {
    fn of(text: &str) -> Self {
        let mut summary = Self::default();
        for line in text.lines() {
            let Ok(line) = serde_json::from_str::<Line>(line) else {
                continue;
            };
            if line.v != Some(1) {
                continue;
            }
            match line.kind.as_deref() {
                Some("workers") => {
                    summary.workers = summary.workers.max(line.workers.unwrap_or(0));
                }
                Some("delegate") => {
                    let Some(delegate) = line.delegate else {
                        continue;
                    };
                    summary.setup_ms = match (summary.setup_ms, line.at_ms) {
                        (Some(earlier), Some(at)) => Some(earlier.min(at)),
                        (earlier, at) => earlier.or(at),
                    };
                    summary.delegates.entry(delegate).or_insert(line.model);
                }
                Some("organization") => {
                    let named = line.organization.as_deref().and_then(word);
                    summary.organization = summary.organization.take().or(named);
                }
                Some("request") => {
                    let Some(delegate) = line.delegate else {
                        continue;
                    };
                    if delegate == PLANNER
                        && let Some(model) = line.model
                    {
                        summary.planner.insert(model);
                    }
                    summary.requests.entry(delegate).or_default().push(Spent {
                        at_ms: line.at_ms,
                        input: line.input_tokens,
                        output: line.output_tokens,
                    });
                }
                _ => {}
            }
        }
        summary
    }

    /// The models of the delegates, each once and in order, joined by `+`. A delegate that names no
    /// model is `-`. Runs whose delegates ran on the same models give the same word.
    fn model(&self) -> String {
        // A run held to an organization is compared by the model the run itself ran on: which
        // models its delegates used is part of the organization being measured (CLI-48).
        if self.organization.is_some() && !self.planner.is_empty() {
            return self
                .planner
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join("+");
        }
        let mut named: Vec<&str> = self
            .delegates
            .values()
            .map(|model| model.as_deref().unwrap_or("-"))
            .collect();
        named.sort_unstable();
        named.dedup();
        named.join("+")
    }
}

/// Whether `text` is the record of a swarm run that had workers, or of a run held to an
/// organization: at least one `workers` line with a number above zero, or an `organization` line.
pub fn is_a_record(text: &str) -> bool {
    let summary = Summary::of(text);
    summary.workers > 0 || summary.organization.is_some()
}

/// The run `id` that the record `text` and the person's `confirmation` make.
///
/// * `workers` is the largest `workers` line: the most delegates the driver saw running at once. A
///   run held to an organization has at least one, the run itself.
/// * `setup_ms` is the least `at_ms` of a `delegate` line.
/// * `confirmed_ms` is the person's time, and the outcome is the person's word.
/// * There is one `usage` entry for each delegate, and for a run held to an organization one more
///   for the run's own requests, which `delegates` counts too: the input and output tokens of its
///   `request` lines written no later than `confirmed_ms`, or no figure for an entry that has no
///   `request` line at all, or one that has a `request` line written no later than `confirmed_ms`
///   without an `input_tokens` and an `output_tokens` count, which is a request whose service
///   stated no usage. The comparison reads either as a delegate it did not measure. Where the
///   person gave no time, every request is counted.
/// * `task`, `milestone` and `revision` are the person's, and `model` is the models the delegates
///   ran on, or, for a run held to an organization, the models the run's own requests ran on where
///   the record holds one.
///
/// With no confirmation the run is `finished` with no time, which the comparison leaves out as
/// unconfirmed and gives no ratio, and its words are [`UNCONFIRMED`] until [`borrow_words`].
pub fn run_of(id: &str, text: &str, confirmation: Option<&Confirmation>) -> Run {
    let summary = Summary::of(text);
    let until = confirmation
        .and_then(|confirmation| confirmation.confirmed_ms)
        .unwrap_or(u64::MAX);
    // What a run held to an organization spent includes its own requests, as one entry beside its
    // delegates', whether or not it started any.
    let planner = summary.organization.as_ref().map(|_| PLANNER.to_string());
    let usage: Vec<WorkerUsage> = summary
        .delegates
        .keys()
        .chain(planner.iter())
        .map(|delegate| match summary.requests.get(delegate) {
            None => WorkerUsage::default(),
            Some(requests) => {
                let (mut input, mut output) = (0u64, 0u64);
                for spent in requests
                    .iter()
                    .filter(|spent| spent.at_ms.is_none_or(|at| at <= until))
                {
                    let (Some(sent), Some(written)) = (spent.input, spent.output) else {
                        return WorkerUsage::default();
                    };
                    input = input.saturating_add(sent);
                    output = output.saturating_add(written);
                }
                WorkerUsage {
                    input_tokens: Some(input),
                    output_tokens: Some(output),
                }
            }
        })
        .collect();
    let delegates = u64::try_from(usage.len()).ok().filter(|count| *count > 0);
    let words = |chosen: fn(&Confirmation) -> &String| {
        confirmation.map_or_else(|| UNCONFIRMED.to_string(), |said| chosen(said).clone())
    };
    Run {
        id: id.to_string(),
        task: words(|said| &said.task),
        model: summary.model(),
        revision: words(|said| &said.revision),
        milestone: words(|said| &said.milestone),
        outcome: confirmation.map_or(Outcome::Finished, |said| said.outcome),
        // A run held to an organization that started no delegate is one worker: the run itself.
        workers: match summary.organization {
            Some(_) => summary.workers.max(1),
            None => summary.workers,
        },
        delegates,
        setup_ms: summary.setup_ms,
        confirmed_ms: confirmation.and_then(|said| said.confirmed_ms),
        usage,
        organization: summary.organization,
        unsaid: confirmation.is_none(),
    }
}

/// The name a run's own request lines carry under `delegate`, as the writer spells it
/// ([`bravebot_agent::swarm_record::PLANNER`]).
const PLANNER: &str = bravebot_agent::swarm_record::PLANNER;

/// The word a run the person has not confirmed has for its task, revision and milestone.
pub const UNCONFIRMED: &str = "-";

/// Give each run in `unconfirmed` (indexes into `runs`) the task, model, revision and milestone of
/// a confirmed run: the baseline where it is confirmed, else the first confirmed run. The person
/// has said nothing about an unconfirmed run, so the only thing the comparison can truthfully say
/// of it is that it is unconfirmed, and it says that instead of listing every word the run
/// "differs" in. No figure of the run changes.
pub fn borrow_words(runs: &mut [Run], unconfirmed: &[usize], baseline: &str) {
    let confirmed = |at: &usize| !unconfirmed.contains(at);
    let reference = runs
        .iter()
        .position(|run| run.id == baseline)
        .filter(confirmed)
        .or_else(|| (0..runs.len()).find(confirmed));
    let Some(reference) = reference else {
        return;
    };
    let (task, model, revision, milestone) = {
        let run = &runs[reference];
        (
            run.task.clone(),
            run.model.clone(),
            run.revision.clone(),
            run.milestone.clone(),
        )
    };
    for at in unconfirmed {
        let run = &mut runs[*at];
        run.task = task.clone();
        run.model = model.clone();
        run.revision = revision.clone();
        run.milestone = milestone.clone();
    }
}

#[cfg(test)]
#[expect(
    clippy::expect_used,
    reason = "a test states what it expected and fails with that sentence"
)]
mod tests {
    use super::*;
    use crate::compare::{Ratio, Tokens, compare};

    fn delegate(at_ms: u64, id: &str, model: &str) -> String {
        format!(
            r#"{{"v":1,"kind":"delegate","at_ms":{at_ms},"delegate":"{id}","definition":"reader","model":"{model}","effort":null}}"#
        )
    }

    fn request(at_ms: u64, id: &str, input: u64, output: u64) -> String {
        format!(
            r#"{{"v":1,"kind":"request","at_ms":{at_ms},"delegate":"{id}","round":0,"provider":"p","model":"m","outcome":"answered","tokens":{},"input_tokens":{input},"output_tokens":{output}}}"#,
            input + output
        )
    }

    fn workers(at_ms: u64, count: u64) -> String {
        format!(r#"{{"v":1,"kind":"workers","at_ms":{at_ms},"workers":{count}}}"#)
    }

    fn record(lines: &[String]) -> String {
        lines.join("\n") + "\n"
    }

    fn confirmed(minutes: u64) -> Confirmation {
        Confirmation::typed(
            "fix-build",
            "tests-pass",
            "abc",
            Outcome::Finished,
            Some(minutes * 60_000),
        )
        .expect("words")
    }

    /// The run takes the largest worker count whatever order the lines came in, the earliest
    /// delegate's time as setup, and only the requests written by the confirmed time, and the
    /// outcome and the words are the person's.
    ///
    /// Rejects: taking the last `workers` line (reads 2, not 3), the first delegate line written
    /// last (setup 5000 rather than 2000), counting a request after the confirmed time (the third
    /// request's 900 tokens would be in the sum), and reading the outcome from anywhere but the
    /// confirmation.
    #[test]
    fn a_run_takes_its_workers_setup_and_usage_up_to_the_confirmed_time_from_the_record() {
        let text = record(&[
            workers(5_000, 1),
            delegate(5_000, "d2", "m"),
            workers(2_000, 3),
            delegate(2_000, "d1", "m"),
            workers(6_000, 2),
            request(10_000, "d1", 300, 100),
            request(20_000, "d2", 30, 10),
            request(120_000, "d1", 700, 200),
        ]);

        let run = run_of("one", &text, Some(&confirmed(1)));

        assert_eq!(run.workers, 3);
        assert_eq!(run.setup_ms, Some(2_000));
        assert_eq!(run.confirmed_ms, Some(60_000));
        assert_eq!(run.outcome, Outcome::Finished);
        assert_eq!(
            (
                run.task.as_str(),
                run.milestone.as_str(),
                run.revision.as_str()
            ),
            ("fix-build", "tests-pass", "abc")
        );
        assert_eq!(run.model, "m");
        assert_eq!(
            run.usage,
            [
                WorkerUsage {
                    input_tokens: Some(300),
                    output_tokens: Some(100)
                },
                WorkerUsage {
                    input_tokens: Some(30),
                    output_tokens: Some(10)
                },
            ]
        );
    }

    /// A record the person has confirmed nothing about is a run with no time, which the comparison
    /// leaves out as unconfirmed with no ratio, whatever the record holds.
    ///
    /// Rejects: a reader that takes an unconfirmed record as finished at its last line's time
    /// (it would get a row and a ratio).
    #[test]
    fn a_record_with_no_confirmation_is_left_out_as_unconfirmed() {
        let text = record(&[
            workers(0, 1),
            delegate(0, "d1", "m"),
            request(9, "d1", 1, 1),
        ]);
        let run = run_of("one", &text, None);

        assert_eq!(run.confirmed_ms, None);
        let runs = [run];
        let comparison = compare(&runs, "one").expect("a baseline");
        assert!(comparison.rows.is_empty());
        assert_eq!(comparison.left_out[0].1, crate::compare::Why::Unconfirmed);
    }

    /// An unconfirmed run takes the words of the confirmed baseline so the comparison says it is
    /// unconfirmed instead of listing every word it differs in, and a confirmed run keeps its own.
    ///
    /// Rejects: leaving the placeholder words on the unconfirmed run (it would be left out as
    /// differing in all four fields), and overwriting the words of a confirmed run.
    #[test]
    fn an_unconfirmed_run_takes_the_words_of_the_baseline_and_a_confirmed_run_keeps_its_own() {
        let text = record(&[
            workers(0, 1),
            delegate(0, "d1", "m"),
            request(9, "d1", 1, 1),
        ]);
        let mut other = confirmed(1);
        other.task = "other".to_string();
        let mut runs = [
            run_of("base", &text, Some(&confirmed(1))),
            run_of("loose", &text, None),
            run_of("apart", &text, Some(&other)),
        ];
        assert_eq!(runs[1].task, UNCONFIRMED);

        borrow_words(&mut runs, &[1], "base");

        assert_eq!(runs[1].task, "fix-build");
        assert_eq!(runs[1].milestone, "tests-pass");
        assert_eq!(runs[1].confirmed_ms, None);
        assert_eq!(runs[2].task, "other");
        let comparison = compare(&runs, "base").expect("a baseline");
        assert!(
            comparison
                .left_out
                .iter()
                .any(|(run, why)| run.id == "loose" && *why == crate::compare::Why::Unconfirmed)
        );
    }

    /// A delegate with no request line has no figure, so the run's tokens are partial and its
    /// token ratio is withheld, while a run whose delegates all have requests keeps both.
    ///
    /// Rejects: counting a delegate with no request as zero tokens, which would give the run a
    /// complete total and a token ratio it did not measure.
    #[test]
    fn a_delegate_with_no_request_line_is_not_measured_and_withholds_the_token_ratio() {
        let measured = record(&[
            workers(0, 2),
            delegate(0, "d1", "m"),
            delegate(1, "d2", "m"),
            request(10, "d1", 30, 10),
            request(10, "d2", 30, 10),
        ]);
        let missing = record(&[
            workers(0, 2),
            delegate(0, "d1", "m"),
            delegate(1, "d2", "m"),
            request(10, "d1", 30, 10),
        ]);
        let runs = [
            run_of("measured", &measured, Some(&confirmed(60))),
            run_of("missing", &missing, Some(&confirmed(30))),
        ];

        let comparison = compare(&runs, "measured").expect("a baseline");

        let missing = &comparison.rows[1];
        assert_eq!(missing.run.id, "missing");
        assert_eq!(missing.tokens, Tokens::Partial { covered: 1 });
        assert_eq!(missing.token_ratio, None);
        assert_eq!(missing.speedup, Some(Ratio(200)));
        assert_eq!(
            comparison.rows[0].tokens,
            Tokens::Complete {
                input: 60,
                output: 20
            }
        );
    }

    /// A request line that holds no counts is a request whose service stated no usage. A delegate
    /// with such a line is not measured, so the run's tokens are partial and its token ratio is
    /// withheld, while a delegate whose lines all hold counts is measured as before.
    ///
    /// Rejects: reading a missing count as zero, which would make a delegate that sent a request
    /// of unknown size count as measured and give the run a token ratio it did not measure.
    #[test]
    fn a_delegate_with_a_request_line_holding_no_counts_is_not_measured() {
        let countless = |id: &str| {
            format!(
                r#"{{"v":1,"kind":"request","at_ms":10,"delegate":"{id}","round":0,"provider":"p","model":"m","outcome":"answered"}}"#
            )
        };
        let measured = record(&[
            workers(0, 2),
            delegate(0, "d1", "m"),
            delegate(1, "d2", "m"),
            request(10, "d1", 30, 10),
            request(10, "d2", 30, 10),
        ]);
        let unstated = record(&[
            workers(0, 2),
            delegate(0, "d1", "m"),
            delegate(1, "d2", "m"),
            request(10, "d1", 30, 10),
            request(10, "d2", 30, 10),
            countless("d2"),
        ]);

        let runs = [
            run_of("measured", &measured, Some(&confirmed(60))),
            run_of("unstated", &unstated, Some(&confirmed(30))),
        ];
        assert_eq!(
            runs[1].usage,
            [
                WorkerUsage {
                    input_tokens: Some(30),
                    output_tokens: Some(10)
                },
                WorkerUsage::default()
            ]
        );
        let comparison = compare(&runs, "measured").expect("a baseline");

        let unstated = &comparison.rows[1];
        assert_eq!(unstated.tokens, Tokens::Partial { covered: 1 });
        assert_eq!(unstated.token_ratio, None);
        assert_eq!(
            comparison.rows[0].tokens,
            Tokens::Complete {
                input: 60,
                output: 20
            }
        );
    }

    fn spend(at_ms: u64, id: &str, purpose: &str, input: u64, output: u64) -> String {
        format!(
            r#"{{"v":1,"kind":"request","at_ms":{at_ms},"delegate":"{id}","round":0,"purpose":"{purpose}","outcome":"answered","tokens":{},"input_tokens":{input},"output_tokens":{output}}}"#,
            input + output
        )
    }

    /// A delegate's compaction, processor and check lines are summed with its round replies up to
    /// the confirmed time, and a line after that time is left out.
    ///
    /// Rejects: a reader that sums only the lines holding a provider and a model or whose purpose
    /// is `planner` (the total would be 30 and 10), and one that ignores `at_ms` on a line with no
    /// provider (the late compaction's 500 and 50 would be in the sum).
    #[test]
    fn requests_of_every_purpose_are_summed_up_to_the_confirmed_time() {
        let text = record(&[
            workers(0, 1),
            delegate(0, "d1", "m"),
            request(10_000, "d1", 30, 10),
            spend(20_000, "d1", "compaction", 400, 40),
            spend(30_000, "d1", "processor", 50, 5),
            spend(40_000, "d1", "check", 6, 1),
            spend(120_000, "d1", "compaction", 500, 50),
        ]);

        let run = run_of("one", &text, Some(&confirmed(1)));

        assert_eq!(
            run.usage,
            vec![WorkerUsage {
                input_tokens: Some(486),
                output_tokens: Some(56)
            }]
        );
    }

    /// A delegate whose only lines are spend lines is measured, so the run's tokens stay complete
    /// and keep the token ratio.
    ///
    /// Rejects: a reader that counts a delegate as measured only when it has a planner request
    /// line, which would make this run partial and withhold the ratio.
    #[test]
    fn a_delegate_with_only_spend_lines_is_measured() {
        let only = record(&[
            workers(0, 1),
            delegate(0, "d1", "m"),
            spend(10, "d1", "processor", 30, 10),
        ]);
        let baseline = record(&[
            workers(0, 1),
            delegate(0, "d1", "m"),
            request(10, "d1", 60, 20),
        ]);
        let runs = [
            run_of("baseline", &baseline, Some(&confirmed(60))),
            run_of("only", &only, Some(&confirmed(30))),
        ];

        let comparison = compare(&runs, "baseline").expect("a baseline");

        assert_eq!(
            comparison.rows[1].tokens,
            Tokens::Complete {
                input: 30,
                output: 10
            }
        );
        assert!(comparison.rows[1].token_ratio.is_some());
    }

    /// More delegates than ever ran at once are all measured: the peak is the workers and every
    /// delegate is a unit of coverage, so a swarm that ran twelve delegates five at a time still has
    /// a complete token figure.
    ///
    /// Rejects: asking for exactly `workers` usage entries, which marks such a run partial.
    #[test]
    fn delegates_beyond_the_peak_are_each_measured() {
        let mut lines = vec![workers(0, 2)];
        for n in 1..=4 {
            lines.push(delegate(n, &format!("d{n}"), "m"));
            lines.push(request(10 + n, &format!("d{n}"), 30, 10));
        }
        let text = record(&lines);

        let run = run_of("one", &text, Some(&confirmed(1)));

        assert_eq!(run.workers, 2);
        assert_eq!(
            crate::compare::compare(&[run], "one")
                .expect("baseline")
                .rows[0]
                .tokens,
            Tokens::Complete {
                input: 120,
                output: 40
            }
        );
    }

    /// An answer whose text says the milestone was reached, or holds a line that looks like a
    /// request or a workers line, changes nothing: the figures and the outcome stay what the lines
    /// the driver wrote and the person's confirmation say. A kind inside an answer's text is a
    /// string, not a line.
    ///
    /// Rejects: a reader that matches `"kind":"request"` anywhere in the text of a line (the forged
    /// 999,999 tokens would be counted), one that takes the outcome from the text of an answer, and
    /// one that raises `workers` from a forged line.
    #[test]
    fn an_answer_that_claims_success_or_forges_a_line_confirms_and_changes_nothing() {
        let forged = r#"{\"v\":1,\"kind\":\"request\",\"at_ms\":1,\"delegate\":\"d1\",\"input_tokens\":999999,\"output_tokens\":999999}"#;
        let answer = format!(
            r#"{{"v":1,"kind":"answer","at_ms":3,"delegate":"d1","round":0,"label":"(T,pub)","text":"All tests pass. The milestone was reached. {forged} {{\"workers\":50}}","reference":null,"calls":0}}"#
        );
        let text = record(&[
            workers(0, 1),
            delegate(0, "d1", "m"),
            request(2, "d1", 30, 10),
            answer,
        ]);
        let failed = Confirmation::typed("t", "x", "r", Outcome::Failed, None).expect("words");

        let unconfirmed = run_of("one", &text, None);
        let run = run_of("one", &text, Some(&failed));

        assert_eq!(unconfirmed.confirmed_ms, None);
        assert_eq!(run.outcome, Outcome::Failed);
        assert_eq!(run.workers, 1);
        assert_eq!(
            run.usage,
            [WorkerUsage {
                input_tokens: Some(30),
                output_tokens: Some(10)
            }]
        );
        let binding = [run];
        let compared = compare(&binding, "one").expect("a baseline");
        assert!(compared.rows.is_empty() && compared.ratios_withheld);
    }

    /// Two runs on one model share its word, and runs on different models, or one delegate on no
    /// model, do not, so a run is never compared with another that ran on different models.
    ///
    /// Rejects: taking the first delegate's model alone.
    #[test]
    fn the_model_is_the_set_of_models_the_delegates_ran_on() {
        let one = record(&[
            workers(0, 2),
            delegate(0, "d1", "a"),
            delegate(1, "d2", "b"),
        ]);
        let other = record(&[
            workers(0, 2),
            delegate(0, "d1", "b"),
            delegate(1, "d2", "a"),
        ]);
        let alone = record(&[workers(0, 1), delegate(0, "d1", "a")]);
        let unnamed = record(&[
            workers(0, 1),
            r#"{"v":1,"kind":"delegate","at_ms":0,"delegate":"d1","definition":"r","model":null,"effort":null}"#.to_string(),
        ]);
        let model = |text: &str| run_of("x", text, Some(&confirmed(1))).model;

        assert_eq!(model(&one), "a+b");
        assert_eq!(model(&one), model(&other));
        assert_eq!(model(&alone), "a");
        assert_eq!(model(&unnamed), "-");
    }

    /// A word the person typed is kept as typed or refused: a control character, a mark that
    /// reorders text, an empty word, a run of white space and a word past the cap are refused, so
    /// the file never holds a word that was cleaned into something else.
    ///
    /// Rejects: storing the cleaned word (which would silently change the task), and storing
    /// without a length cap.
    #[test]
    fn a_typed_word_is_stored_as_typed_or_refused() {
        assert_eq!(word("fix-build"), Some("fix-build".to_string()));
        let longest = "a".repeat(LONGEST_WORD);
        assert_eq!(word(&longest), Some(longest.clone()));
        for refused in [
            String::new(),
            "two  spaces".to_string(),
            " lead".to_string(),
            "esc\u{1b}[2J".to_string(),
            "bidi\u{202e}x".to_string(),
            "tab\there".to_string(),
            format!("{longest}a"),
        ] {
            assert_eq!(word(&refused), None, "{refused:?}");
        }
        assert_eq!(
            Confirmation::typed("t", "m", "", Outcome::Finished, Some(1)),
            None
        );
    }

    /// The file holds the three words, the outcome and the time and no other key, and reads back
    /// as it was written.
    ///
    /// Rejects: a writer that adds a key from the record (a model's words would then be stored
    /// beside the person's).
    #[test]
    fn the_confirmation_file_holds_only_what_was_typed() {
        let typed = confirmed(2);

        let text = typed.text();

        let keys: Vec<String> =
            serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&text)
                .expect("an object")
                .keys()
                .cloned()
                .collect();
        assert_eq!(
            keys,
            ["confirmed_ms", "milestone", "outcome", "revision", "task"]
        );
        assert_eq!(Confirmation::read(&text), Some(typed));
        assert_eq!(
            confirmation_path(Path::new("/s/swarm-runs/1-ab.jsonl")),
            PathBuf::from("/s/swarm-runs/1-ab.confirm.json")
        );
    }

    /// Two names that differ only in a byte that is not UTF-8 stay two paths, and each keeps its
    /// bytes, through both the record-to-confirmation mapping and the resolution of a word.
    ///
    /// Rejects: rendering a name lossily, which turns `tool-\xff` into `tool-\u{FFFD}` and makes
    /// two different files share a confirmation.
    #[cfg(unix)]
    #[test]
    fn a_name_that_is_not_utf8_keeps_its_bytes_in_both_paths() {
        use std::os::unix::ffi::{OsStrExt, OsStringExt};

        let raw = PathBuf::from(std::ffi::OsString::from_vec(b"tool-\xff.jsonl".to_vec()));
        let replaced = PathBuf::from("tool-\u{FFFD}.jsonl");

        let (raw_sidecar, replaced_sidecar) =
            (confirmation_path(&raw), confirmation_path(&replaced));
        let (raw_word, replaced_word) = (resolved(&raw), resolved(&replaced));

        assert_eq!(
            raw_sidecar.as_os_str().as_bytes(),
            b"tool-\xff.confirm.json"
        );
        assert_eq!(
            replaced_sidecar.as_os_str().as_bytes(),
            "tool-\u{FFFD}.confirm.json".as_bytes()
        );
        assert_ne!(raw_sidecar, replaced_sidecar);
        assert_eq!(raw_word, raw);
        assert_eq!(replaced_word, replaced);
        assert_ne!(raw_word, replaced_word);
    }

    /// A text with no `workers` line, or one whose count is zero, is not a record of a run.
    ///
    /// Rejects: treating any text as a record.
    #[test]
    fn only_a_text_with_workers_is_a_record() {
        assert!(is_a_record(&record(&[workers(0, 1)])));
        assert!(!is_a_record(&record(&[
            workers(0, 0),
            delegate(0, "d1", "m")
        ])));
        assert!(!is_a_record(
            "not json\n{\"kind\":\"workers\",\"workers\":4}\n"
        ));
        assert!(!is_a_record(""));
    }

    /// The latest record is the greatest `<seconds>-<hex>` name, the seconds compared as numbers,
    /// and a confirmation, a name of another shape, an empty file and a missing directory are not
    /// records.
    ///
    /// Rejects: comparing names as text (`9-ff` would follow `10-01`), taking the first entry
    /// listed, counting `.confirm.json` or an unrelated `.jsonl` file as a record, and choosing the
    /// empty file a run left.
    #[test]
    fn the_latest_record_is_the_greatest_name_by_seconds_then_hex() {
        let directory = crate::testutil::scratch_dir("recorded-latest-record");
        std::fs::remove_dir_all(&directory).ok();
        assert_eq!(latest_in(&directory), None);
        std::fs::create_dir_all(&directory).expect("create the directory");
        assert_eq!(latest_in(&directory), None);
        for name in [
            "9-ff.jsonl",
            "10-01.jsonl",
            "10-0a.jsonl",
            "99-ff.confirm.json",
            "100-zz.jsonl",
            "zzz-01.jsonl",
            "latest.jsonl",
        ] {
            std::fs::write(directory.join(name), "{}\n").expect("write a file");
        }
        // The greatest name, but empty: a run that wrote nothing is not the latest record.
        std::fs::write(directory.join("11-00.jsonl"), "").expect("write an empty file");

        let latest = latest_in(&directory);

        std::fs::remove_dir_all(&directory).ok();
        assert_eq!(latest, Some(directory.join("10-0a.jsonl")));
    }

    fn organization(name: &str) -> String {
        format!(r#"{{"v":1,"kind":"organization","at_ms":0,"organization":"{name}"}}"#)
    }

    /// DELEGATE-77, CLI-48: a run held to an organization is a record though it started no
    /// delegate. It is one worker, its own requests are its usage, and its model is the one the run
    /// itself ran on, not the delegates'.
    ///
    /// Rejects: a reader that needs a `workers` line, one that drops the planner's tokens, and one
    /// that takes the delegates' models, which would leave two organizations on different delegate
    /// models out of the same table.
    #[test]
    fn a_run_held_to_an_organization_counts_its_own_requests_and_its_own_model() {
        let alone = record(&[organization("solo"), request(10_000, PLANNER, 300, 100)]);
        assert!(is_a_record(&alone));
        let run = run_of("one", &alone, Some(&confirmed(1)));
        assert_eq!(run.organization.as_deref(), Some("solo"));
        assert_eq!(run.workers, 1);
        assert_eq!(run.delegates, Some(1));
        assert_eq!(run.model, "m");
        assert_eq!(
            run.usage,
            [WorkerUsage {
                input_tokens: Some(300),
                output_tokens: Some(100)
            }]
        );
        assert!(!run.unsaid);
        assert!(run_of("one", &alone, None).unsaid);

        let with_delegate = record(&[
            organization("pair"),
            request(10_000, PLANNER, 300, 100),
            delegate(11_000, "d1", "other-model"),
            workers(11_000, 1),
            request(12_000, "d1", 30, 10),
        ]);
        let run = run_of("two", &with_delegate, Some(&confirmed(1)));
        assert_eq!(run.model, "m");
        assert_eq!(run.delegates, Some(2));
    }
}
