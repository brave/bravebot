//! `bravebot reclaim [--clean] [--kind targets|tmp|all] [--path <dir>] [--json]`.
//!
//! Dry-run by default: scans and reports reclaimable items without deleting anything unless
//! `--clean` is passed ([RECLAIM](../../../docs/specs/reclaim.md)).

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use bravebot_agent::git::checkout::Size;
use bravebot_i18n::t;
use bravebot_session::reclaim::{
    CleanReport, Filter, Options, ScanReport, clean, resolve_target_root, scan,
};

use crate::exit::{Ending, fail};
use crate::progress;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Parsed {
    pub(crate) clean: bool,
    pub(crate) filter: Filter,
    pub(crate) path: Option<PathBuf>,
    pub(crate) json: bool,
}

pub(crate) fn parse_args(args: &[String]) -> Result<Parsed, String> {
    let mut do_clean = false;
    let mut filter = Filter::All;
    let mut path = None;
    let mut json = false;
    let mut index = 0usize;
    while index < args.len() {
        let arg = args[index].as_str();
        if arg == "--clean" {
            do_clean = true;
            index += 1;
        } else if arg == "--json" {
            json = true;
            index += 1;
        } else if arg == "--kind" {
            let Some(word) = args.get(index + 1).map(String::as_str) else {
                return Err(t!(cli_reclaim_kind_invalid).to_string());
            };
            filter = Filter::parse(word).ok_or_else(|| t!(cli_reclaim_kind_invalid).to_string())?;
            index += 2;
        } else if let Some(word) = arg.strip_prefix("--kind=") {
            filter = Filter::parse(word).ok_or_else(|| t!(cli_reclaim_kind_invalid).to_string())?;
            index += 1;
        } else if arg == "--path" {
            let Some(word) = args.get(index + 1).filter(|w| !w.is_empty()) else {
                return Err(t!(cli_reclaim_path_missing).to_string());
            };
            path = Some(PathBuf::from(word));
            index += 2;
        } else if let Some(word) = arg.strip_prefix("--path=") {
            if word.is_empty() {
                return Err(t!(cli_reclaim_path_missing).to_string());
            }
            path = Some(PathBuf::from(word));
            index += 1;
        } else {
            return Err(t!(cli_reclaim_unknown_option, option = arg));
        }
    }
    Ok(Parsed {
        clean: do_clean,
        filter,
        path,
        json,
    })
}

pub(crate) fn command(args: &[String]) -> ExitCode {
    let parsed = match parse_args(args) {
        Ok(parsed) => parsed,
        Err(complaint) => return fail(Ending::Argument, complaint),
    };
    let cwd = std::env::current_dir().ok();
    let home = bravebot_agent::home::profile();
    let target_root =
        match resolve_target_root(parsed.path.as_deref(), cwd.as_deref(), home.as_deref()) {
            Ok(root) => root,
            Err(complaint) => return fail(Ending::Argument, complaint),
        };
    let scan_checkout_targets = parsed.path.is_none();
    let mut options = Options::defaults(target_root, scan_checkout_targets);
    options.filter = parsed.filter;
    run_with(
        &options,
        parsed.clean,
        parsed.json,
        &mut std::io::stdout().lock(),
    )
}

pub(crate) fn run_with(
    options: &Options,
    do_clean: bool,
    json: bool,
    out: &mut impl Write,
) -> ExitCode {
    if do_clean {
        let report = clean(options);
        let code = if report.failed.is_empty() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
        if json {
            let Ok(encoded) = report.to_json_pretty() else {
                return ExitCode::FAILURE;
            };
            if writeln!(out, "{encoded}").is_err() {
                return ExitCode::FAILURE;
            }
            return code;
        }
        format_clean(&report, out);
        code
    } else {
        let report = scan(options);
        if json {
            let Ok(encoded) = report.to_json_pretty() else {
                return ExitCode::FAILURE;
            };
            if writeln!(out, "{encoded}").is_err() {
                return ExitCode::FAILURE;
            }
            return ExitCode::SUCCESS;
        }
        format_scan(&report, out);
        ExitCode::SUCCESS
    }
}

fn human_bytes(bytes: u64) -> String {
    Size { bytes, whole: true }.said()
}

fn format_scan(report: &ScanReport, out: &mut impl Write) {
    if report.items.is_empty() {
        writeln!(out, "{}", t!(cli_reclaim_nothing)).ok();
    } else {
        writeln!(
            out,
            "{}",
            t!(
                cli_reclaim_scan_heading,
                count = report.items.len(),
                size = human_bytes(report.total_bytes)
            )
        )
        .ok();
        for item in &report.items {
            writeln!(
                out,
                "  [{}] {} ({}) - {}",
                item.kind.as_str(),
                progress::printable_path(&item.path),
                human_bytes(item.bytes),
                item.why
            )
            .ok();
        }
        writeln!(out, "{}", t!(cli_reclaim_dry_run_hint)).ok();
    }
    if !report.kept.is_empty() {
        writeln!(
            out,
            "{}",
            t!(cli_reclaim_kept_heading, count = report.kept.len())
        )
        .ok();
        for kept in &report.kept {
            writeln!(
                out,
                "  [{}] {} - {}",
                kept.kind.as_str(),
                progress::printable_path(&kept.path),
                kept.why
            )
            .ok();
        }
    }
}

fn format_clean(report: &CleanReport, out: &mut impl Write) {
    if report.removed.is_empty() {
        writeln!(out, "{}", t!(cli_reclaim_removed_none)).ok();
    } else {
        writeln!(
            out,
            "{}",
            t!(
                cli_reclaim_clean_heading,
                count = report.removed.len(),
                size = human_bytes(report.freed_bytes)
            )
        )
        .ok();
        for item in &report.removed {
            writeln!(
                out,
                "  [{}] {} ({})",
                item.kind.as_str(),
                progress::printable_path(&item.path),
                human_bytes(item.bytes)
            )
            .ok();
        }
    }
    if !report.failed.is_empty() {
        writeln!(
            out,
            "{}",
            t!(cli_reclaim_failed_heading, count = report.failed.len())
        )
        .ok();
        for failed in &report.failed {
            writeln!(
                out,
                "  [{}] {} - {}",
                failed.kind.as_str(),
                progress::printable_path(&failed.path),
                failed.why
            )
            .ok();
        }
    }
    if !report.kept.is_empty() {
        writeln!(
            out,
            "{}",
            t!(cli_reclaim_kept_heading, count = report.kept.len())
        )
        .ok();
        for kept in &report.kept {
            writeln!(
                out,
                "  [{}] {} - {}",
                kept.kind.as_str(),
                progress::printable_path(&kept.path),
                kept.why
            )
            .ok();
        }
    }
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "tests fail by panicking")]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    #[test]
    fn reclaim_cli_parses_flags_and_emits_json() {
        let args = |xs: &[&str]| xs.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
        assert_eq!(
            parse_args(&args(&[])),
            Ok(Parsed {
                clean: false,
                filter: Filter::All,
                path: None,
                json: false,
            })
        );
        assert_eq!(
            parse_args(&args(&[
                "--clean",
                "--kind",
                "targets",
                "--path",
                "/tmp/project",
                "--json"
            ])),
            Ok(Parsed {
                clean: true,
                filter: Filter::Targets,
                path: Some(PathBuf::from("/tmp/project")),
                json: true,
            })
        );
        assert_eq!(
            parse_args(&args(&["--kind=tmp", "--path=/tmp/p"])),
            Ok(Parsed {
                clean: false,
                filter: Filter::Tmp,
                path: Some(PathBuf::from("/tmp/p")),
                json: false,
            })
        );
        assert!(parse_args(&args(&["--kind", "worktrees"])).is_err());
        assert!(parse_args(&args(&["--kind", "bogus"])).is_err());
        assert!(parse_args(&args(&["--path"])).is_err());
        assert!(parse_args(&args(&["--unknown"])).is_err());

        let dir = std::env::temp_dir().join(format!("bravebot-reclaim-cli-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).expect("tempdir");
        let opts = Options {
            target_root: None,
            scan_checkout_targets: false,
            state_dir: Some(dir.join("state")),
            sessions_root: Some(dir.join("sessions")),
            temp_roots: Vec::new(),
            filter: Filter::All,
            min_age: Duration::from_secs(3 * 24 * 60 * 60),
            now: SystemTime::now(),
            check_procs: false,
            platform_supports_locks: true,
        };
        let mut buf = Vec::new();
        let code = run_with(&opts, false, true, &mut buf);
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(buf).expect("utf8");
        assert!(text.contains("\"mode\": \"dry-run\""), "{text}");
        std::fs::remove_dir_all(&dir).ok();
    }
}
