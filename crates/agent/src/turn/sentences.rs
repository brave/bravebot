//! The sentences a quarantined tool result carries beside its reference.
//!
//! Each is built from what the driver already holds: the tool's name, whether its output was cut
//! short, how a command was run, and the size of what it printed. None reads the content that was
//! quarantined, which is why they can live apart from the presentation of it in `one_turn`.

use super::{NOT_SHOWN_THIS_TURN, ReadOutputIs, STOP_BEING_ASKED};
use crate::tools::{Beside, Named};
use crate::workspace::Paging;

/// What a result says about a cap, written beside the reference because the reference describes
/// shape and provenance, and a cap is neither: a search that stopped short would otherwise reach
/// the planner looking exactly like one that found everything there was.
pub(super) fn capped_note(tool: &str, incomplete: bool, paging: Option<Paging>) -> String {
    if incomplete {
        // Where the cap can be asked past, the offset is the advice:
        // narrowing is a guess, and a guess that misses loses the part
        // that was cut off.
        let rest = match paging {
            Some(Paging::Continue(offset)) => {
                format!("Ask again with offset {offset} for the rest.")
            }
            _ => "Narrow it, or work through a subdirectory to cover the rest.".to_string(),
        };
        format!(
            "\n\nThe {tool} stopped at a cap, so this result is incomplete: it \
             is a sample and not the whole answer. {rest}"
        )
    } else if let Some(Paging::PastTheEnd { found }) = paging {
        // The other end of the same contract. A page past the last match is
        // empty, and an empty result nobody explains reads as the pattern
        // having gone from the tree: the count is what says otherwise, and
        // it is written into a body the planner may not read.
        format!(
            "\n\nThat offset is past the last match. The {tool} found {} in \
             all, and the earlier ones are still there.",
            crate::tools::tally(found, "match", "matches")
        )
    } else {
        String::new()
    }
}

/// What a quarantined listing says about a cap, beside its references for the reason `capped_note`
/// is. `at_the_cap` is whether the listing holds as many entries as the cap over the whole walk
/// allows, and `cut` is each directory a per-directory cap cut, as its reference, how many of its
/// files were left out and how many of its subdirectories were left out (LIST-5). References and
/// numbers, never a name.
pub(super) fn listing_capped_note(
    incomplete: bool,
    at_the_cap: bool,
    cut: &[(String, usize, usize)],
) -> String {
    if !incomplete {
        return String::new();
    }
    let mut said = String::new();
    // `incomplete` is a cap or a directory that could not be opened and never the clock, which has
    // its own sentence, `listing_timed_out_note`.
    if cut.is_empty() || at_the_cap {
        said.push_str(
            " The listing stopped at that many entries and is incomplete: list a subdirectory to \
             see the rest.",
        );
    }
    if !cut.is_empty() {
        let files_cut = cut.iter().any(|(_, files, _)| *files > 0);
        let directories_cut = cut.iter().any(|(_, _, directories)| *directories > 0);
        // What the caps were and what each left out, in the words of the cut that happened.
        let caps = match (files_cut, directories_cut) {
            (true, true) => format!(
                "{} files and {} subdirectories",
                crate::workspace::MAX_FILES_PER_DIRECTORY,
                crate::workspace::MAX_SUBDIRECTORIES_PER_DIRECTORY
            ),
            (false, true) => format!(
                "{} subdirectories",
                crate::workspace::MAX_SUBDIRECTORIES_PER_DIRECTORY
            ),
            _ => format!("{} files", crate::workspace::MAX_FILES_PER_DIRECTORY),
        };
        let left_out = match (files_cut, directories_cut) {
            (true, true) => "files and subdirectories",
            (false, true) => "subdirectories",
            _ => "files",
        };
        let each: Vec<String> = cut
            .iter()
            .map(|(reference, files, directories)| {
                format!(
                    "{} of [{reference}]",
                    crate::tools::left_out_clause(*files, *directories, false)
                )
            })
            .collect();
        said.push_str(&format!(
            " The listing took at most {caps} from any one directory and is incomplete. Not \
             listed: {}. Each of those references is a directory the walk entered and cut, not \
             one it stopped at, and the {left_out} left out are in it. No argument takes a \
             reference to a directory, so to see the rest of one, list it by its name with no \
             depth if you know the name; otherwise list the directory you named with no depth, \
             which walks the whole tree up to {} entries.",
            each.join(", "),
            crate::workspace::MAX_ENTRIES
        ));
        if directories_cut {
            // A walk with no depth names files only, so it does not name the subdirectories left
            // out. It reaches the files under them, which is the same as for the files.
            said.push_str(
                " A listing with no depth names files only, so it shows what is under the \
                 subdirectories left out and names none of them.",
            );
        }
    }
    said
}

/// What a result says about a listing whose walk ran out of time, written beside the reference for
/// the reason `capped_note` is: the body that would carry it reaches nobody. `leading` is what
/// separates it from the sentence before, which differs between the per-entry reference and the one
/// reference of a listing that was kept back. Fixed words and no name (LIST-4).
pub(super) fn listing_timed_out_note(timed_out: bool, leading: &str) -> String {
    if !timed_out {
        return String::new();
    }
    format!(
        "{leading}The listing ran out of time before it had walked the whole tree and is \
         incomplete: {}.",
        crate::tools::LISTING_NARROWING
    )
}

/// What a result says about a listing whose walk read its directories by path because the system
/// cannot anchor a walk to the directories it opened, so a directory replaced by a link while it ran
/// may have been followed. Written beside the reference for the reason `listing_timed_out_note` is.
/// Fixed words and no name (LIST-6).
pub(super) fn listing_unanchored_note(unanchored: bool, leading: &str) -> String {
    if !unanchored {
        return String::new();
    }
    format!(
        "{leading}This system reads a listing's directories by path, so a directory replaced by a \
         link while the listing ran may have been followed and the listing may name files outside \
         the tree it was asked for; treat it as unchecked."
    )
}

/// What a result says after a `run` whose own words created an issue or a pull request and that
/// exited with status 0, in a session whose record holds no link of that kind (PANEL-18).
///
/// The session does not read the number from what the program printed, so the planner is told how
/// it learns it: from the next command it writes that names the number. Built from the kind the
/// command's words created and from whether a link of that kind is held, and from nothing a program
/// printed. Empty where no creation was seen or a link of that kind is held.
pub(super) fn creation_note(created: Option<crate::links::LinkKind>, held: bool) -> String {
    use crate::links::LinkKind;
    let (item, example) = match (created, held) {
        (Some(LinkKind::PullRequest), false) => ("pull request", "gh pr view <number>"),
        (Some(LinkKind::Issue), false) => ("issue", "gh issue view <number>"),
        _ => return String::new(),
    };
    format!(
        "The session's {item} link is not read from the address this command printed. A later \
         command that names the number, such as `{example}`, sets it.\n\n"
    )
}

/// What a result says about the symbolic links its walk did not enter, written beside the reference
/// for the reason `capped_note` is: the body that would carry it reaches nobody. A number and never a
/// name, from the count the walk kept while it read file types.
pub(super) fn links_note(tool: &str, links: usize) -> String {
    if links == 0 {
        return String::new();
    }
    match tool {
        // The entries of a listing follow on the same paragraph.
        "list_files" => format!(
            " {} not entered and {} not among them.",
            crate::tools::tally(links, "symbolic link was", "symbolic links were"),
            if links == 1 { "is" } else { "are" }
        ),
        _ => format!("\n\n{}.", crate::tools::search_links_clause(links)),
    }
}

/// What a result says about the lines of a search that were cut to the length a line is kept at,
/// written beside the reference for the reason `capped_note` is: the body that would carry it
/// reaches nobody. A number and never a line, from the count the workspace kept while it cut them
/// (SEARCH-16). `read_file` is named only where the turn's list holds it (TOOL-6).
pub(super) fn shortened_note(tool: &str, shortened: usize, read_file_offered: bool) -> String {
    if shortened == 0 || tool != "search" {
        return String::new();
    }
    format!(
        "\n\n{}.",
        crate::tools::search_shortened_clause(shortened, read_file_offered)
    )
}

/// What a result says about a call that used another spelling of the name it was given. Fixed
/// words and no name: the file's or directory's own name is not the planner's to be told
/// (LABEL-3), and the planner typed the other.
pub(super) fn respelled_note(respelled: Option<crate::tools::Respelled>) -> String {
    let noun = match respelled {
        None => return String::new(),
        Some(crate::tools::Respelled::File) => "file",
        Some(crate::tools::Respelled::Directory) => "directory",
    };
    format!(
        "\n\nNo {noun} is named exactly as given. This is the {noun} whose name differs only in \
         the kind of space it holds (U+0020, U+00A0 or U+202F; macOS puts U+202F before AM and \
         PM in a screenshot's name)."
    )
}

/// What a quarantined `read_file` says where a `run` redirection is why (READ-12), beside the
/// reference. Fixed words and no name. `edit` and `write` say whether this turn is offered
/// `edit_file` and `write_file`, which are named only where it is (TOOL-6).
pub(super) fn redirected_note(redirected: bool, edit: bool, write: bool) -> String {
    if !redirected {
        return String::new();
    }
    let mut note = String::from(
        "\n\nThis file is quarantined because a `run` redirection wrote to it. It stays so until \
         the file is vouched for or a whole write of trusted content replaces it.",
    );
    if edit {
        note.push_str(
            " To add to it and keep it readable, use edit_file rather than `>>`. edit_file is \
             refused while the file is quarantined, and the refusal says how it is vouched for.",
        );
    }
    if write {
        note.push_str(" write_file replaces the whole file, so it is not a way to append.");
    }
    note
}

/// What a result says about the parts of a server's answer its transport left out, beside the
/// reference for the reason `capped_note` is. A number and never a word of what was left out.
pub(super) fn left_out_note(left_out: usize) -> String {
    if left_out == 0 {
        return String::new();
    }
    format!(
        "\n\n{} left out of what the server returned: only its text and a picture of a type and a \
         size this client takes are kept.",
        crate::tools::tally(left_out, "part was", "parts were")
    )
}

/// How to see this one and how to stop being asked, for a run and
/// only for a run.
/// Without it the quarantine reads as a fact about running programs,
/// and a planner told once that a command it ran cannot be shown to it
/// stops running commands: it spent the rest of a session reading files
/// one at a time through read_file, having concluded that the shell was
/// a dead end. It is not one. The label is about who answered for the
/// command, and a person can answer for it.
///
/// From `printed_by` rather than the tool's name, which is the same
/// condition the provenance above is recorded under: a result carries a
/// command when a command produced it.
///
/// The half about vouching is left out where a record already stops the
/// asking for this exact line: no prompt will return there for anybody
/// to answer, so advice about what to press at one is advice about
/// something that will not happen, and `read_output` is then the whole
/// of what can be said.
///
/// Neither half holds where what a run printed is read with nobody
/// asked: nobody is shown what read_output releases, and a run
/// approved by the mode vouches for nothing. What holds there is that
/// read_output is a yes, and it is said without naming the mode: only
/// plan mode tells the planner which one it is in, since a model told
/// nobody is watching has been handed a reason to be bolder.
///
/// Screening asked for is neither of those, in any mode. A check's
/// word answers whenever it is safe, so the user is not shown that
/// output and a vouch stops no asking, and a word that objects keeps
/// the output back or puts it to the person, so read_output is not a
/// yes either. It is said to come back or be kept back, and nothing
/// more about what decides which (CHECK-9), in the same words in
/// every mode. A `read` asked for there is answered in the result
/// that ran it when the check finds nothing. When it does not, the
/// result says the output was not returned and where to go instead,
/// so the call does not read as a quarantined result with no
/// explanation, and without saying why.
///
/// `read` is an argument of run and of job_output. A result is pointed
/// at it only on a run's, where the sentence names run's own call; a
/// look at a job is not told to pass it. It is not offered again where
/// it was asked for: the output was then too long for one result, which
/// is said on a run's result and on a job's alike, or its release was
/// refused, which read_output reports.
///
/// Too long is said with where the rest is. Told only that, a planner
/// took read_output's result to be held to the same size and ran a
/// four-minute make check again through grep, when the whole log was
/// in the slot and a filter fed it through stdin_ref reads it there.
///
/// A turn whose list lacks `read_output` has nothing to be pointed at, and none of the sentences
/// that name it, or that lean on a release it makes, is said to it (TOOL-6). What is left is the
/// statement that the quarantine is about the command, the vouching sentence where a person is
/// asked about runs and no record stops the asking, which names no tool, `spawn_processor` as the
/// way to work with the output where the list holds it, and `read_file` where the list holds it.
/// The same holds for `read_file`: its sentence is said only to a list that holds it.
///
/// That list is told `read_output_is` as `Asked` whatever the mode, so the vouching sentence there
/// is decided by `runs_asked` instead: where the mode answers runs, no prompt is drawn and a run
/// it approved vouches for nothing (MODE-4), so the sentence is left out as the other arms leave
/// it out, and the result says that what was printed cannot be shown in this turn, in words that
/// name no mode (MODE-3).
///
/// A list that holds `spawn_agent` is told in every arm that a delegate is quarantined as it is, so
/// delegating the run does not make what it printed readable (DELEGATE-1). The sentence names no
/// other tool, since the reference's own description names `spawn_processor` wherever the list
/// holds it. It says nothing about vouching, so the arms that leave the vouching sentence out
/// still leave it out.
///
/// `printed_by` is whether a command produced the result, `runs_asked` is whether a person is
/// asked about a run in the mode as it stands, `bytes` is the size of what it printed where that
/// is known, `cap` is the largest result a run may hold, and `beside` is which of the tools named
/// here the turn's list holds.
#[expect(
    clippy::too_many_arguments,
    clippy::fn_params_excessive_bools,
    reason = "the facts of the result, the mode's answer and the list's tools are separate inputs"
)]
pub(super) fn run_advice(
    printed_by: bool,
    covered_by_record: bool,
    runs_asked: bool,
    read_output_is: ReadOutputIs,
    beside: Beside,
    tool: &str,
    read_asked: bool,
    bytes: Option<usize>,
    cap: usize,
) -> String {
    let read_file = if beside.holds(Named::ReadFile) {
        " To read a file, use read_file."
    } else {
        ""
    };
    let delegate = delegate_note(beside);
    // A run or a look at a job that asked to read, where the mode or a check answers, already gets
    // the size sentence in the arm for that case, so it is not told twice.
    let costs = if read_asked
        && (tool == "run" || tool == "job_output")
        && read_output_is != ReadOutputIs::Asked
    {
        String::new()
    } else {
        crate::tools::read_output_cost(bytes, cap, beside)
    };
    match (printed_by, covered_by_record, read_output_is) {
        (false, _, _) => String::new(),
        // Whatever the mode says, a list without `read_output` has no release for a `read` to make
        // early and nothing to call for a look at the output.
        (true, _, _) if !beside.holds(Named::ReadOutput) => {
            // That list is told `Asked` whatever the mode, so `read_output_is` adds nothing here.
            let vouching = vouching(runs_asked, ReadOutputIs::Asked, beside, covered_by_record)
                .map(|sentence| format!(" {sentence}"))
                .unwrap_or_default();
            let processor = if beside.holds(Named::SpawnProcessor) {
                " To work with what it printed, give the reference to spawn_processor."
            } else {
                ""
            };
            format!(
                "\n\nThis is about the command rather than about what it printed.{vouching}{delegate}{processor}{read_file}"
            )
        }
        (true, _, ReadOutputIs::Unasked) => {
            let in_the_result = match (tool, read_asked) {
                ("run", false) => {
                    " To have what a command prints come back in \
                         the result that ran it, call run with read: \
                         true."
                }
                ("run" | "job_output", true) if bytes.is_none_or(|bytes| bytes > cap) => {
                    " It is longer than a run's result may hold, so \
                         it was left out of this one. read_output is not \
                         held to that size and hands back all of it. To \
                         see part of it without running the command \
                         again, call run with a filter such as tail -n \
                         100 or grep, stdin_ref set to the reference, \
                         and read: true."
                }
                _ => "",
            };
            format!(
                "\n\nThis is about the command rather than about what \
                 it printed, and it is not the end of the road. To see \
                 this one, call read_output with the \
                 reference.{in_the_result}{costs}{delegate}{read_file}"
            )
        }
        (true, _, ReadOutputIs::ByACheck) => {
            let not_returned = match (tool, read_asked, bytes) {
                ("run", false, _) => {
                    " To have what a command prints come back in \
                         the result that ran it, call run with read: \
                         true."
                }
                (tool, true, Some(bytes))
                    if (tool == "run" || tool == "job_output") && bytes <= cap =>
                {
                    " Your read: true did not return it in this \
                     result, so read_output is the way to see it."
                }
                (tool, true, _) if tool == "run" || tool == "job_output" => {
                    " It is longer than a run's result may hold, so \
                     it was left out of this one. read_output is not \
                     held to that size and is the way to see all of \
                     it. To see part of it without running the \
                     command again, call run with a filter such as \
                     tail -n 100 or grep, stdin_ref set to the \
                     reference, and read: true."
                }
                _ => "",
            };
            format!(
                "\n\nThis is about the command rather than about \
                 what it printed, and it is not the end of the road. \
                 To see this one, call read_output with the \
                 reference.{not_returned}{costs}{delegate}{read_file}"
            )
        }
        (true, true, ReadOutputIs::Asked) => format!(
            "\n\nThis is about the command rather \
             than about what it printed, and it is not the end of the \
             road. To see this one, call read_output with the \
             reference.{costs}{delegate}{read_file}"
        ),
        (true, false, ReadOutputIs::Asked) => format!(
            "\n\nThis is about the command rather \
             than about what it printed, and it is not the end of the \
             road. To see this one, call read_output with the \
             reference.{costs} {STOP_BEING_ASKED}{delegate}{read_file}"
        ),
    }
}

/// The sentence a quarantined run's or job's result says about vouching, or `None`.
///
/// Where a person is asked about runs and about reading what they printed, and no record already
/// stops the asking for this line, it says how to stop being asked. Where the mode answers runs and
/// the list lacks `read_output`, no prompt is drawn and no vouch stops it, so it says the output
/// cannot be shown in this turn, naming no mode (MODE-3, MODE-4). Elsewhere it says nothing.
/// `run_advice` and the account of a finished job both take it from here.
pub(super) fn vouching(
    runs_asked: bool,
    read_output_is: ReadOutputIs,
    beside: Beside,
    covered_by_record: bool,
) -> Option<&'static str> {
    match (runs_asked, read_output_is, covered_by_record) {
        (false, _, _) if !beside.holds(Named::ReadOutput) => Some(NOT_SHOWN_THIS_TURN),
        (true, ReadOutputIs::Asked, false) => Some(STOP_BEING_ASKED),
        _ => None,
    }
}

/// What a quarantined result a command produced says about delegating the run: a delegate gets the
/// same reference and cannot read it either (DELEGATE-1), so a list that could start one is told
/// that before it reruns the command through one. A run's result and the account of an ended job
/// both say it (RUN-14).
///
/// Said only where the list holds `spawn_agent` (TOOL-6). It names no other tool: the reference's
/// own description names `spawn_processor` wherever the list holds it. It starts with a space, to
/// sit after the sentence before it.
pub(super) fn delegate_note(beside: Beside) -> &'static str {
    match beside.holds(Named::SpawnAgent) {
        false => "",
        true => {
            " A delegate is quarantined exactly as you are, so delegating this run does not make \
             what it printed readable."
        }
    }
}

/// What a result says when `read: true` was asked of `fetch_url`, a server's tool or
/// `spawn_processor` and the content still came back as a reference.
///
/// Where a person would be asked at `vet_content` anyway, `read` has nothing to answer and nothing
/// is said. Elsewhere the planner asked for the content in this result, so the result says it was
/// not returned and where to go instead, rather than reading as a quarantined result with no
/// explanation. A slot of 0 bytes is not named here: the trail says no check was made, and
/// there is nothing to see. `bytes` is the size the slot states, and `cap` is the largest result
/// a read may hold.
///
/// A result past the cap says what the cap is, the size it states and the approximate token cost
/// of `vet_content`, which releases the whole of it with no range or pattern and whose result
/// stays in every later request (VET-6). For `fetch_url`, and only where the list holds `run`, it
/// also names `run` with curl and a filter as the narrower route. Decided from the size, the cap,
/// the tool's name and the list, never from what the content holds. A server's tool and the walks
/// get no route, since curl is advice about a page.
pub(super) fn read_not_returned(
    read_asked: bool,
    vet_content_is: ReadOutputIs,
    bytes: Option<usize>,
    cap: usize,
    tool: &str,
    beside: Beside,
) -> String {
    match (read_asked, vet_content_is, bytes) {
        (false, _, _) | (_, ReadOutputIs::Asked, _) | (_, _, Some(0)) => String::new(),
        (true, _, Some(bytes)) if bytes <= cap => {
            "\n\nYour read: true did not return it in this result, so vet_content is the way to \
             see it."
                .to_string()
        }
        (true, _, _) => {
            let size = match bytes {
                Some(bytes) => format!(
                    " This one is {bytes} bytes, so vet_content costs about {} tokens, which \
                     stay in every later request.",
                    crate::tools::about_tokens(bytes)
                ),
                None => String::new(),
            };
            let narrower = if tool == "fetch_url" && beside.holds(Named::Run) {
                " To read part of the page instead, call run with curl piped to a filter such \
                 as grep or head, and read: true."
            } else {
                ""
            };
            format!(
                "\n\nIt is longer than a result may hold ({cap} bytes), so it was left out of \
                 this one. vet_content is the way to see it, and it releases the whole of it \
                 with no range or pattern.{size}{narrower}"
            )
        }
    }
}

/// What a quarantined `search` or `list_files` result says when the call did not ask to read and
/// repeating it with `read: true` would return the result: where the mode or a check answers
/// `vet_content`, so `read` has a release to make, and where the result fits in one.
///
/// Without it the reference names `vet_content` alone, and a planner follows that to a second call
/// and then a further round to use what it returned. Where a person answers `vet_content`, `read`
/// changes nothing (VET-6), so the planner is not sent to it. `fits` is whether the result is no
/// larger than a result may hold and not empty, which the caller reads off the reference's stated
/// size; a listing handed over as one reference per entry has no size, so it passes `true`.
///
/// Decided from the planner's argument, the mode and the tool's name, never from what the result
/// holds. It names no mode and no check (VET-5).
pub(super) fn read_would_release(
    tool: &str,
    read_asked: bool,
    vet_content_is: ReadOutputIs,
    fits: bool,
) -> String {
    match (tool, read_asked, vet_content_is, fits) {
        ("search" | "list_files", false, ReadOutputIs::Unasked | ReadOutputIs::ByACheck, true) => {
            format!(
                "\n\nTo read it without a vet_content call, repeat this {tool} call with read: \
                 true: that asks for the result to be released in the result that returns it."
            )
        }
        _ => String::new(),
    }
}

/// What a quarantined `search` result says to a run offered `read_file` and not `vet_content`,
/// which a delegate is: a `read_file` of a path it types offers to vouch for the file (TRUST-8),
/// which is the one way such a run has to read it. Where nobody can be asked and the mode does not
/// answer the offer (CLI-1) the offer is refused, so nothing is said, and a run offered
/// `vet_content` is told of `read: true` or of `vet_content` instead.
///
/// Decided from the tool's name, the offered list and whether the offer can be answered, which the
/// turn reads once from the mode when it starts, never from what the result holds. It names no
/// mode, because a person and the bypass mode both answer the offer.
pub(super) fn read_file_would_vouch(
    tool: &str,
    beside: Beside,
    vouch_answerable: bool,
) -> &'static str {
    if tool == "search"
        && beside.holds(Named::ReadFile)
        && !beside.holds(Named::VetContent)
        && vouch_answerable
    {
        "\n\nTo read a file yourself, give read_file its path: read_file offers to vouch for a file \
         nobody vouched for, and shows you what it holds where the offer is accepted."
    } else {
        ""
    }
}

/// Where git ran in a directory whose repository `read_git` opens: the output of git log or show
/// is what `read_git` answers with nobody asked, and for any other program, or a repository it
/// declines, the sentence is noise. `ran_git` is decided by the caller and not when the line ran,
/// so a line whose output is shown pays nothing.
///
/// Said only to a turn whose list holds `read_git`: a list without it has nothing to be pointed at
/// and the git output it was given is what there is (TOOL-6).
pub(super) fn history_note(ran_git: bool, beside: Beside) -> &'static str {
    if ran_git && beside.holds(Named::ReadGit) {
        " To read a repository's history, use read_git: it reads \
         .git without starting git, and in a trusted repository \
         nobody is asked."
    } else {
        ""
    }
}

/// What a `fetch_url` result says about its body: it was decoded as text, so a picture, archive or
/// other binary is altered and is not byte-exact (FETCH-5). The same words for every `fetch_url`
/// reference, so nothing the body or the server said decides it: no byte, no media type and no
/// decoding failure. Where the list holds `download_url` the sentence sends the planner to it for
/// a binary; where the turn holds it back for `load_tool` it names `load_tool` and not
/// `download_url`; elsewhere it names neither (TOOL-6, TOOL-8). Nothing for another tool.
pub(super) fn fetched_as_text_note(tool: &str, beside: Beside) -> &'static str {
    if tool != "fetch_url" {
        ""
    } else if beside.holds(Named::DownloadUrl) {
        "\n\nfetch_url decodes a body as text, so a picture, archive or other binary is altered \
         and is not byte-exact. Save one with download_url."
    } else if beside.loadable(Named::DownloadUrl) {
        "\n\nfetch_url decodes a body as text, so a picture, archive or other binary is altered \
         and is not byte-exact. Save one with the tool load_tool lists for downloading a URL to \
         a file."
    } else {
        "\n\nfetch_url decodes a body as text, so a picture, archive or other binary is altered \
         and is not byte-exact."
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `run_advice` for a list that holds every tool it names, which is what the text was written
    /// for and what the pins below read.
    fn advice(
        printed_by: bool,
        covered_by_record: bool,
        read_output_is: ReadOutputIs,
        tool: &str,
        read_asked: bool,
        bytes: Option<usize>,
        cap: usize,
    ) -> String {
        run_advice(
            printed_by,
            covered_by_record,
            true,
            read_output_is,
            Beside::every(),
            tool,
            read_asked,
            bytes,
            cap,
        )
    }
    const ABOUT: &str = "\n\nThis is about the command rather than about what it printed, and it is not the end of the road. To see this one, call read_output with the reference.";
    /// What a list holding `spawn_agent` is told about delegating the run, whatever else it holds.
    const DELEGATE: &str = " A delegate is quarantined exactly as you are, so delegating this run does not make what it printed readable.";

    /// TOOL-6, TOOL-8, FETCH-5. A fetch result names `download_url` where the list holds it, the
    /// tool `load_tool` lists where the turn holds it back, and neither otherwise, and says the
    /// body was decoded as text in all three. Only `fetch_url` carries it. The regressions it
    /// rejects are a sentence naming `download_url` to a list without it, a held-back tool that
    /// is not reached through `load_tool`, and the sentence added to another tool's result.
    #[test]
    fn a_fetch_result_names_download_url_only_as_the_turn_allows() {
        let decoded = "fetch_url decodes a body as text, so a picture, archive or other binary is \
                       altered and is not byte-exact.";
        let held = Beside::every();
        let direct = fetched_as_text_note("fetch_url", held);
        assert_eq!(direct, format!("\n\n{decoded} Save one with download_url."));

        let held_back = Beside::every()
            .without(Named::DownloadUrl)
            .with_loadable(&["download_url".to_string()]);
        let through_the_loader = fetched_as_text_note("fetch_url", held_back);
        assert!(through_the_loader.starts_with(&format!("\n\n{decoded}")));
        assert!(
            through_the_loader.contains("load_tool"),
            "{through_the_loader}"
        );
        assert!(
            !through_the_loader.contains("download_url"),
            "{through_the_loader}"
        );

        let neither =
            fetched_as_text_note("fetch_url", Beside::every().without(Named::DownloadUrl));
        assert_eq!(neither, format!("\n\n{decoded}"));

        assert_eq!(fetched_as_text_note("search", held), "");
        assert_eq!(fetched_as_text_note("run", held_back), "");
    }

    #[test]
    fn the_creation_sentence_follows_the_kind_and_whether_a_link_is_held() {
        use crate::links::LinkKind;
        let pull_request = creation_note(Some(LinkKind::PullRequest), false);
        let issue = creation_note(Some(LinkKind::Issue), false);
        assert!(pull_request.starts_with("The session's pull request link is not read"));
        assert!(pull_request.contains("`gh pr view <number>`"));
        assert!(pull_request.ends_with("\n\n"));
        assert!(issue.starts_with("The session's issue link is not read"));
        assert!(issue.contains("`gh issue view <number>`"));
        assert_ne!(pull_request, issue);
        assert_eq!(creation_note(Some(LinkKind::PullRequest), true), "");
        assert_eq!(creation_note(Some(LinkKind::Issue), true), "");
        assert_eq!(creation_note(None, false), "");
    }

    #[test]
    fn a_cut_short_result_with_an_offset_names_the_offset() {
        assert_eq!(
            capped_note("search", true, Some(Paging::Continue(40))),
            "\n\nThe search stopped at a cap, so this result is incomplete: it is a sample and not the whole answer. Ask again with offset 40 for the rest."
        );
    }

    #[test]
    fn a_cut_short_result_without_an_offset_says_to_narrow() {
        assert_eq!(
            capped_note("list_dir", true, None),
            "\n\nThe list_dir stopped at a cap, so this result is incomplete: it is a sample and not the whole answer. Narrow it, or work through a subdirectory to cover the rest."
        );
    }

    #[test]
    fn a_page_past_the_end_says_how_many_there_were() {
        assert_eq!(
            capped_note("search", false, Some(Paging::PastTheEnd { found: 1 })),
            "\n\nThat offset is past the last match. The search found 1 match in all, and the earlier ones are still there."
        );
        assert!(
            capped_note("search", false, Some(Paging::PastTheEnd { found: 3 }))
                .contains("found 3 matches in all")
        );
    }

    #[test]
    fn a_complete_result_has_no_cap_note() {
        assert_eq!(capped_note("search", false, None), "");
        // A cut-off wins over a stale past-the-end paging.
        assert!(
            capped_note("search", true, Some(Paging::PastTheEnd { found: 3 }))
                .contains("stopped at a cap")
        );
    }

    /// LIST-5: a quarantined listing cut per directory names each cut directory's reference with
    /// how many of its files were left out. The regressions it rejects: the whole-walk wording
    /// ("stopped at that many entries") for a listing that stopped at no such cap, a count dropped
    /// or paired with the wrong reference, and the sentence said for a complete listing.
    #[test]
    fn a_listing_cut_per_directory_names_each_reference_with_what_it_left_out() {
        let cut = [("ref:7".to_string(), 1_801, 0), ("ref:8".to_string(), 1, 0)];
        let said = listing_capped_note(true, false, &cut);
        assert_eq!(
            said,
            " The listing took at most 200 files from any one directory and is incomplete. Not \
             listed: 1801 files of [ref:7], 1 file of [ref:8]. Each of those references is a \
             directory the walk entered and cut, not one it stopped at, and the files left out \
             are in it. No argument takes a reference to a directory, so to see the rest of one, \
             list it by its name with no depth if you know the name; otherwise list the directory \
             you named with no depth, which walks the whole tree up to 2000 entries."
        );
        assert_eq!(listing_capped_note(false, false, &[]), "");
        assert_eq!(
            listing_capped_note(true, false, &[]),
            " The listing stopped at that many entries and is incomplete: list a subdirectory to \
             see the rest."
        );
        let both = listing_capped_note(true, true, &cut);
        assert!(
            both.contains("stopped at that many entries") && both.contains("1 file of [ref:8]"),
            "a listing cut both ways did not say both: {both}"
        );
    }

    /// LIST-5: a quarantined listing whose directories were cut only for their subdirectories
    /// names each reference with how many subdirectories were left out, says what a listing with
    /// no depth shows, and says nothing about files. The regressions it rejects: the count
    /// worded as files, the cap worded as 200 files, the sentence about files left out in it, no
    /// sentence about what a listing with no depth names, and the whole-walk wording for a listing
    /// that stopped at no such cap.
    #[test]
    fn a_listing_cut_for_subdirectories_names_each_reference_with_what_it_left_out() {
        let cut = [("ref:7".to_string(), 0, 1_801), ("ref:8".to_string(), 0, 1)];
        assert_eq!(
            listing_capped_note(true, false, &cut),
            " The listing took at most 200 subdirectories from any one directory and is \
             incomplete. Not listed: 1801 subdirectories of [ref:7], 1 subdirectory of [ref:8]. \
             Each of those references is a directory the walk entered and cut, not one it stopped \
             at, and the subdirectories left out are in it. No argument takes a reference to a \
             directory, so to see the rest of one, list it by its name with no depth if you know \
             the name; otherwise list the directory you named with no depth, which walks the whole \
             tree up to 2000 entries. A listing with no depth names files only, so it shows what \
             is under the subdirectories left out and names none of them."
        );
        let both_caps = listing_capped_note(true, true, &cut);
        assert!(
            both_caps.starts_with(" The listing stopped at that many entries and is incomplete: ")
                && both_caps.contains("1 subdirectory of [ref:8]"),
            "a listing cut for subdirectories and at the whole-walk cap did not say both: \
             {both_caps}"
        );
    }

    /// LIST-5: a quarantined listing with a directory cut for both files and subdirectories names
    /// it once with both counts, beside the directories cut one way, and names both caps. The
    /// regressions it rejects: one count dropped, the counts swapped between files and
    /// subdirectories, a count paired with the wrong reference, the cap worded for one kind of cut
    /// only, and the sentence about a listing with no depth missing where subdirectories were cut.
    /// A listing cut for files only has none of that wording.
    #[test]
    fn a_listing_cut_for_files_and_subdirectories_names_each_reference_with_both_counts() {
        let cut = [
            ("ref:7".to_string(), 1_801, 3),
            ("ref:8".to_string(), 1, 0),
            ("ref:9".to_string(), 0, 1),
        ];
        assert_eq!(
            listing_capped_note(true, false, &cut),
            " The listing took at most 200 files and 200 subdirectories from any one directory \
             and is incomplete. Not listed: 1801 files and 3 subdirectories of [ref:7], 1 file of \
             [ref:8], 1 subdirectory of [ref:9]. Each of those references is a directory the walk \
             entered and cut, not one it stopped at, and the files and subdirectories left out \
             are in it. No argument takes a reference to a directory, so to see the rest of one, \
             list it by its name with no depth if you know the name; otherwise list the directory \
             you named with no depth, which walks the whole tree up to 2000 entries. A listing \
             with no depth names files only, so it shows what is under the subdirectories left \
             out and names none of them."
        );
        let files_only = listing_capped_note(true, false, &[("ref:7".to_string(), 2, 0)]);
        assert!(
            !files_only.contains("subdirector") && !files_only.contains("names files only"),
            "a listing cut for files only spoke of subdirectories: {files_only}"
        );
    }

    /// LIST-4: the sentence for a listing that ran out of time is fixed words with no name, is
    /// written only for a listing that did, and is independent of the sentence about a cap: a listing
    /// the clock alone stopped has no cap sentence (its `incomplete` is false), and one both cut
    /// has both. The regression it rejects: the clock reported as the cap on entries, a sentence
    /// about time on a listing that finished, or the cap sentence dropped where the clock also ran
    /// out.
    #[test]
    fn a_timed_out_listing_is_told_beside_the_reference_and_not_as_a_cap() {
        assert_eq!(listing_timed_out_note(false, " "), "");
        assert_eq!(
            listing_timed_out_note(true, " "),
            " The listing ran out of time before it had walked the whole tree and is incomplete: \
             narrow it with a directory, a pattern or a depth."
        );
        assert!(listing_timed_out_note(true, "\n\n").starts_with("\n\nThe listing ran out"));
        // Only the clock stopped it, so nothing says a cap did.
        assert_eq!(listing_capped_note(false, false, &[]), "");
        // A cap stopped it too, so that sentence is said beside the clock's.
        assert!(
            listing_capped_note(true, true, &[])
                .starts_with(" The listing stopped at that many entries")
        );
    }

    /// LIST-6: a listing read by path is told beside the reference in fixed words with no name, and
    /// one read from a descriptor says nothing. The regression it rejects: the sentence said for an
    /// anchored walk, or dropped for a listing the planner may not read.
    #[test]
    fn a_listing_read_by_path_is_told_beside_the_reference() {
        assert_eq!(listing_unanchored_note(false, " "), "");
        let said = listing_unanchored_note(true, " ");
        assert!(said.starts_with(" This system reads a listing's directories by path"));
        assert!(said.ends_with("treat it as unchecked."), "{said}");
        assert!(listing_unanchored_note(true, "\n\n").starts_with("\n\nThis system"));
    }

    /// The regression it rejects: the link count dropped for a result the planner may not read,
    /// or the note naming something other than a count.
    #[test]
    fn links_not_entered_are_counted_beside_the_reference_and_no_note_means_none() {
        assert_eq!(links_note("search", 0), "");
        assert_eq!(links_note("list_files", 0), "");
        assert_eq!(
            links_note("list_files", 1),
            " 1 symbolic link was not entered and is not among them."
        );
        assert_eq!(
            links_note("search", 2),
            "\n\n2 symbolic links were not entered, so files behind them were not searched."
        );
    }

    #[test]
    fn lines_cut_are_counted_beside_the_reference_and_none_cut_means_no_note() {
        assert_eq!(shortened_note("search", 0, true), "");
        // Only a search cuts lines this way.
        assert_eq!(shortened_note("read_file", 3, true), "");
        assert_eq!(
            shortened_note("search", 1, true),
            "\n\n1 line was cut to 500 bytes and ends with \"… (line truncated)\"; read_file at the \
             line number shows more of it, up to 2000 characters a line."
        );
        assert_eq!(
            shortened_note("search", 2, true),
            "\n\n2 lines were cut to 500 bytes and end with \"… (line truncated)\"; read_file at the \
             line number shows more of each, up to 2000 characters a line."
        );
        // A turn whose list holds no `read_file` is not sent to it.
        let without = shortened_note("search", 2, false);
        assert_eq!(
            without,
            "\n\n2 lines were cut to 500 bytes and end with \"… (line truncated)\"."
        );
        assert!(!without.contains("read_file"));
    }

    #[test]
    fn a_result_no_command_printed_has_no_advice() {
        for is in [
            ReadOutputIs::Unasked,
            ReadOutputIs::ByACheck,
            ReadOutputIs::Asked,
        ] {
            assert_eq!(advice(false, false, is, "run", true, Some(1), 10), "");
            assert_eq!(advice(false, true, is, "read_file", false, None, 10), "");
        }
    }

    #[test]
    fn an_unasked_run_is_offered_the_read_flag_until_it_was_used() {
        let told = advice(
            true,
            false,
            ReadOutputIs::Unasked,
            "run",
            false,
            Some(1),
            10,
        );
        assert_eq!(
            told,
            format!(
                "{ABOUT} To have what a command prints come back in the result that ran it, call run with read: true.{DELEGATE} To read a file, use read_file."
            )
        );
        // Not a run: nothing about `read`.
        assert_eq!(
            advice(
                true,
                false,
                ReadOutputIs::Unasked,
                "job_output",
                false,
                Some(1),
                10
            ),
            format!("{ABOUT}{DELEGATE} To read a file, use read_file.")
        );
    }

    #[test]
    fn an_unasked_run_read_but_too_long_says_where_the_rest_is() {
        let long = format!(
            "{ABOUT} It is longer than a run's result may hold, so it was left out of this one. read_output is not held to that size and hands back all of it. To see part of it without running the command again, call run with a filter such as tail -n 100 or grep, stdin_ref set to the reference, and read: true.{DELEGATE} To read a file, use read_file."
        );
        assert_eq!(
            advice(
                true,
                false,
                ReadOutputIs::Unasked,
                "run",
                true,
                Some(11),
                10
            ),
            long
        );
        // An unknown size counts as too long.
        assert_eq!(
            advice(true, false, ReadOutputIs::Unasked, "run", true, None, 10),
            long
        );
        // At the cap it fit, so there is nothing to add.
        assert_eq!(
            advice(
                true,
                false,
                ReadOutputIs::Unasked,
                "run",
                true,
                Some(10),
                10
            ),
            format!("{ABOUT}{DELEGATE} To read a file, use read_file.")
        );
    }

    /// A look at a job that asked to read is told so as a run is: `job_output` takes `read` too.
    #[test]
    fn a_check_answering_says_the_output_was_not_returned_only_for_a_run_or_a_look_that_asked() {
        for tool in ["run", "job_output"] {
            assert_eq!(
                advice(true, false, ReadOutputIs::ByACheck, tool, true, Some(1), 10),
                format!(
                    "{ABOUT} Your read: true did not return it in this result, so read_output is the way to see it.{DELEGATE} To read a file, use read_file."
                )
            );
        }
    }

    /// RUN-ADVICE-1 (brave/bravebot#5505): a check-answered run that did not ask to read is told
    /// the same `read: true` route an unasked run already is, so it does not spend a separate
    /// `read_output` round trip for what it could have gotten in the first result.
    #[test]
    fn a_check_answering_offers_the_read_flag_to_a_run_that_did_not_ask() {
        assert_eq!(
            advice(
                true,
                false,
                ReadOutputIs::ByACheck,
                "run",
                false,
                Some(1),
                10
            ),
            format!(
                "{ABOUT} To have what a command prints come back in the result that ran it, call run with read: true.{DELEGATE} To read a file, use read_file."
            )
        );
        // job_output takes no `read` flag of its own, so it is not offered one.
        assert_eq!(
            advice(
                true,
                false,
                ReadOutputIs::ByACheck,
                "job_output",
                false,
                Some(1),
                10
            ),
            format!("{ABOUT}{DELEGATE} To read a file, use read_file.")
        );
    }

    #[test]
    fn a_check_answering_says_where_the_rest_is_for_output_past_the_cap() {
        let long = format!(
            "{ABOUT} It is longer than a run's result may hold, so it was left out of this one. read_output is not held to that size and is the way to see all of it. To see part of it without running the command again, call run with a filter such as tail -n 100 or grep, stdin_ref set to the reference, and read: true.{DELEGATE} To read a file, use read_file."
        );
        for bytes in [Some(11), None] {
            assert_eq!(
                advice(true, false, ReadOutputIs::ByACheck, "run", true, bytes, 10),
                long
            );
        }
    }

    #[test]
    fn a_person_asked_hears_about_vouching_only_where_no_record_stops_the_asking() {
        assert_eq!(
            advice(true, true, ReadOutputIs::Asked, "run", false, None, 10),
            format!("{ABOUT}{DELEGATE} To read a file, use read_file.")
        );
        assert_eq!(
            advice(true, false, ReadOutputIs::Asked, "run", false, None, 10),
            format!(
                "{ABOUT} To stop being asked, a person vouching for every stage of the exact command makes what it prints visible from then on.{DELEGATE} To read a file, use read_file."
            )
        );
    }

    /// The cost sentence the issue asks for, for a stated size of 400000 bytes against a cap of 10.
    const COST: &str = " read_output returns all 400000 bytes of it, about 100000 tokens, which stay in every later request. To read part of it without running the command again, call run with a filter such as tail -n 100 or grep, stdin_ref set to the reference, and read: true.";

    /// The regression it rejects (brave/bravebot#3777): a result of hundreds of kilobytes pointing
    /// at `read_output` with no word that it returns all of it or that `stdin_ref` reads part. A
    /// job's result and a run that did not ask to read are the cases the issue names.
    #[test]
    fn output_past_the_cap_says_what_read_output_returns_and_how_to_read_part() {
        for (tool, asked) in [("job_output", false), ("run", false)] {
            for is in [
                ReadOutputIs::Unasked,
                ReadOutputIs::ByACheck,
                ReadOutputIs::Asked,
            ] {
                let text = advice(true, true, is, tool, asked, Some(400_000), 10);
                assert!(text.contains(COST), "{tool} {is:?}: {text}");
            }
        }
    }

    /// The regression it rejects: the sentence said for every result, which spends the planner's
    /// context on advice about output that was small, or the cap compared with `>=`.
    #[test]
    fn output_within_the_cap_or_of_no_stated_size_says_nothing_of_its_cost() {
        for size in [Some(0), Some(9), Some(10), None] {
            for is in [
                ReadOutputIs::Unasked,
                ReadOutputIs::ByACheck,
                ReadOutputIs::Asked,
            ] {
                let text = advice(true, true, is, "job_output", false, size, 10);
                assert!(!text.contains("bytes of it"), "{size:?} {is:?}: {text}");
            }
        }
        assert!(
            advice(
                true,
                true,
                ReadOutputIs::Asked,
                "job_output",
                false,
                Some(11),
                10
            )
            .contains("returns all 11 bytes of it, about 2 tokens")
        );
    }

    /// The regression it rejects: the cost said twice in a result whose arm already says
    /// read_output hands back all of it, for a run that asked to read.
    #[test]
    fn a_run_that_asked_to_read_is_not_told_the_cost_twice() {
        for is in [ReadOutputIs::Unasked, ReadOutputIs::ByACheck] {
            let text = advice(true, false, is, "run", true, Some(400_000), 10);
            assert!(!text.contains("bytes of it"), "{is:?}: {text}");
            assert_eq!(text.matches("tail -n 100").count(), 1, "{is:?}: {text}");
        }
    }

    /// RUN-21 and RUN-22 for `job_output`: a look that asked to read past the cap is told it is
    /// longer than a result may hold, where the rest is, and the cost once, wherever the mode or a
    /// check answers. The sentence is chosen by the tool's name and the size the slot states.
    /// The regression it rejects is the sentence keyed on `run` alone, which left an unscreened
    /// bypass look with no word of why its `read` returned nothing.
    #[test]
    fn a_job_look_that_asked_to_read_past_the_cap_is_told_why_once() {
        for is in [ReadOutputIs::Unasked, ReadOutputIs::ByACheck] {
            let text = advice(true, true, is, "job_output", true, Some(400_000), 10);
            assert!(
                text.contains("It is longer than a run's result may hold"),
                "{is:?}: {text}"
            );
            assert!(!text.contains("bytes of it"), "{is:?}: {text}");
            assert_eq!(text.matches("tail -n 100").count(), 1, "{is:?}: {text}");
            assert!(
                !text.contains("call run with read: true."),
                "{is:?}: {text}"
            );
        }
        // Within the cap and not asked: nothing about read on a job's result.
        let text = advice(
            true,
            true,
            ReadOutputIs::Unasked,
            "job_output",
            false,
            Some(1),
            10,
        );
        assert!(!text.contains("read: true"), "{text}");
    }

    /// The regression it rejects: the filter half said to a list that cannot call `run`.
    #[test]
    fn the_filter_is_offered_only_where_the_list_holds_run() {
        let text = run_advice(
            true,
            true,
            true,
            ReadOutputIs::Asked,
            without(&["run"]),
            "job_output",
            false,
            Some(400_000),
            10,
        );
        assert!(
            text.contains("read_output returns all 400000 bytes of it, about 100000 tokens"),
            "{text}"
        );
        assert!(!text.contains("stdin_ref"), "{text}");
    }

    const NOT_RETURNED: &str = "\n\nYour read: true did not return it in this result, so vet_content is the way to see it.";
    /// The too-long sentence for a size and a list, with a fetch's route where `run` is on it.
    fn too_long(gate: ReadOutputIs, bytes: Option<usize>, tool: &str, beside: Beside) -> String {
        read_not_returned(true, gate, bytes, 10, tool, beside)
    }

    /// The regression it rejects: a sentence about a flag the planner did not pass, or about a
    /// content that was handed over, either of which tells the planner something false; and
    /// naming the flag where a person is asked at `vet_content` anyway, which the flag does not
    /// change.
    #[test]
    fn nothing_is_said_of_a_read_that_was_not_asked_or_has_nothing_to_answer() {
        for gate in [ReadOutputIs::Unasked, ReadOutputIs::ByACheck] {
            for bytes in [Some(5), Some(11), None] {
                assert_eq!(
                    read_not_returned(false, gate, bytes, 10, "fetch_url", Beside::every()),
                    ""
                );
            }
        }
        for bytes in [Some(0), Some(5), Some(11), None] {
            assert_eq!(
                read_not_returned(
                    true,
                    ReadOutputIs::Asked,
                    bytes,
                    10,
                    "fetch_url",
                    Beside::every()
                ),
                "",
                "a person is asked anyway, so the flag has nothing to answer ({bytes:?})"
            );
        }
        for gate in [ReadOutputIs::ByACheck, ReadOutputIs::Unasked] {
            assert_eq!(too_long(gate, Some(0), "fetch_url", Beside::every()), "");
        }
    }

    /// The regression it rejects: the size sentence used where the content fitted (the planner
    /// is then told to shorten a result that was not too long), or the cap compared with `<`
    /// so that a result of exactly the cap is called too long.
    #[test]
    fn a_read_that_fit_and_was_not_returned_says_so_and_names_vet_content() {
        for gate in [ReadOutputIs::Unasked, ReadOutputIs::ByACheck] {
            for bytes in [1, 10] {
                assert_eq!(
                    too_long(gate, Some(bytes), "fetch_url", Beside::every()),
                    NOT_RETURNED
                );
            }
        }
    }

    /// The regression it rejects: a result past the cap being told it was merely not returned,
    /// which sends the planner to ask again for the same thing, or the too-long sentence leaving
    /// out the cap, the size in bytes, the token cost `vet_content` would add (the bytes divided by
    /// four, as `read_output` states it), or that `vet_content` releases the whole of it (VET-6).
    #[test]
    fn a_read_past_the_cap_says_the_cap_the_size_the_cost_and_that_it_is_released_whole() {
        for gate in [ReadOutputIs::Unasked, ReadOutputIs::ByACheck] {
            let said = too_long(gate, Some(40_001), "fetch_url", Beside::every());
            for part in [
                "It is longer than a result may hold (10 bytes), so it was left out of this one.",
                "vet_content is the way to see it",
                "releases the whole of it with no range or pattern",
                "This one is 40001 bytes, so vet_content costs about 10000 tokens",
                "stay in every later request",
            ] {
                assert!(said.contains(part), "{gate:?}: missing '{part}': {said}");
            }
        }
    }

    /// The regression it rejects: a size of unknown size being given a figure ("0 bytes"), or
    /// the sentence not being said at all, which leaves a planner with a bare reference.
    #[test]
    fn a_read_of_unknown_size_says_it_is_too_long_and_states_no_figure() {
        for gate in [ReadOutputIs::Unasked, ReadOutputIs::ByACheck] {
            let said = too_long(gate, None, "fetch_url", without(&["run"]));
            assert!(
                said.contains("It is longer than a result may hold (10 bytes)")
                    && said.contains("vet_content is the way to see it"),
                "{gate:?}: {said}"
            );
            assert!(
                !said.contains("This one is") && !said.contains("tokens"),
                "{gate:?}: a figure for a size nobody stated: {said}"
            );
        }
    }

    /// The regression it rejects: the narrower route named where the list lacks `run` (a name the
    /// planner cannot call), left out of a fetch's sentence where it is there, or given to a
    /// server's tool or a walk, for which curl is no advice.
    #[test]
    fn a_fetch_past_the_cap_names_run_with_curl_only_where_run_is_on_the_list() {
        let route = "run with curl piped to a filter";
        let on = too_long(
            ReadOutputIs::Unasked,
            Some(99),
            "fetch_url",
            Beside::every(),
        );
        assert!(on.contains(route) && on.contains("read: true"), "{on}");
        let off = too_long(
            ReadOutputIs::Unasked,
            Some(99),
            "fetch_url",
            without(&["run"]),
        );
        assert!(!off.contains("curl") && !off.contains("run"), "{off}");
        for tool in ["search", "list_files", "mcp__forecast__forecast"] {
            let said = too_long(ReadOutputIs::Unasked, Some(99), tool, Beside::every());
            assert!(!said.contains("curl"), "{tool}: {said}");
        }
    }

    /// The regression it rejects: a quarantined search or listing that did not ask to read, in a
    /// mode where `read` has a release to make, being left to name `vet_content` alone, which costs
    /// the planner a second call and a further round.
    #[test]
    fn a_walk_that_did_not_ask_to_read_is_told_read_true_would_release_it() {
        for gate in [ReadOutputIs::Unasked, ReadOutputIs::ByACheck] {
            for tool in ["search", "list_files"] {
                let said = read_would_release(tool, false, gate, true);
                assert!(
                    said.contains(&format!("repeat this {tool} call with read: true")),
                    "{tool} {gate:?}: {said}"
                );
            }
        }
    }

    /// The regression it rejects: the advice given where `read` changes nothing (a person answers
    /// `vet_content`), where the call already asked, where the result is empty or past a result's
    /// size so a repeat would be kept back again, or for a tool that has no `read` to repeat with.
    #[test]
    fn nothing_is_said_of_read_true_where_it_would_release_nothing() {
        for tool in ["search", "list_files"] {
            assert_eq!(
                read_would_release(tool, false, ReadOutputIs::Asked, true),
                "",
                "{tool}: a person is asked at vet_content, so read has nothing to release"
            );
            for gate in [ReadOutputIs::Unasked, ReadOutputIs::ByACheck] {
                assert_eq!(
                    read_would_release(tool, true, gate, true),
                    "",
                    "{tool}: the call already asked"
                );
                assert_eq!(
                    read_would_release(tool, false, gate, false),
                    "",
                    "{tool}: the result is past a result's size or empty"
                );
            }
        }
        for tool in ["read_file", "run", "fetch_url", "read_git"] {
            assert_eq!(
                read_would_release(tool, false, ReadOutputIs::Unasked, true),
                "",
                "{tool}: not a walk"
            );
        }
    }

    #[test]
    fn the_history_sentence_appears_only_where_git_ran() {
        assert_eq!(history_note(false, Beside::every()), "");
        assert_eq!(
            history_note(true, Beside::every()),
            " To read a repository's history, use read_git: it reads .git without starting git, and in a trusted repository nobody is asked."
        );
    }

    /// A list that holds every tool except the named ones.
    fn without(names: &[&str]) -> Beside {
        [
            ("run", Named::Run),
            ("read_output", Named::ReadOutput),
            ("read_file", Named::ReadFile),
            ("read_git", Named::ReadGit),
            ("spawn_processor", Named::SpawnProcessor),
            ("spawn_agent", Named::SpawnAgent),
        ]
        .into_iter()
        .filter(|(name, _)| names.contains(name))
        .fold(Beside::every(), |beside, (_, named)| beside.without(named))
    }

    /// SEARCH-2, DELEGATE-12, D3 of #4722: a search in a run offered read_file and not
    /// vet_content, which a delegate is, is told that read_file of a path offers to vouch for the
    /// file, and nothing is said where any one of the three conditions fails. The faults it rejects
    /// are the sentence keyed on one or two of the three facts: said to a run that holds
    /// vet_content (which has read: true and vet_content), to one with no read_file (TOOL-6), to one
    /// where nobody can answer the offer to vouch (the offer is refused), or for a tool that is not
    /// search.
    #[test]
    fn a_search_names_read_file_only_where_it_is_the_one_route_and_can_be_answered() {
        let delegate = Beside::every().without(Named::VetContent);
        let said = read_file_would_vouch("search", delegate, true);
        assert!(said.contains("give read_file its path"), "{said}");
        assert!(said.contains("offers to vouch for a file"), "{said}");
        assert!(!said.contains("vet_content"), "{said}");
        assert!(!said.contains("bypass"), "{said}");
        assert_eq!(read_file_would_vouch("search", Beside::every(), true), "");
        assert_eq!(
            read_file_would_vouch("search", delegate.without(Named::ReadFile), true),
            ""
        );
        assert_eq!(read_file_would_vouch("search", delegate, false), "");
        for tool in ["list_files", "read_file", "run", "fetch_url"] {
            assert_eq!(read_file_would_vouch(tool, delegate, true), "", "{tool}");
        }
    }

    /// R31: a list that holds every tool reads what it always read, for every mode, record state,
    /// tool and read-ask. The pins above are for the full list too, so this ties the two entry
    /// points together: the full list is the helper's own.
    #[test]
    fn a_list_holding_every_tool_reads_the_text_it_always_did() {
        for is in [
            ReadOutputIs::Unasked,
            ReadOutputIs::ByACheck,
            ReadOutputIs::Asked,
        ] {
            for (record, tool, asked, bytes) in [
                (false, "run", false, Some(1)),
                (true, "run", true, Some(11)),
                (false, "job_output", false, None),
            ] {
                let text = run_advice(
                    true,
                    record,
                    true,
                    is,
                    Beside::every(),
                    tool,
                    asked,
                    bytes,
                    10,
                );
                assert!(text.starts_with(ABOUT), "{is:?}: {text}");
                assert!(
                    text.ends_with(&format!("{DELEGATE} To read a file, use read_file.")),
                    "{text}"
                );
            }
        }
    }

    /// The fault: the advice names `read_output` whatever the list holds, so a turn left without it
    /// is sent to a tool it was not offered. Every mode, record state, tool and read-ask is
    /// checked, and the text still says whose answer the quarantine is about.
    #[test]
    fn a_list_without_read_output_is_not_pointed_at_it_in_any_arm() {
        for is in [
            ReadOutputIs::Unasked,
            ReadOutputIs::ByACheck,
            ReadOutputIs::Asked,
        ] {
            for (record, tool, asked, bytes) in [
                (false, "run", false, Some(1)),
                (false, "run", true, Some(1)),
                (false, "run", true, Some(11)),
                (true, "run", true, None),
                (false, "job_output", false, None),
            ] {
                let text = run_advice(
                    true,
                    record,
                    true,
                    is,
                    without(&["read_output"]),
                    tool,
                    asked,
                    bytes,
                    10,
                );
                assert!(!text.contains("read_output"), "{is:?}: {text}");
                assert!(!text.contains("filter"), "{is:?}: {text}");
                assert!(!text.contains("read: true"), "{is:?}: {text}");
                assert!(
                    text.starts_with(
                        "\n\nThis is about the command rather than about what it printed."
                    ),
                    "{is:?}: {text}"
                );
            }
        }
    }

    /// Without `read_output` the advice keeps `read_file` and the vouching sentence, which names no
    /// tool, and drops the vouching sentence where a record already stops the asking.
    #[test]
    fn a_list_without_read_output_keeps_what_names_no_missing_tool() {
        let beside = without(&["read_output", "spawn_processor"]);
        assert_eq!(
            run_advice(
                true,
                false,
                true,
                ReadOutputIs::Asked,
                beside,
                "run",
                false,
                None,
                10
            ),
            format!(
                "\n\nThis is about the command rather than about what it printed. To stop being asked, a person vouching for every stage of the exact command makes what it prints visible from then on.{DELEGATE} To read a file, use read_file."
            )
        );
        assert_eq!(
            run_advice(
                true,
                true,
                true,
                ReadOutputIs::Asked,
                beside,
                "run",
                false,
                None,
                10
            ),
            format!(
                "\n\nThis is about the command rather than about what it printed.{DELEGATE} To read a file, use read_file."
            )
        );
    }

    /// The fault (brave/bravebot#3982): a list without `read_output`, where the mode answers runs,
    /// is told a vouch would stop the asking, though nobody is asked and a run the mode approved
    /// vouches for nothing. That list is told `Asked` as who answers a read whatever the mode, so
    /// every record state and both tools are checked with it, and the sentence that takes its place
    /// names no mode.
    #[test]
    fn a_list_without_read_output_is_not_told_of_vouching_where_the_mode_answers_runs() {
        let beside = without(&["read_output", "spawn_processor"]);
        for record in [false, true] {
            for tool in ["run", "job_output"] {
                assert_eq!(
                    run_advice(
                        true,
                        record,
                        false,
                        ReadOutputIs::Asked,
                        beside,
                        tool,
                        false,
                        None,
                        10
                    ),
                    format!(
                        "\n\nThis is about the command rather than about what it printed. What it printed cannot be shown to you in this turn.{DELEGATE} To read a file, use read_file."
                    ),
                    "{tool}, record {record}"
                );
            }
        }
        let with_processor = run_advice(
            true,
            false,
            false,
            ReadOutputIs::Asked,
            without(&["read_output", "read_file"]),
            "run",
            true,
            Some(1),
            10,
        );
        assert_eq!(
            with_processor,
            format!(
                "\n\nThis is about the command rather than about what it printed. What it printed cannot be shown to you in this turn.{DELEGATE} To work with what it printed, give the reference to spawn_processor."
            )
        );
    }

    /// The fault: a list without `read_output` is left with no way forward even where it holds
    /// `spawn_processor`, or is pointed at `spawn_processor` where it lacks it.
    #[test]
    fn a_list_without_read_output_is_pointed_at_spawn_processor_only_where_it_holds_it() {
        let with = run_advice(
            true,
            true,
            true,
            ReadOutputIs::Asked,
            without(&["read_output", "read_file"]),
            "run",
            false,
            None,
            10,
        );
        assert_eq!(
            with,
            format!(
                "\n\nThis is about the command rather than about what it printed.{DELEGATE} To work with what it printed, give the reference to spawn_processor."
            )
        );
        let without_it = run_advice(
            true,
            true,
            true,
            ReadOutputIs::Asked,
            without(&["read_output", "read_file", "spawn_processor"]),
            "run",
            false,
            None,
            10,
        );
        assert!(!without_it.contains("spawn_processor"), "{without_it}");
    }

    /// The fault: `read_file` is named whatever the list holds.
    #[test]
    fn a_list_without_read_file_is_not_pointed_at_it() {
        let beside = without(&["read_file"]);
        for is in [
            ReadOutputIs::Unasked,
            ReadOutputIs::ByACheck,
            ReadOutputIs::Asked,
        ] {
            let text = run_advice(true, true, true, is, beside, "run", false, Some(1), 10);
            assert!(!text.contains("read_file"), "{is:?}: {text}");
            assert!(
                text.contains("call read_output with the reference"),
                "{text}"
            );
        }
        assert_eq!(
            run_advice(
                true,
                true,
                true,
                ReadOutputIs::Asked,
                beside,
                "run",
                false,
                None,
                10
            ),
            format!("{ABOUT}{DELEGATE}")
        );
        let neither = without(&["read_output", "read_file", "spawn_processor"]);
        assert_eq!(
            run_advice(
                true,
                true,
                true,
                ReadOutputIs::Asked,
                neither,
                "run",
                false,
                None,
                10
            ),
            format!("\n\nThis is about the command rather than about what it printed.{DELEGATE}")
        );
        assert_eq!(
            run_advice(
                true,
                true,
                true,
                ReadOutputIs::Asked,
                neither.without(Named::SpawnAgent),
                "run",
                false,
                None,
                10
            ),
            "\n\nThis is about the command rather than about what it printed."
        );
    }

    /// brave/bravebot#3986. The regression it rejects: a quarantined run's advice silent about
    /// delegating, so a planner holding a reference it may not read starts a delegate to run the
    /// command again, and the delegate gets the same reference. Every arm says it, and none of them
    /// gains a vouching sentence it did not have (RUN-14) or a word naming the mode.
    #[test]
    fn a_quarantined_run_says_a_delegate_cannot_read_what_it_printed_either() {
        for is in [
            ReadOutputIs::Unasked,
            ReadOutputIs::ByACheck,
            ReadOutputIs::Asked,
        ] {
            for record in [false, true] {
                for (tool, asked, bytes) in [
                    ("run", false, Some(1)),
                    ("run", true, Some(11)),
                    ("job_output", false, None),
                ] {
                    let text = advice(true, record, is, tool, asked, bytes, 10);
                    assert!(text.contains(DELEGATE), "{is:?} {record}: {text}");
                    // The reference's description names `spawn_processor`; the sentence does not
                    // say it again.
                    assert!(
                        !text.contains("bounded question"),
                        "{is:?} {record}: {text}"
                    );
                    let vouches = !record && is == ReadOutputIs::Asked;
                    assert_eq!(text.contains("vouch"), vouches, "{is:?} {record}: {text}");
                    for word in ["mode", "bypass", "bypassed", "screening", "check"] {
                        assert!(
                            !text
                                .split(|c: char| !c.is_ascii_alphanumeric())
                                .any(|w| w == word),
                            "{word} in {is:?} {record}: {text}"
                        );
                    }
                }
            }
            let short = run_advice(
                true,
                false,
                true,
                is,
                without(&["read_output"]),
                "run",
                false,
                None,
                10,
            );
            assert!(short.contains(DELEGATE), "{is:?}: {short}");
            assert_eq!(short.matches("spawn_processor").count(), 1, "{short}");
        }
    }

    /// TOOL-6. The regression it rejects: the delegate sentence said to a list that cannot start a
    /// delegate, or naming `spawn_processor` to a list without it.
    #[test]
    fn the_delegate_sentence_follows_the_list() {
        for is in [
            ReadOutputIs::Unasked,
            ReadOutputIs::ByACheck,
            ReadOutputIs::Asked,
        ] {
            for beside in [
                without(&["spawn_agent"]),
                without(&["spawn_agent", "read_output"]),
            ] {
                let text = run_advice(true, false, true, is, beside, "run", false, Some(1), 10);
                assert!(!text.contains("delegat"), "{is:?}: {text}");
            }
            let text = run_advice(
                true,
                false,
                true,
                is,
                without(&["spawn_processor"]),
                "run",
                false,
                Some(1),
                10,
            );
            assert!(text.contains(DELEGATE), "{is:?}: {text}");
            assert!(!text.contains("spawn_processor"), "{is:?}: {text}");
        }
    }

    /// The fault: the history sentence is said to a list that lacks `read_git`.
    #[test]
    fn the_history_sentence_is_left_out_where_the_list_lacks_read_git() {
        assert_eq!(history_note(true, without(&["read_git"])), "");
        assert_eq!(history_note(false, without(&["read_git"])), "");
    }

    /// A result no command printed has no advice whatever the list holds.
    #[test]
    fn a_result_no_command_printed_has_no_advice_on_a_short_list() {
        assert_eq!(
            run_advice(
                false,
                false,
                true,
                ReadOutputIs::Asked,
                without(&["read_output", "read_file"]),
                "read_file",
                false,
                None,
                10
            ),
            ""
        );
    }
}
