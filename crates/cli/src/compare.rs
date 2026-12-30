//! `bravebot stats compare <file> --baseline <id>`: what swarm sizes cost to reach the same
//! milestone (CLI-44).
//!
//! The file is the person's own list of recorded runs, named on the command line, and the figures in
//! it are the ones they wrote. Nothing is read from a session record, a report or the model, no
//! worker is started, and nothing is written. The comparison itself is
//! [`bravebot_session::compare`], which compares numbers and fixed words only.
//!
//! The only text that is not fixed is a run's `id`, `task`, `model`, `revision` and `milestone`,
//! which the person wrote. The baseline's five are drawn in the sentence that says what the figures
//! are, and each run's `id` is drawn in the table and the list of runs left out. Each word is
//! cleaned of anything a terminal would act on and cut to 60 characters before it is drawn
//! (VIEW-4).

use crate::exit::{Ending, fail};
use bravebot_i18n::t;
use bravebot_session::compare::{
    Comparison, Fault, Field, Ratio, Row, Run, Tokens, Why, compare, parse, validate,
};
use bravebot_session::recorded;
use bravebot_session::search;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

/// The most bytes of a file that is read. A list of runs is a few lines each, so a file past this is
/// not one.
const MOST_BYTES: u64 = 8 * 1024 * 1024;

/// What was asked for, once the words are read.
#[derive(Debug, PartialEq, Eq)]
struct Request {
    /// One hand-written file of runs, or one or more swarm records.
    files: Vec<PathBuf>,
    baseline: String,
}

/// `bravebot stats compare ...`, after `compare`.
pub(crate) fn command(args: &[String]) -> ExitCode {
    let Some(request) = read(args) else {
        return fail(Ending::Argument, t!(compare_usage));
    };
    let (mut runs, unconfirmed) = match runs_of(&request.files) {
        Ok(built) => built,
        Err(said) => return fail(Ending::Argument, said),
    };
    recorded::borrow_words(&mut runs, &unconfirmed, &request.baseline);
    let comparison = match compare(&runs, &request.baseline) {
        Ok(comparison) => comparison,
        Err(fault) => return fail(Ending::Argument, said(&fault)),
    };
    // A closed stdout is a caller that stopped reading, as it is for the reply.
    #[expect(
        clippy::let_underscore_must_use,
        reason = "a caller that stopped reading is not a failure of the comparison"
    )]
    let _ = write!(std::io::stdout().lock(), "{}", report(&comparison));
    ExitCode::SUCCESS
}

/// The runs the named files hold, and the indexes of those built from a record with no
/// confirmation beside it. One file that is not a swarm record is the person's list of runs, none
/// of which is unconfirmed in that sense. Every other file is a swarm record, named by its file
/// name without the extension, with the person's confirmation beside it where there is one.
fn runs_of(files: &[PathBuf]) -> Result<(Vec<Run>, Vec<usize>), String> {
    let mut texts = Vec::new();
    for file in files {
        let path = recorded::resolved(file);
        let Some(text) = read_file(&path) else {
            return Err(t!(compare_file_unreadable).to_string());
        };
        texts.push((path, text));
    }
    if let [(_, text)] = texts.as_slice()
        && !recorded::is_a_record(text)
    {
        let runs = parse(text).map_err(|fault| said(&fault))?;
        return Ok((runs, Vec::new()));
    }
    let mut runs = Vec::new();
    let mut unconfirmed = Vec::new();
    for (path, text) in &texts {
        if !recorded::is_a_record(text) {
            return Err(t!(compare_not_a_record).to_string());
        }
        let sidecar = recorded::confirmation_path(path);
        let confirmation = match read_file(&sidecar) {
            Some(text) => match recorded::Confirmation::read(&text) {
                Some(confirmation) => Some(confirmation),
                None => return Err(t!(compare_confirmation_malformed).to_string()),
            },
            // A file that is there and cannot be read, or is past the bound, is not an absent one.
            None if sidecar.exists() => {
                return Err(t!(compare_confirmation_malformed).to_string());
            }
            None => None,
        };
        if confirmation.is_none() {
            unconfirmed.push(runs.len());
        }
        let id = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        runs.push(recorded::run_of(&id, text, confirmation.as_ref()));
    }
    validate(&runs).map_err(|fault| said(&fault))?;
    Ok((runs, unconfirmed))
}

/// The files and `--baseline <id>`, in either order, the baseline once. A word that opens with `-`
/// other than `--baseline` is refused, so a mistyped flag is not taken for a file name.
fn read(words: &[String]) -> Option<Request> {
    let mut files = Vec::new();
    let mut baseline = None;
    let mut rest = words.iter();
    while let Some(word) = rest.next() {
        match word.as_str() {
            "--baseline" if baseline.is_none() => {
                let id = rest.next()?;
                if id.is_empty() {
                    return None;
                }
                baseline = Some(id.clone());
            }
            named if !named.starts_with('-') && !named.is_empty() => {
                files.push(PathBuf::from(named));
            }
            _ => return None,
        }
    }
    if files.is_empty() {
        return None;
    }
    Some(Request {
        files,
        baseline: baseline?,
    })
}

/// The file's text, or `None` where it cannot be read or is longer than [`MOST_BYTES`].
pub(crate) fn read_file(path: &std::path::Path) -> Option<String> {
    let mut text = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(MOST_BYTES + 1)
        .read_to_string(&mut text)
        .ok()?;
    (text.len() as u64 <= MOST_BYTES).then_some(text)
}

/// A refusal in words. The id in it is the person's own, cleaned like every id drawn.
fn said(fault: &Fault) -> String {
    match fault {
        Fault::Unreadable => t!(compare_file_malformed).to_string(),
        Fault::DuplicateId(id) => t!(compare_duplicate_id, id = shown(id)),
        Fault::NoWorkers(id) => t!(compare_no_workers, id = shown(id)),
        Fault::NoBaseline(id) => t!(compare_no_baseline, id = shown(id)),
    }
}

fn shown(id: &str) -> String {
    search::clean(id, recorded::LONGEST_WORD)
}

/// A figure that was not measured or cannot be worked out.
const ABSENT: &str = "-";

/// A ratio as a row shows it, to hundredths with the catalog's decimal separator, or a dash.
fn shown_ratio(ratio: Option<Ratio>) -> String {
    match ratio {
        Some(Ratio(hundredths)) => t!(
            compare_ratio,
            ratio = format!(
                "{}{}{:02}",
                hundredths / 100,
                t!(number_decimal_separator),
                hundredths % 100
            )
        ),
        None => ABSENT.to_string(),
    }
}

/// Milliseconds as whole seconds, cut, or a dash where not measured.
fn shown_seconds(milliseconds: Option<u64>) -> String {
    milliseconds.map_or_else(|| ABSENT.to_string(), |ms| (ms / 1000).to_string())
}

fn row_cells(row: &Row<'_>) -> Vec<String> {
    let run = row.run;
    let (input, output, covered) = match row.tokens {
        Tokens::Complete { input, output } => {
            (input.to_string(), output.to_string(), run.expected())
        }
        Tokens::Partial { covered } => (ABSENT.to_string(), ABSENT.to_string(), covered),
    };
    vec![
        shown(&run.id),
        run.workers.to_string(),
        shown_seconds(run.setup_ms),
        shown_seconds(run.confirmed_ms),
        input,
        output,
        format!("{covered}/{}", run.expected()),
        shown_ratio(row.speedup),
        shown_ratio(row.token_ratio),
    ]
}

fn field_word(field: Field) -> &'static str {
    match field {
        Field::Task => t!(compare_field_task),
        Field::Model => t!(compare_field_model),
        Field::Revision => t!(compare_field_revision),
        Field::Milestone => t!(compare_field_milestone),
    }
}

fn why_words(why: &Why) -> String {
    match why {
        Why::Differs(fields) => t!(
            compare_why_differs,
            fields = fields
                .iter()
                .map(|field| field_word(*field))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Why::Failed => t!(compare_why_failed).to_string(),
        Why::Stopped => t!(compare_why_stopped).to_string(),
        Why::Unconfirmed => t!(compare_why_unconfirmed).to_string(),
    }
}

/// The sentence saying what the figures are, the table of the runs that were compared, and the
/// runs that were not, each with why.
fn report(comparison: &Comparison<'_>) -> String {
    let base = comparison.baseline;
    let mut out = t!(
        compare_scope,
        baseline = shown(&base.id),
        task = shown(&base.task),
        model = shown(&base.model),
        revision = shown(&base.revision),
        milestone = shown(&base.milestone)
    );
    out.push_str("\n\n");

    let named = !comparison.organizations.is_empty();
    let mut heading: Vec<String> = [
        t!(compare_column_run),
        t!(compare_column_workers),
        t!(compare_column_setup),
        t!(compare_column_elapsed),
        t!(compare_column_input),
        t!(compare_column_output),
        t!(compare_column_covered),
        t!(compare_column_speedup),
        t!(compare_column_token_ratio),
    ]
    .iter()
    .map(|word| word.to_string())
    .collect();
    let mut cells: Vec<Vec<String>> = comparison.rows.iter().map(row_cells).collect();
    if named {
        heading.insert(1, t!(compare_column_organization).to_string());
        for (row, cells) in comparison.rows.iter().zip(&mut cells) {
            let organization = row.run.organization.as_deref().unwrap_or("-");
            cells.insert(1, shown(organization));
        }
    }
    out.push_str(&crate::stats::table(
        &heading,
        &cells,
        if named { 2 } else { 1 },
    ));
    if named {
        out.push('\n');
        for tally in &comparison.organizations {
            out.push_str(&t!(
                compare_organization_met,
                organization = shown(tally.organization),
                met = tally.met,
                runs = tally.runs
            ));
            out.push('\n');
        }
        match comparison.recommended() {
            Some(organization) => {
                out.push_str(&t!(compare_recommended, organization = shown(organization)))
            }
            None => out.push_str(t!(compare_no_recommendation)),
        }
        out.push('\n');
    }

    if comparison.ratios_withheld {
        out.push('\n');
        out.push_str(t!(compare_ratios_withheld));
        out.push('\n');
    }
    if !comparison.left_out.is_empty() {
        out.push('\n');
        out.push_str(t!(compare_left_out));
        out.push('\n');
        for (run, why) in &comparison.left_out {
            out.push_str(&format!("{}: {}\n", shown(&run.id), why_words(why)));
        }
    }
    out
}

#[cfg(test)]
#[expect(
    clippy::expect_used,
    reason = "a test states what it expected and fails with that sentence"
)]
mod tests {
    use super::*;
    use bravebot_session::compare::{Outcome, Run, WorkerUsage};

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_string).collect()
    }

    fn run(id: &str, workers: u64, minutes: u64, tokens_each: u64) -> Run {
        Run {
            id: id.to_string(),
            task: "t".to_string(),
            model: "m".to_string(),
            revision: "r".to_string(),
            milestone: "x".to_string(),
            outcome: Outcome::Finished,
            workers,
            setup_ms: Some(60_000),
            confirmed_ms: Some(minutes * 60_000),
            usage: (0..workers)
                .map(|_| WorkerUsage {
                    input_tokens: Some(tokens_each / 4 * 3),
                    output_tokens: Some(tokens_each / 4),
                })
                .collect(),
            delegates: None,
            organization: None,
            unsaid: false,
        }
    }

    /// A directory for the files a test reads, removed with the test.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "bravebot-cli-compare-{name}-{}",
                std::process::id()
            ));
            std::fs::create_dir_all(&path).expect("a scratch directory");
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            drop(std::fs::remove_dir_all(&self.0));
        }
    }

    /// The words on each row after the sentence and the heading.
    fn rows_of(report: &str) -> Vec<Vec<&str>> {
        report
            .lines()
            .skip(3)
            .take_while(|line| !line.is_empty())
            .map(|line| line.split_whitespace().collect())
            .collect()
    }

    /// Each word names a file or the baseline. The baseline is required once, and one or more files
    /// (a list of runs, or the records of swarm runs). A flag typed twice, a mistyped flag and a
    /// missing part are refused rather than guessed at.
    #[test]
    fn a_file_and_a_baseline_are_read_in_either_order_and_anything_else_is_refused() {
        let expected = Some(Request {
            files: vec![PathBuf::from("runs.json")],
            baseline: "five".to_string(),
        });
        assert_eq!(read(&words("runs.json --baseline five")), expected);
        assert_eq!(read(&words("--baseline five runs.json")), expected);
        assert_eq!(
            read(&words("a.jsonl --baseline a b.jsonl")),
            Some(Request {
                files: vec![PathBuf::from("a.jsonl"), PathBuf::from("b.jsonl")],
                baseline: "a".to_string(),
            })
        );
        for muddled in [
            "",
            "runs.json",
            "--baseline five",
            "runs.json --baseline",
            "runs.json --baseline five --baseline six",
            "--base five runs.json",
            "-r --baseline five",
        ] {
            assert_eq!(read(&words(muddled)), None, "{muddled}");
        }
        assert_eq!(
            read(&[
                "runs.json".to_string(),
                "--baseline".to_string(),
                String::new()
            ]),
            None
        );
    }

    /// Five workers at 60 minutes and 100,000 tokens against twenty at 30 minutes and 150,000: the
    /// twenty row reads 2.00x and 1.50x, and the baseline reads 1.00x against itself. A table that
    /// drew the ratios the other way up would read 0.50x and 0.66x.
    #[test]
    fn the_table_shows_two_times_the_speed_for_one_and_a_half_times_the_tokens() {
        let runs = [run("five", 5, 60, 20_000), run("twenty", 20, 30, 7_500)];
        let comparison = compare(&runs, "five").expect("a baseline");

        let report = report(&comparison);

        let rows = rows_of(&report);
        assert_eq!(
            rows,
            [
                vec![
                    "five", "5", "60", "3600", "75000", "25000", "5/5", "1.00x", "1.00x"
                ],
                vec![
                    "twenty", "20", "60", "1800", "112500", "37500", "20/20", "2.00x", "1.50x"
                ],
            ],
            "{report}"
        );
        assert!(!report.contains(t!(compare_left_out)), "{report}");
    }

    /// A run whose usage is partial shows its timing and its coverage and draws no token figure and
    /// no ratio, and a run left out is listed under its reason after the table.
    #[test]
    fn a_partial_run_shows_its_timing_and_coverage_and_a_left_out_run_says_why() {
        let mut partial = run("partial", 20, 30, 7_500);
        partial.usage.pop();
        let mut other_model = run("other", 10, 40, 100);
        other_model.model = "x".to_string();
        let mut failed = run("failed", 10, 40, 100);
        failed.outcome = Outcome::Failed;
        let runs = [run("five", 5, 60, 20_000), partial, other_model, failed];
        let comparison = compare(&runs, "five").expect("a baseline");

        let report = report(&comparison);

        assert_eq!(
            rows_of(&report)[1],
            [
                "partial", "20", "60", "1800", "-", "-", "19/20", "2.00x", "-"
            ],
            "{report}"
        );
        let after: Vec<&str> = report.lines().skip(5).collect();
        assert_eq!(
            after,
            [
                "",
                t!(compare_left_out),
                &format!(
                    "other: {}",
                    t!(compare_why_differs, fields = t!(compare_field_model))
                ),
                &format!("failed: {}", t!(compare_why_failed)),
            ],
            "{report}"
        );
    }

    /// CLI-44 reads the person's file only up to 8 MiB, because a list of runs is a few lines each
    /// and a larger file is not one, so it is refused before anything is drawn. A file of exactly
    /// `MOST_BYTES` is still read, which fails if the comparison `<=` becomes `<`, and one more byte
    /// is refused, which fails if the bound is dropped and a file of any size is read into memory.
    #[test]
    fn a_file_is_read_up_to_the_most_bytes_and_no_further() {
        let scratch = Scratch::new("most-bytes");
        let at_most = scratch.0.join("at-most.json");
        let too_big = scratch.0.join("too-big.json");
        let most = usize::try_from(MOST_BYTES).expect("the bound fits in memory");
        std::fs::write(&at_most, vec![b'a'; most]).expect("a file");
        std::fs::write(&too_big, vec![b'a'; most + 1]).expect("a file");

        let read = read_file(&at_most).expect("a file of the most bytes is read");

        assert_eq!(read.len() as u64, MOST_BYTES);
        assert_eq!(read_file(&too_big), None);
        assert_eq!(read_file(&scratch.0.join("absent.json")), None);
    }

    /// The baseline's task, model, revision and milestone are the person's words, so the sentence
    /// that says what the figures are draws them without what a terminal would act on, cut to 60
    /// characters like an id.
    #[test]
    fn the_baselines_other_words_are_cleaned_and_cut_like_its_id() {
        let mut base = run("five", 5, 60, 20_000);
        base.task = "ta\u{1b}[2Jsk".to_string();
        base.model = "mo\u{1b}]0;x\u{7}del".to_string();
        base.revision = "re\u{202e}v".to_string();
        base.milestone = "m".repeat(200);
        let runs = [base];
        let comparison = compare(&runs, "five").expect("a baseline");

        let sentence = report(&comparison)
            .lines()
            .next()
            .expect("a sentence")
            .to_string();

        assert!(
            !sentence.contains(['\u{1b}', '\u{7}', '\u{202e}']),
            "{sentence:?}"
        );
        assert!(!sentence.contains(&"m".repeat(61)), "{sentence}");
    }

    /// A baseline that has no ratio says so, and every row shows dashes. An id is the person's own
    /// and is drawn without anything a terminal would act on.
    #[test]
    fn a_baseline_that_never_reached_the_milestone_is_said_and_an_id_is_cleaned() {
        let mut base = run("ba\u{1b}[2Jse", 5, 60, 20_000);
        base.outcome = Outcome::Failed;
        let runs = [base, run("other", 10, 30, 100)];
        let comparison = compare(&runs, "ba\u{1b}[2Jse").expect("a baseline");

        let report = report(&comparison);

        assert!(!report.contains('\u{1b}'), "{report:?}");
        assert!(report.contains(t!(compare_ratios_withheld)), "{report}");
        assert_eq!(rows_of(&report)[0][7..], ["-", "-"], "{report}");
    }
}
