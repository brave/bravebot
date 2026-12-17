//! `bravebot stats [--days <n> | --periods] [--models] [--project [<dir>]]`: what the recorded
//! sessions spent (CLI-37, CLI-44).
//!
//! Totals the turns and tokens of the session records under the state directory, for every project
//! or for one, and for the last `n` days or all of them, or for today, this week and this month in
//! local time beside all of them. Nothing is written and no record is opened for its conversation.
//!
//! Every figure is a number the program wrote down. The one word that is not is the model's name,
//! which the server reported, so it is cleaned of anything a terminal would act on before it reaches
//! a row (VIEW-4).

use crate::exit::{Ending, fail};
use bravebot_i18n::t;
use bravebot_session::search;
use bravebot_session::stats::{
    Calendar, MOST_DAYS, Period, Scope, Spent, Totals, service_word, since_days_ago,
};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// What was asked for, once the words are read.
#[derive(Debug, Default, PartialEq, Eq)]
struct Request {
    days: Option<u64>,
    /// Today, this week and this month beside the total (CLI-44).
    periods: bool,
    models: bool,
    /// `None` is every project, `Some(None)` is this directory, `Some(Some(dir))` is `dir`.
    project: Option<Option<PathBuf>>,
}

/// `bravebot stats ...`, after `stats`.
pub(crate) fn command(args: &[String]) -> ExitCode {
    let Some(request) = read(args) else {
        return fail(Ending::Argument, t!(stats_usage));
    };
    // Calendar periods and a count of days back from now are two different cuts, and neither
    // reading of the two together is the obvious one (CLI-44).
    if request.periods && request.days.is_some() {
        return fail(Ending::Argument, t!(stats_periods_with_days));
    }
    let project = match &request.project {
        Some(named) => match crate::background::project_directory(named.clone()) {
            Ok(path) => Some(path),
            Err(code) => return code,
        },
        None => None,
    };
    let since = request.days.and_then(since_days_ago);
    let scope = Scope {
        project: project.as_deref(),
        since,
    };

    let (totals, zone) = if request.periods {
        // One reading of the clock and of the time zone, which every period is cut from.
        match by_period(Calendar::now(), scope) {
            Ok((totals, zone)) => (totals, Some(zone)),
            Err(refused) => return fail(Ending::Failed, refused),
        }
    } else {
        (bravebot_session::stats::totals(scope), None)
    };

    let _ = write!(
        std::io::stdout().lock(),
        "{}",
        report(&request, project.as_deref(), zone.as_deref(), &totals)
    );

    // Beside the figures rather than among them, so stdout carries the table and nothing else
    // (CLI-5).
    eprintln!("{}", t!(stats_incognito));
    if totals.unreadable > 0 {
        eprintln!("{}", t!(stats_unreadable, count = totals.unreadable));
    }
    // Beside the figures for the reason the notes above are: the hit rate leaves these sessions
    // out, and the person reading it is told how many, how many ran on a service that states no
    // cache figure, and how many may be older than the figures (CLI-5).
    if let Some(note) = totals.all.without_cache_note() {
        eprintln!("{note}");
    }
    if let Some(note) = totals.all.unexplained_note() {
        eprintln!("{note}");
    }
    ExitCode::SUCCESS
}

/// `--days <n>`, `--periods`, `--models` and `--project`, with or without a directory after it, in
/// any order. A count of zero, a count that is not a number or is past what the sentence can print
/// back, an empty directory, a repeated flag and any other word are refused rather than guessed at.
/// `--periods` with `--days` is read here and refused by [`command`].
///
/// A word after `--project` is its directory unless it opens with `-`, which is the next flag.
fn read(words: &[String]) -> Option<Request> {
    let mut request = Request::default();
    let mut rest = words.iter().peekable();
    while let Some(word) = rest.next() {
        match word.as_str() {
            "--models" if !request.models => request.models = true,
            "--periods" if !request.periods => request.periods = true,
            "--days" if request.days.is_none() => {
                let count: u64 = rest.next()?.parse().ok()?;
                request.days = Some((1..=MOST_DAYS).contains(&count).then_some(count)?);
            }
            "--project" if request.project.is_none() => {
                let named = rest.next_if(|next| !next.starts_with('-'));
                // A script whose variable expanded to nothing, quoted, asked about a directory it
                // did not name, and would be shown this one's sessions.
                if named.is_some_and(|directory| directory.is_empty()) {
                    return None;
                }
                request.project = Some(named.map(PathBuf::from));
            }
            _ => return None,
        }
    }
    Some(request)
}

/// The scope in a sentence, then a table: a row for each model and service when asked for, a row
/// for today, this week and this month when periods were asked for, then the total. The periods
/// are totals only and are not split by model (CLI-44).
fn report(
    request: &Request,
    project: Option<&Path>,
    zone: Option<&str>,
    totals: &Totals,
) -> String {
    let mut rows: Vec<(String, String, Spent)> = Vec::new();
    if request.models {
        rows.extend(by_model(totals));
    }
    if let Some(periods) = &totals.periods {
        for period in Period::ALL {
            rows.push((
                period_word(period).to_string(),
                String::new(),
                periods.of(period),
            ));
        }
    }
    rows.push((t!(stats_row_total).to_string(), String::new(), totals.all));

    let mut heading = vec![if request.models {
        t!(stats_column_model).to_string()
    } else {
        String::new()
    }];
    if request.models {
        heading.push(t!(stats_column_service).to_string());
    }
    heading.extend([
        t!(stats_column_sessions).to_string(),
        t!(stats_column_turns).to_string(),
        t!(stats_column_tokens).to_string(),
        t!(stats_column_read).to_string(),
        t!(stats_column_written).to_string(),
        t!(stats_column_unsplit).to_string(),
        t!(stats_column_cache_read).to_string(),
        t!(stats_column_cache_written).to_string(),
        t!(stats_column_hit_rate).to_string(),
    ]);
    // The columns that are words rather than figures, which are left-aligned.
    let named = if request.models { 2 } else { 1 };
    let cells: Vec<Vec<String>> = rows
        .iter()
        .map(|(name, service, spent)| {
            let mut row = vec![name.clone()];
            if request.models {
                row.push(service.clone());
            }
            row.extend([
                spent.sessions.to_string(),
                spent.turns.to_string(),
                spent.tokens.to_string(),
                spent.split.read.to_string(),
                spent.split.written.to_string(),
                spent.unsplit().to_string(),
                spent.split.cache.read_tokens.to_string(),
                spent.split.cache.written_tokens.to_string(),
                spent.shown_hit_rate(),
            ]);
            row
        })
        .collect();
    let widths: Vec<usize> = (0..heading.len())
        .map(|column| {
            std::iter::once(&heading)
                .chain(&cells)
                .map(|row| width(&row[column]))
                .max()
                .unwrap_or(0)
        })
        .collect();

    let mut out = String::new();
    out.push_str(&match zone {
        Some(zone) => periods_scope(project, zone),
        None => scope(request.days, project),
    });
    out.push_str("\n\n");
    for row in std::iter::once(&heading).chain(&cells) {
        // The name is left-aligned and the figures right-aligned, so a column of them lines up by
        // place value. Padded by hand because `format!` pads by characters, and a name of wide
        // characters takes two columns each.
        let line = row
            .iter()
            .enumerate()
            .map(|(column, cell)| {
                let padding = " ".repeat(widths[column] - width(cell));
                if column < named {
                    format!("{cell}{padding}")
                } else {
                    format!("{padding}{cell}")
                }
            })
            .collect::<Vec<_>>()
            .join("  ");
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

/// How many columns of the terminal a cell takes, which is what the interface measures text by.
fn width(cell: &str) -> usize {
    bravebot_tui::wrap::display_width(cell)
}

/// A row for each model and the service that answered it, the one that spent most first, as
/// [`Totals::by_shown_model_and_service`] groups and orders them, with the row for no name
/// labelled `unknown` and the row for no service labelled the same.
fn by_model(totals: &Totals) -> Vec<(String, String, Spent)> {
    totals
        .by_shown_model_and_service()
        .into_iter()
        .map(|((name, service), spent)| {
            (
                name.unwrap_or_else(|| t!(stats_model_unknown).to_string()),
                service_word(service).to_string(),
                spent,
            )
        })
        .collect()
}

/// What the figures cover. The directory is the person's own, typed or standing in, and is cleaned
/// like every other word printed in case its name holds an escape.
fn scope(days: Option<u64>, project: Option<&Path>) -> String {
    match (days, project) {
        (None, None) => t!(stats_scope_everything).to_string(),
        (Some(days), None) => t!(stats_scope_days, days = days),
        (None, Some(project)) => t!(stats_scope_project, project = shown(project)),
        (Some(days), Some(project)) => t!(
            stats_scope_days_project,
            days = days,
            project = shown(project)
        ),
    }
}

/// The totals with today, this week and this month cut from `calendar`, and the name of the zone
/// they are in, or the message for a clock no calendar can place, which is the `None`
/// [`Calendar::now`] gives for a time from December 9999 on.
fn by_period(
    calendar: Option<Calendar>,
    scope: Scope<'_>,
) -> Result<(Totals, String), &'static str> {
    let calendar = calendar.ok_or(t!(stats_periods_no_calendar))?;
    Ok((
        bravebot_session::stats::totals_by_period(scope, &calendar),
        calendar.zone_name(),
    ))
}

/// What the figures cover with periods, and the rule a person needs to read them: which zone the
/// periods are in, that a week starts on Monday, and that a session counts whole under the period
/// it was last written in.
fn periods_scope(project: Option<&Path>, zone: &str) -> String {
    let zone = search::clean(zone, usize::MAX);
    match project {
        None => t!(stats_scope_periods, zone = zone),
        Some(project) => t!(
            stats_scope_periods_project,
            project = shown(project),
            zone = zone
        ),
    }
}

/// The word a period's rows start with.
fn period_word(period: Period) -> &'static str {
    match period {
        Period::Today => t!(stats_period_today),
        Period::Week => t!(stats_period_week),
        Period::Month => t!(stats_period_month),
    }
}

fn shown(project: &Path) -> String {
    search::clean(&project.display().to_string(), usize::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_string).collect()
    }

    fn spent(sessions: u64, turns: u64, tokens: u64) -> Spent {
        Spent {
            sessions,
            turns,
            tokens,
            split: bravebot_session::sessions::Split::default(),
            ..Spent::default()
        }
    }

    /// The same, for sessions that recorded how the tokens divided.
    fn spent_split(sessions: u64, turns: u64, read: u64, written: u64) -> Spent {
        Spent {
            split: bravebot_session::sessions::Split {
                read,
                written,
                ..Default::default()
            },
            ..spent(sessions, turns, read + written)
        }
    }

    /// The words on each row after the sentence and the heading.
    fn stats_rows_of(report: &str) -> Vec<Vec<&str>> {
        report
            .lines()
            .skip(3)
            .map(|line| line.split_whitespace().collect())
            .collect()
    }

    fn totals(models: &[(Option<&str>, Spent)]) -> Totals {
        let mut totals = Totals::default();
        for (model, spent) in models {
            totals.all.merge(*spent);
            totals
                .by_model_and_service
                .insert((model.map(str::to_string), None), *spent);
        }
        totals
    }

    /// Each word changes one thing the run does, so each must reach the request the run is made
    /// from, in any order, and a bare `--project` is this directory rather than every one.
    #[test]
    fn the_words_say_how_far_back_whether_to_split_by_model_and_where() {
        assert_eq!(
            read(&words("--days 7 --models --project /w/one")),
            Some(Request {
                days: Some(7),
                periods: false,
                models: true,
                project: Some(Some(PathBuf::from("/w/one"))),
            })
        );
        assert_eq!(read(&[]), Some(Request::default()));
        assert_eq!(
            read(&words("--project")),
            Some(Request {
                project: Some(None),
                ..Request::default()
            })
        );
    }

    /// A directory after `--project` is optional, so the next flag has to end it rather than be
    /// taken for the directory's name.
    #[test]
    fn a_flag_after_project_is_a_flag_and_leaves_the_project_as_this_directory() {
        assert_eq!(
            read(&words("--project --models")),
            Some(Request {
                models: true,
                project: Some(None),
                ..Request::default()
            })
        );
        assert_eq!(
            read(&words("--project --days 2")),
            Some(Request {
                days: Some(2),
                project: Some(None),
                ..Request::default()
            })
        );
    }

    /// A script whose variable expanded to nothing, or a flag typed twice, asked for something other
    /// than the run that guessing would make. A count too large to be printed back is refused with
    /// them, so the sentence never names a different number of days than the cut used.
    #[test]
    fn a_muddled_request_is_refused_rather_than_guessed_at() {
        for muddled in [
            "--days",
            "--days 0",
            "--days two",
            "--days -1",
            "--days 1 --days 2",
            "--days 9223372036854775808",
            "--days 18446744073709551616",
            "--models --models",
            "--periods --periods",
            "--periods extra",
            "--project /a --project /b",
            "--project --project",
            "--json",
            "all",
            "/w/one",
            "--models extra",
        ] {
            assert_eq!(read(&words(muddled)), None, "{muddled}");
        }
    }

    /// Without `--models` the answer is the one total, so a row per model would be a table the
    /// person did not ask for.
    #[test]
    fn a_table_without_models_is_the_total_alone() {
        let report = report(
            &Request::default(),
            None,
            None,
            &totals(&[(Some("a"), spent(2, 8, 1_250)), (None, spent(1, 1, 5))]),
        );

        let lines: Vec<&str> = report.lines().collect();
        assert_eq!(lines.len(), 4, "{report}");
        assert_eq!(lines[0], t!(stats_scope_everything));
        assert_eq!(lines[1], "");
        assert!(lines[2].contains(t!(stats_column_tokens)), "{report}");
        assert!(lines[3].starts_with(t!(stats_row_total)), "{report}");
        assert_eq!(
            lines[3].split_whitespace().collect::<Vec<_>>(),
            [
                t!(stats_row_total),
                "3",
                "9",
                "1255",
                "0",
                "0",
                "1255",
                "0",
                "0",
                "-"
            ],
            "{report}"
        );
    }

    /// The read and written columns are the figures of the sessions that recorded the split, and a
    /// row whose sessions did not has its tokens in the unsplit column. A column swapped for its
    /// neighbour would put the written figure under Read, and a row that counted unsplit tokens as
    /// read would claim a division no record made.
    #[test]
    fn the_split_is_drawn_under_its_own_headings_beside_the_total() {
        let report = report(
            &Request {
                models: true,
                ..Request::default()
            },
            None,
            None,
            &totals(&[
                (Some("split"), spent_split(2, 5, 900, 100)),
                (Some("old"), spent(1, 3, 40)),
            ]),
        );

        // Each heading's words, in order and nothing else, so a heading of two words is two here.
        let heading: Vec<&str> = report.lines().nth(2).unwrap().split_whitespace().collect();
        let expected: Vec<&str> = [
            t!(stats_column_model),
            t!(stats_column_service),
            t!(stats_column_sessions),
            t!(stats_column_turns),
            t!(stats_column_tokens),
            t!(stats_column_read),
            t!(stats_column_written),
            t!(stats_column_unsplit),
            t!(stats_column_cache_read),
            t!(stats_column_cache_written),
            t!(stats_column_hit_rate),
        ]
        .iter()
        .flat_map(|column| column.split_whitespace())
        .collect();
        assert_eq!(heading, expected, "{report}");
        let unknown = t!(stats_service_unknown);
        assert_eq!(
            stats_rows_of(&report),
            [
                vec![
                    "split", unknown, "2", "5", "1000", "900", "100", "0", "0", "0", "-"
                ],
                vec![
                    "old", unknown, "1", "3", "40", "0", "0", "40", "0", "0", "-"
                ],
                vec![
                    t!(stats_row_total),
                    "3",
                    "8",
                    "1040",
                    "900",
                    "100",
                    "40",
                    "0",
                    "0",
                    "-"
                ],
            ],
            "{report}"
        );
    }

    /// The model that spent the most is first, and the total is last whatever it is called.
    #[test]
    fn a_table_with_models_lists_the_one_that_spent_most_first_and_the_total_last() {
        let report = report(
            &Request {
                models: true,
                ..Request::default()
            },
            None,
            None,
            &totals(&[
                (Some("small"), spent(1, 2, 100)),
                (Some("big"), spent(1, 4, 9_000)),
                (None, spent(1, 0, 0)),
            ]),
        );

        let rows = stats_rows_of(&report);
        let unknown = t!(stats_service_unknown);
        assert_eq!(
            rows,
            [
                vec![
                    "big", unknown, "1", "4", "9000", "0", "0", "9000", "0", "0", "-"
                ],
                vec![
                    "small", unknown, "1", "2", "100", "0", "0", "100", "0", "0", "-"
                ],
                vec![
                    t!(stats_model_unknown),
                    unknown,
                    "1",
                    "0",
                    "0",
                    "0",
                    "0",
                    "0",
                    "0",
                    "0",
                    "-"
                ],
                vec![
                    t!(stats_row_total),
                    "3",
                    "6",
                    "9100",
                    "0",
                    "0",
                    "9100",
                    "0",
                    "0",
                    "-"
                ],
            ],
            "{report}"
        );
    }

    /// A model's name is what the server said it was. Two names that differ only in what a
    /// terminal would act on are one row, and nothing in the name reaches the screen as itself.
    #[test]
    fn a_model_name_reaches_a_row_with_nothing_a_terminal_would_act_on() {
        let report = report(
            &Request {
                models: true,
                ..Request::default()
            },
            None,
            None,
            &totals(&[
                (Some("evil\u{1b}[2Jmodel"), spent(1, 1, 10)),
                (Some("evil [2Jmodel"), spent(1, 1, 20)),
            ]),
        );

        assert!(!report.contains('\u{1b}'), "{report:?}");
        let rows: Vec<&str> = report.lines().skip(3).collect();
        assert_eq!(rows.len(), 2, "{report}");
        assert!(rows[0].starts_with("evil [2Jmodel"), "{report}");
        assert_eq!(
            rows[0].split_whitespace().rev().nth(6),
            Some("30"),
            "the two names were not one row: {report}"
        );
    }

    /// The sentence is what tells a person which sessions the figures are about, so each of the
    /// two things that narrow them has to be in it, and one day is not "1 days".
    #[test]
    fn the_sentence_says_how_far_back_and_where() {
        let here = Path::new("/w/one");
        assert_eq!(scope(None, None), t!(stats_scope_everything));
        assert_eq!(scope(Some(7), None), t!(stats_scope_days, days = 7));
        assert_eq!(scope(Some(1), None), t!(stats_scope_days, days = 1));
        assert_ne!(scope(Some(1), None), scope(Some(2), None));
        assert!(scope(None, Some(here)).contains("/w/one"));
        let both = scope(Some(7), Some(here));
        assert!(both.contains("/w/one") && both.contains('7'), "{both}");
    }

    /// The directory is the person's own, but a directory in a checkout can be named anything.
    #[test]
    fn a_directory_with_an_escape_in_its_name_is_not_drawn_raw() {
        let named = Path::new("/w/one\u{1b}[2J");
        assert!(!scope(None, Some(named)).contains('\u{1b}'));
    }

    /// A quoted variable that expanded to nothing names no directory. Left bare it is this
    /// directory, and the other way round it must not be.
    #[test]
    fn an_empty_directory_after_project_is_refused_and_not_read_as_this_one() {
        assert_eq!(read(&["--project".to_string(), String::new()]), None);
        assert!(read(&["--project".to_string()]).is_some());
    }

    /// The figures line up by place value, which a name of wide characters breaks if the padding
    /// counts characters, since each takes two columns of the terminal.
    #[test]
    fn a_model_name_of_wide_characters_keeps_the_figures_in_their_columns() {
        let report = report(
            &Request {
                models: true,
                ..Request::default()
            },
            None,
            None,
            &totals(&[
                (Some("\u{6a21}\u{578b}"), spent(1, 1, 10)),
                (Some("ab"), spent(1, 1, 5)),
            ]),
        );

        let widths: Vec<usize> = report
            .lines()
            .skip(2)
            .map(bravebot_tui::wrap::display_width)
            .collect();
        assert!(
            widths.iter().all(|columns| *columns == widths[0]),
            "the rows are not as wide as each other in the terminal: {widths:?}\n{report}"
        );
    }

    /// The largest count the cut and the sentence agree on is accepted, and the next is not.
    #[test]
    fn the_most_days_that_can_be_printed_back_are_accepted_and_one_more_is_not() {
        assert_eq!(
            read(&words("--days 9223372036854775807")),
            Some(Request {
                days: Some(i64::MAX as u64),
                ..Request::default()
            })
        );
        assert_eq!(read(&words("--days 9223372036854775808")), None);
        assert!(scope(Some(i64::MAX as u64), None).contains("9223372036854775807"));
    }

    /// A name with nothing a person could read in it, or with nothing left once the characters a
    /// terminal would act on are removed, would head a row with a blank label beside the `unknown`
    /// row. It is that row.
    #[test]
    fn a_model_name_with_nothing_left_after_cleaning_is_the_row_for_no_name() {
        let report = report(
            &Request {
                models: true,
                ..Request::default()
            },
            None,
            None,
            &totals(&[
                (Some(""), spent(1, 1, 10)),
                (Some("\u{200b}\u{1b}"), spent(1, 2, 20)),
                (None, spent(1, 4, 40)),
            ]),
        );

        let rows = stats_rows_of(&report);
        let unknown = t!(stats_service_unknown);
        assert_eq!(
            rows,
            [
                vec![
                    t!(stats_model_unknown),
                    unknown,
                    "3",
                    "7",
                    "70",
                    "0",
                    "0",
                    "70",
                    "0",
                    "0",
                    "-"
                ],
                vec![
                    t!(stats_row_total),
                    "3",
                    "7",
                    "70",
                    "0",
                    "0",
                    "70",
                    "0",
                    "0",
                    "-"
                ],
            ],
            "{report}"
        );
    }

    /// The cache columns are the cache figures of the sessions that carry them, and the hit rate is
    /// what the cache served over what those sessions read, 450 of 600. A hit rate taken over every
    /// token read would read 37.5% here, counting the 600 tokens of a session that carries no cache
    /// figures, and a cache column swapped for its neighbour would put 40 under Cache read.
    #[test]
    fn the_cache_columns_and_the_hit_rate_count_the_sessions_that_carry_cache_figures() {
        let mut cache = bravebot_session::sessions::Split::default().cache;
        cache.read_tokens = 450;
        cache.written_tokens = 40;
        let cached = Spent {
            sessions: 1,
            turns: 2,
            tokens: 700,
            split: bravebot_session::sessions::Split {
                read: 600,
                written: 100,
                cache,
                cache_misses: Default::default(),
            },
            cache_sessions: 1,
            cache_sessions_read: 600,
            older_without_cache: 0,
        };
        let without = Spent {
            split: bravebot_session::sessions::Split {
                read: 600,
                written: 100,
                ..Default::default()
            },
            older_without_cache: 1,
            ..spent(1, 2, 700)
        };
        let report = report(
            &Request::default(),
            None,
            None,
            &totals(&[(Some("a"), cached), (Some("b"), without)]),
        );

        assert_eq!(
            stats_rows_of(&report),
            [vec![
                t!(stats_row_total),
                "2",
                "4",
                "1400",
                "1200",
                "200",
                "0",
                "450",
                "40",
                "75.0%"
            ]],
            "{report}"
        );
    }

    /// One model served by two services is two rows, each naming its service in a word this
    /// program chose, and the total is the sum of both. Rows grouped by model alone would be one.
    #[test]
    fn a_model_answered_by_two_services_is_a_row_for_each_service() {
        use bravebot_agent::BackendKind;

        let mut totals = Totals::default();
        for (service, spent) in [
            (Some(BackendKind::Bedrock), spent(1, 1, 300)),
            (Some(BackendKind::Gateway), spent(2, 2, 200)),
            (None, spent(1, 1, 100)),
        ] {
            totals.all.merge(spent);
            totals
                .by_model_and_service
                .insert((Some("claude".to_string()), service), spent);
        }
        let report = report(
            &Request {
                models: true,
                ..Request::default()
            },
            None,
            None,
            &totals,
        );

        let services: Vec<Vec<&str>> = stats_rows_of(&report)
            .into_iter()
            .map(|row| row[..3].to_vec())
            .collect();
        assert_eq!(
            services,
            [
                vec!["claude", t!(stats_service_bedrock), "1"],
                vec!["claude", t!(stats_service_gateway), "2"],
                vec!["claude", t!(stats_service_unknown), "1"],
                vec![t!(stats_row_total), "4", "4"],
            ],
            "{report}"
        );
    }

    /// `--periods` reaches the request beside the other words, and is refused typed twice or with
    /// a word after it.
    #[test]
    fn periods_reach_the_request_beside_the_models_and_the_project() {
        assert_eq!(
            read(&words("--periods --models --project /w/one")),
            Some(Request {
                days: None,
                periods: true,
                models: true,
                project: Some(Some(PathBuf::from("/w/one"))),
            })
        );
        // Read here and refused by the command, with a message of its own (CLI-44).
        assert_eq!(
            read(&words("--periods --days 3")),
            Some(Request {
                days: Some(3),
                periods: true,
                ..Request::default()
            })
        );
    }

    /// Totals holding today, this week and this month, and a total of one model.
    fn with_periods(today: Spent, week: Spent, month: Spent, all: Spent) -> Totals {
        let mut totals = totals(&[(Some("m"), all)]);
        totals.periods = Some(bravebot_session::stats::Periods { today, week, month });
        totals
    }

    /// The label of each row and its figures, the hit rate left out.
    fn labelled_rows(report: &str) -> Vec<(String, Vec<String>)> {
        report
            .lines()
            .skip(3)
            .map(|line| {
                let words: Vec<&str> = line.split_whitespace().collect();
                let figures = words.len() - 9;
                (
                    words[..figures].join(" "),
                    words[figures..words.len() - 1]
                        .iter()
                        .map(|word| word.to_string())
                        .collect(),
                )
            })
            .collect()
    }

    /// A row as [`labelled_rows`] gives it, for sessions with no split and no cache figures.
    fn row(label: &str, sessions: u64, turns: u64, tokens: u64) -> (String, Vec<String>) {
        let mut figures = vec![sessions.to_string(), turns.to_string()];
        figures.extend([tokens, 0, 0, tokens, 0, 0].map(|figure| figure.to_string()));
        (label.to_string(), figures)
    }

    /// With periods, the table has a row for today, this week and this month in that order, and
    /// the total last, so `tail -n 1` is still the total. Each period's figures sit on its own
    /// row: a row swapped with its neighbour reads other figures.
    #[test]
    fn a_table_by_period_has_today_this_week_and_this_month_above_the_total() {
        let report = report(
            &Request {
                periods: true,
                ..Request::default()
            },
            None,
            Some("Europe/Paris"),
            &with_periods(
                spent(1, 1, 10),
                spent(2, 3, 30),
                spent(3, 7, 70),
                spent(4, 15, 150),
            ),
        );

        assert_eq!(
            report.lines().next(),
            Some(t!(stats_scope_periods, zone = "Europe/Paris").as_str())
        );
        assert_eq!(
            labelled_rows(&report),
            [
                row(t!(stats_period_today), 1, 1, 10),
                row(t!(stats_period_week), 2, 3, 30),
                row(t!(stats_period_month), 3, 7, 70),
                row(t!(stats_row_total), 4, 15, 150),
            ],
            "{report}"
        );
    }

    /// With periods and models, the rows for each model are the ones `--models` gives alone, over
    /// the whole scope, and the periods are totals only, not split by model.
    #[test]
    fn a_table_by_period_with_models_has_the_model_rows_and_the_period_totals_only() {
        let report = report(
            &Request {
                periods: true,
                models: true,
                ..Request::default()
            },
            None,
            Some("UTC+01:00"),
            &with_periods(
                spent(1, 1, 10),
                spent(2, 3, 30),
                spent(3, 7, 70),
                spent(4, 15, 150),
            ),
        );

        assert_eq!(
            labelled_rows(&report),
            [
                row(&format!("m {}", t!(stats_service_unknown)), 4, 15, 150),
                row(t!(stats_period_today), 1, 1, 10),
                row(t!(stats_period_week), 2, 3, 30),
                row(t!(stats_period_month), 3, 7, 70),
                row(t!(stats_row_total), 4, 15, 150),
            ],
            "{report}"
        );
    }

    /// A clock no calendar can place is refused with a message of its own, so the command prints
    /// no periods cut from some other time.
    #[test]
    fn a_clock_no_calendar_can_place_is_refused_with_its_message() {
        assert_eq!(
            by_period(None, Scope::default()).map(|_| ()),
            Err(t!(stats_periods_no_calendar))
        );
    }

    /// The sentence under periods names the zone and says that a session counts whole under the
    /// period it was last written in, so "today" is not read as the tokens spent today. A zone
    /// name is the system's, and is drawn without anything a terminal would act on.
    #[test]
    fn the_sentence_by_period_names_the_zone_and_says_a_session_counts_whole() {
        let everywhere = periods_scope(None, "Europe/Paris");
        assert!(everywhere.contains("Europe/Paris"), "{everywhere}");
        assert!(everywhere.contains("Monday"), "{everywhere}");
        assert!(
            everywhere.contains("counts whole under the period it was last written in"),
            "{everywhere}"
        );
        let here = periods_scope(Some(Path::new("/w/one")), "UTC+01:00");
        assert!(
            here.contains("/w/one") && here.contains("UTC+01:00"),
            "{here}"
        );
        assert!(!periods_scope(None, "bad\u{1b}[2Jzone").contains('\u{1b}'));
    }
}
