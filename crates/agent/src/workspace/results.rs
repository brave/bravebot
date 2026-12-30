//! The caps on a walk, a search and a page, and the plain structs the file tools hand back. They
//! hold what was found and how much of it there was, and read no file themselves.

use bravebot_filetype::Decoding;
use std::time::Duration;

/// Caps on directory walks, so a large tree cannot stall a turn or flood the model's
/// context. Truncation is size hygiene, not filtering: nothing is inspected to decide
/// what to drop.
pub(crate) const MAX_ENTRIES: usize = 2_000;

/// How many files a depth-bounded listing takes from any one directory.
///
/// Without it a walk in name order spends the whole of [`MAX_ENTRIES`] on the first directory
/// that holds thousands of files, and every directory after it is missing from a listing whose
/// purpose is to show the shape of the tree (LIST-5). The directory is named in
/// [`Listing::partly_listed`] with how many files were left out of it.
///
/// Files and subdirectories are bounded by separate budgets, so a directory of 200 files and 200
/// subdirectories is listed whole. See [`MAX_SUBDIRECTORIES_PER_DIRECTORY`].
pub(crate) const MAX_FILES_PER_DIRECTORY: usize = 200;

/// How many subdirectories a depth-bounded listing takes from any one directory, whether the walk
/// goes into them or stops at them.
///
/// Without it a directory of thousands of subdirectories at the depth limit spends the whole of
/// [`MAX_ENTRIES`] on the subdirectories it names, and every directory after it is missing from a
/// listing whose purpose is to show the shape of the tree (LIST-5). The directory is named in
/// [`Listing::partly_listed`] with how many subdirectories were left out of it. Separate from
/// [`MAX_FILES_PER_DIRECTORY`], so the count of files left out does not depend on how many
/// subdirectories a directory holds.
pub(crate) const MAX_SUBDIRECTORIES_PER_DIRECTORY: usize = 200;

/// How many files a *search* may walk before it gives up on the rest.
///
/// Far above [`MAX_ENTRIES`] because the two caps guard different things. A listing's paths
/// are the answer and every one of them is spent on context, so a listing is capped at what
/// is worth reading. A search's paths are never shown: only matching lines are, and those
/// have their own cap in [`MAX_MATCHES`]. Holding a search to a listing's budget bought no
/// context back and cost whole subtrees, which is the failure that matters: a search that
/// stops after a couple of thousand files reports nothing for a needle it never looked for,
/// and nothing reads as an answer.
///
/// Walking is cheap: a path is a stat and a string. Reading is not, which is what
/// [`MAX_SEARCH_TIME`] is for.
///
/// Past what a tree a person works in usually holds, which is not the same as past every tree:
/// a monorepo or a checkout of generated sources reaches this, and
/// [`Workspace::with_search_caps`] is how one says so.
pub const MAX_SEARCH_FILES: usize = 100_000;

/// The largest source file a repository map reads, in bytes. Past it a file is generated or data.
pub(super) const MAX_MAP_FILE_BYTES: usize = 512 * 1024;

/// The most source a repository map reads in all, in bytes.
pub(super) const MAX_MAP_BYTES: usize = 32 * 1024 * 1024;

pub(super) const MAX_MATCHES: usize = 200;

/// The most bytes of a matching line, or of a context line, a search result keeps.
pub(crate) const MAX_MATCH_LINE: usize = 500;

/// What follows a line a result cut short, in `read_file` and in `search` alike, so a cut line is
/// told the same way by both tools (SEARCH-16).
pub(crate) const LINE_CUT_MARKER: &str = " … (line truncated)";

/// The most lines a search shows on each side of a match, whatever it asked for.
pub const MAX_SEARCH_CONTEXT: usize = 10;

/// How many context lines one search returns in all, beside the matches.
///
/// A cap of its own because the match cap cannot bound them: two hundred matches with the most
/// context each would be four thousand lines, a result the planner pays for in every later round.
/// Reached, the search keeps the matches and stops adding the lines around them, and says so.
pub(super) const MAX_CONTEXT_LINES: usize = 1_000;

/// How many characters the lines of one search result may come to in all, matches and context
/// lines together, counting a newline after each and a `--` line between groups of context.
///
/// The caps on matches, on context lines and on a line's length bound the *count* of what a result
/// holds, and together they allow several hundred thousand characters: 200 matches of 500
/// characters with 10 lines of context either side is over 2,000,000 before the 1,000-line context
/// cap applies, and 1,000 context lines of 500 characters alone is 500,000. A turn re-sends every
/// result with each later request, so the size of a result is paid for on every round until the
/// conversation is compacted. This bounds the size the way [`MAX_PAGE_CHARS`] bounds a page of a
/// file, about 4,000 tokens at four characters a token.
///
/// The figure leaves room under [`crate::tools::OUTPUT_CAP`] for the sentences the turn writes
/// beside the lines, so that a result that reached it is still one `read: true` releases
/// (SEARCH-14).
pub(crate) const MAX_SEARCH_CHARS: usize = 16_000;

// The sentences beside the lines of a capped result came to 101 to 235 bytes in the recorded
// session. A figure 300 under the release cap leaves room for them, so a result that reached the size
// is still one `read: true` releases. Non-ASCII text counts one character for several bytes and can
// still go over; that result stays behind a reference, as any result over the cap does.
const _: () = assert!(MAX_SEARCH_CHARS + 300 <= crate::tools::OUTPUT_CAP);

/// What the `--` line a result writes between two groups of context that are not adjacent costs,
/// counting its newline.
const GROUP_SEPARATOR_CHARS: usize = 3;

/// What one line of a result costs against [`MAX_SEARCH_CHARS`]: `path`, a separator, the line
/// number, a separator, the text and the newline after it. A match and a context line cost the same,
/// since they differ only in which separator they write. A line that was cut also costs the marker
/// written after its text (SEARCH-16).
///
/// In the rows of a search that named one file the path is not written, so `path_chars` is 0 there
/// and the line costs the line number, one separator, the text and the newline.
fn line_chars(path_chars: usize, line: usize, text: &str, cut: bool) -> usize {
    let separators = if path_chars == 0 { 1 } else { 2 };
    let marker = if cut {
        LINE_CUT_MARKER.chars().count()
    } else {
        0
    };
    path_chars + line.to_string().len() + separators + text.chars().count() + marker + 1
}

/// Drops the lines of a result past [`MAX_SEARCH_CHARS`], and reports whether it dropped anything
/// and whether what it dropped included a match.
///
/// The two lists are walked in file and line order, the order the result is written in, so what is
/// kept is a prefix of the result and a match is never kept while an earlier one is not. The first
/// line is always kept, so a result that found something never comes back empty because of the
/// budget. Only the lengths of lines the search already holds are read, and the answer is a pair of
/// booleans that the workspace carries and never branches the turn on.
///
/// A dropped match is one the caller has to treat as left behind, as it does a match cut by
/// [`MAX_MATCHES`], so that the offset it reports continues from the first one dropped. A dropped
/// context line is not: context counts toward neither the cap nor the offset.
///
/// `of_one_file` is whether the call named one file (SEARCH-11). The result then writes that path
/// once on a line of its own and none in front of a row (SEARCH-10), so the line is counted once and
/// each row without a path.
pub(super) fn keep_within_budget(
    matches: &mut Vec<Match>,
    around: &mut Vec<ContextLine>,
    of_one_file: bool,
) -> (bool, bool) {
    // Written only between context lines, as the renderer writes it: a result with none is the
    // matches one to a line.
    let separated = !around.is_empty();
    let mut spent = if of_one_file {
        matches.first().map_or(0, |m| m.path.chars().count() + 1)
    } else {
        0
    };
    let mut previous: Option<(&str, usize)> = None;
    let (mut kept_matches, mut kept_context) = (0usize, 0usize);
    while kept_matches < matches.len() || kept_context < around.len() {
        let take_match = match (matches.get(kept_matches), around.get(kept_context)) {
            (Some(m), Some(c)) => (m.path.as_str(), m.line) < (c.path.as_str(), c.line),
            (Some(_), None) => true,
            _ => false,
        };
        let (path, line, text, cut) = if take_match {
            let m = &matches[kept_matches];
            (m.path.as_str(), m.line, m.text.as_str(), m.cut)
        } else {
            let c = &around[kept_context];
            (c.path.as_str(), c.line, c.text.as_str(), c.cut)
        };
        let mut cost = line_chars(
            if of_one_file { 0 } else { path.chars().count() },
            line,
            text,
            cut,
        );
        if separated && previous.is_some_and(|(before, at)| before != path || at + 1 != line) {
            cost += GROUP_SEPARATOR_CHARS;
        }
        if spent + cost > MAX_SEARCH_CHARS && kept_matches + kept_context > 0 {
            break;
        }
        spent += cost;
        previous = Some((path, line));
        if take_match {
            kept_matches += 1;
        } else {
            kept_context += 1;
        }
    }
    let matches_cut = kept_matches < matches.len();
    let cut = matches_cut || kept_context < around.len();
    matches.truncate(kept_matches);
    around.truncate(kept_context);
    (cut, matches_cut)
}

/// How many files a `files` or `count` result lists.
///
/// The match cap does not bound them, since neither shape returns a match, and a common word can
/// name a hundred thousand files. A count's total is exact past it; the listing is what stops.
pub(super) const MAX_TALLIED_FILES: usize = 200;

/// How long a search may spend opening files, and a listing walking, where nothing configured
/// otherwise. A search's walk has no clock (SEARCH-9); a listing's stops at this (LIST-4).
///
/// The match cap already stops a *productive* search early. This is for the other one: a
/// pattern that matches nothing is read to the end of the tree, so on a large repository the
/// worst case is every file. A wall-clock budget bounds that without bounding the useful
/// case, and stopping is reported the same way the entry cap is, since the answer is partial
/// either way, and what the reader must not do is take it for complete.
///
/// Ten seconds is a guess about a filesystem rather than a fact about one, which is why
/// [`Workspace::with_search_caps`] exists: a network mount reads an order of magnitude slower
/// than a local disk, and nothing here can tell which it is on.
pub(super) const MAX_SEARCH_TIME: Duration = Duration::from_secs(10);

/// How many files a search tries to open before [`MAX_SEARCH_TIME`] may stop it (SEARCH-3).
///
/// The time cap counts seconds, and under load seconds buy fewer files: other searches sharing the
/// machine slow every file read, so the same query covered a dozen files on one run and the whole
/// tree on another. This counts the work, so a search covers at least this many files of its sorted
/// order whatever the load, and the clock bounds what comes after them. The count is of files the
/// loop tried, taken from the walk's list of paths, so no file's bytes decide it.
///
/// Searches only. A listing's walk, `read_git` and a status keep the clock alone.
pub(super) const MIN_SEARCH_READS: usize = 1_000;

/// Caps on a single paged read.
///
/// A turn re-sends the whole message history each round, so the cost of one oversized read
/// is paid repeatedly. These bound a page rather than the file: the rest stays reachable by
/// asking for a later offset.
///
/// The line cap counts characters, not bytes, for the reason READ-2 gives: a cap in bytes is
/// a different cap for every script, since 2000 bytes is 2000 characters of English and 666
/// of Japanese, so a line the clause allows in full comes back cut to a third and reported as
/// shortened. The price is that a page of four-byte characters costs up to four times the
/// bytes a page of ASCII does.
///
/// 2,000 lines is where this cap and [`MAX_PAGE_CHARS`] meet for source code, which averages
/// about 42 characters a line, so the character cap is the one that bounds a page. A lower line
/// cap ends a page of source at a fifth of the character budget and a file of a few thousand
/// lines takes several rounds, each re-sending the whole conversation.
pub(crate) const MAX_PAGE_LINES: usize = 2_000;

pub(crate) const MAX_LINE: usize = 2_000;

/// Characters in a whole page, counting a newline after each line. Without it the worst page is
/// `MAX_PAGE_LINES` x `MAX_LINE`, four million characters, which a minified bundle reaches in one read.
pub(crate) const MAX_PAGE_CHARS: usize = 100_000;

// A shortened line and its notice always fit, so a page is never empty because of the budget.
const _: () = assert!(MAX_LINE + 64 < MAX_PAGE_CHARS);

/// A bounded window of a file's lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// The lines in this window, each capped at [`MAX_LINE`] characters and all together at
    /// [`MAX_PAGE_CHARS`], so a page can end before the line limit does.
    pub lines: Vec<String>,
    /// Whether the file ends with a newline.
    ///
    /// Lost otherwise: the lines are joined back together with newlines between them and none
    /// after, so a file that went through a slot came back a byte shorter than it went in. That
    /// is a change to every file processed this way, and it shows up in the next diff somebody
    /// reads as "no newline at end of file".
    pub ends_with_newline: bool,
    /// 1-based number of the first line returned.
    pub first_line: usize,
    /// 1-based character each returned line starts at, 1 for a read from the start of its lines.
    /// A line shorter than this comes back empty.
    pub first_column: usize,
    /// Lines in the whole file, so a caller can tell there is more to ask for.
    pub total_lines: usize,
    /// How many returned lines were individually shortened.
    pub long_lines: usize,
    /// What to compare against the next look to see whether the file was written.
    ///
    /// See [`change_token`]. Of the whole file rather than of this window, so a paged read and a
    /// whole one describe the same file the same way: what is being watched is the file, and a
    /// window of it changing is not a different question.
    pub change_token: String,
    /// How the file's bytes became these lines. Anything but [`Decoding::Utf8`] means the lines are
    /// a reading of the file and not its bytes.
    pub decoding: Decoding,
}

impl Page {
    /// 1-based line number just past this window, when the file continues.
    pub fn next_line(&self) -> Option<usize> {
        let past = self.first_line + self.lines.len();
        (past <= self.total_lines).then_some(past)
    }
}

/// One grep hit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    /// Workspace-relative path.
    pub path: String,
    /// 1-based line number.
    pub line: usize,
    /// The matching line, truncated to [`MAX_MATCH_LINE`].
    pub text: String,
    /// Whether `text` is shorter than the line, because the line was over [`MAX_MATCH_LINE`] bytes.
    /// Decided from the line's length and nothing it says (SEARCH-16).
    pub cut: bool,
}

/// What shape a search's result takes.
///
/// A choice about the call and never about what was read, so it is routing: the walk and the match
/// loop are the same for all three, and what differs is what is kept from them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchOutput {
    /// The matching lines, as a search always returned them.
    #[default]
    Lines,
    /// Each file holding a match, once, and no line.
    Files,
    /// How many lines match in each file, and in all.
    Count,
}

impl SearchOutput {
    /// The mode a name asks for, or `None` for a name that is not one.
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "lines" => Some(Self::Lines),
            "files" => Some(Self::Files),
            "count" => Some(Self::Count),
            _ => None,
        }
    }

    /// Whether this result is a summary of the matches rather than the matches themselves.
    pub fn summarises(self) -> bool {
        self != Self::Lines
    }
}

/// A file holding matches, and how many lines in it match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileTally {
    /// Workspace-relative path.
    pub path: String,
    /// How many lines of the file match. 1 in a `files` result, which stops reading the file at the
    /// first.
    pub lines: usize,
}

/// A line shown beside a match because it is near one, and not because it matched.
///
/// Kept apart from [`Match`] so that it counts toward neither [`MAX_MATCHES`] nor an offset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextLine {
    /// Workspace-relative path.
    pub path: String,
    /// 1-based line number.
    pub line: usize,
    /// The line, truncated to [`MAX_MATCH_LINE`].
    pub text: String,
    /// Whether `text` is shorter than the line, as [`Match::cut`].
    pub cut: bool,
}

/// The result of a directory listing.
///
/// Carries whether a cap was reached, because a model shown exactly [`MAX_ENTRIES`] paths
/// with no notice will reason as though it saw the whole tree. Silent truncation is worse
/// than a short answer: it looks like completeness.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate fact about what the walk left out, and each is read on its own \
              by a sentence of its own"
)]
pub struct Listing {
    pub files: Vec<String>,
    /// Directories the walk stopped at because it had reached the depth it was given.
    ///
    /// Empty when the walk was unbounded, where every directory is descended into and the files
    /// beneath it are the listing. A bounded walk reports them because a listing of names with
    /// nothing said about the directories beside them describes a tree with no branches, and a
    /// planner reading one concludes the project has no source directory.
    pub directories: Vec<String>,
    /// Whether files or directories were left out because a cap was reached.
    pub truncated: bool,
    /// Whether the cap over the whole walk ([`MAX_ENTRIES`]) was reached, as against files or
    /// subdirectories left out by the per-directory caps alone. Implies `truncated`.
    pub at_the_cap: bool,
    /// Whether a directory beneath the one named could not be opened and was left out.
    ///
    /// A fact about the shape of the walk and never the directory's name: the error that opening
    /// it produced spells that name, which is a name out of the tree and would reach the planner
    /// as a sentence the driver wrote (LIST-2).
    pub unreadable: bool,
    /// How many symbolic links the walk met and did not enter.
    ///
    /// A number and never a name, for the same reason as `unreadable`. A directory made only of
    /// links lists as empty without it, and a planner reads an empty listing as an empty
    /// directory (LIST-6).
    pub links: usize,
    /// Directories a bounded walk took only part of, each as its name, how many of its files were
    /// left out and how many of its subdirectories were left out, in that order. A directory is
    /// here when it holds more than [`MAX_FILES_PER_DIRECTORY`] files or more than
    /// [`MAX_SUBDIRECTORIES_PER_DIRECTORY`] subdirectories, once, with a zero for the count that
    /// does not apply. The counts come from directory entries and no file's bytes. Empty for an
    /// unbounded walk, which the per-directory caps do not apply to.
    pub partly_listed: Vec<(String, usize, usize)>,
    /// Whether the walk stopped at the time budget ([`MAX_SEARCH_TIME`] unless the settings named
    /// another) with part of the tree not walked, so the listing is the head of the walk's order
    /// and not the whole of what it would have named (LIST-4).
    ///
    /// A fact about the walk and never a name, released the way `truncated` is. Not part of
    /// `truncated`, which is the caps, so a sentence about a cap is not said for a clock.
    pub timed_out: bool,
    /// Whether the walk read its directories by path because this system cannot hold a directory
    /// open and open each one beneath it, so a directory replaced by a link while the walk ran may
    /// have been followed and a name in the listing may belong to a tree outside the one asked for
    /// (LIST-6). False wherever the walk is anchored, which is every Unix.
    ///
    /// A fact about the platform and never a name, released the way `timed_out` is. Not part of
    /// `unreadable`, which says a directory could not be opened and is not set for a directory
    /// that opened.
    pub unanchored: bool,
}

/// The result of a repository map.
///
/// Labelled by the files it was built from, which are only ever files the trust map vouches for,
/// so a map is trusted whenever it is returned. What it says of the files it left out is a count
/// and never a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoMap {
    /// Files with their declarations, most referenced first. Empty when none was found.
    pub body: String,
    /// Declarations found in the files read.
    pub found: usize,
    /// Declarations the body shows.
    pub shown: usize,
    /// Source files read.
    pub files: usize,
    /// Source files left out because the trust map does not vouch for them.
    pub unvouched: usize,
    /// Source files left out for another reason: unreadable, over the size caps, or holding what
    /// looks like a credential. One count for the three, so the planner is not told which file
    /// held one.
    pub skipped: usize,
    /// Whether a cap on files or bytes stopped the walk or the reading short.
    pub truncated: bool,
    /// Whether a directory beneath the one named could not be opened.
    pub unreadable: bool,
    /// How many symbolic links the walk met and did not enter.
    ///
    /// A number and never a name, for the same reason as `unreadable`. A directory made only of
    /// links maps as one with no source files without it, and a planner reads that as a
    /// directory with nothing to map (MAP, not-covered note, tracked as
    /// [brave/bravebot#3404](https://github.com/brave/bravebot/issues/3404)).
    pub links: usize,
}

/// The result of a content search. Reports truncation for the same reason as [`Listing`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Matches {
    pub matches: Vec<Match>,
    /// The lines around the matches that were asked for, in file and line order, without a line
    /// that is itself one of `matches`. Empty for a search that asked for no context.
    pub context: Vec<ContextLine>,
    /// Whether the cap on context lines stopped the lines around some match being added.
    ///
    /// The matches are all there; it is the lines beside the later ones that are missing, which
    /// reads as those matches having nothing near them unless it is said.
    pub context_truncated: bool,
    /// What this result is: the lines in `matches`, or a summary in `tallies`.
    pub output: SearchOutput,
    /// Each file holding a match, in walk order, for a `files` or `count` search. Empty for lines.
    pub tallies: Vec<FileTally>,
    /// Whether the cap on listed files cut `tallies` short. `matched` still counts every match the
    /// walk read, so a `count` total stays whole.
    pub tallies_truncated: bool,
    /// Whether matches were left out because the match cap was reached or the result reached
    /// [`MAX_SEARCH_CHARS`]. Either way `first_match` plus the matches returned is where a further
    /// search continues.
    pub truncated: bool,
    /// Whether [`MAX_SEARCH_CHARS`] dropped any line of the result, a match or only context.
    pub size_truncated: bool,
    /// Whether files were left unopened because the walk hit its entry cap.
    ///
    /// A separate fact from `truncated` and the more dangerous of the two: a search that stopped
    /// short of the tree reports no matches for a needle it never looked for, which reads exactly
    /// like the needle not being there.
    pub unvisited: bool,
    /// Whether reading stopped because [`MAX_SEARCH_TIME`] ran out.
    ///
    /// Dangerous in the same way as `unvisited`, and for the same reason: what was not read
    /// cannot have matched.
    pub timed_out: bool,
    /// How many files the `include` glob selected.
    ///
    /// The number that separates the two ways a search comes back empty. Zero means the glob
    /// picked no files at all, so nothing was ever read and the result says nothing about
    /// whether the needle is in the tree: a broken query, not evidence. Anything above zero
    /// means files were read and the needle was not in them, which is evidence. Rendered as
    /// one message, those two are indistinguishable, and a reader who cannot tell them apart
    /// treats a typo as proof of absence.
    pub considered: usize,
    /// How many of the selected files were actually opened.
    ///
    /// Below `considered` when a cap or the clock stopped the read early. Reported so the
    /// question "was this search complete?" has an answer in the result rather than in
    /// another call.
    pub searched: usize,
    /// Whether a permission rule kept files out of the walk.
    ///
    /// The third reason a search read nothing, and the one the other two must not be mistaken
    /// for: a glob that selected no files is a query to rewrite, and a rule is not. Whether, never
    /// which: the names are what the rule is keeping back.
    pub withheld: bool,
    /// 1-based position of the first match returned, within all the matches found.
    ///
    /// 1 for a search that started at the beginning, and whatever offset was asked for otherwise.
    pub first_match: usize,
    /// What was returned plus what an offset passed over.
    ///
    /// Where `truncated` is set this is how far the search counted rather than how many matches the
    /// tree holds. It answers the one question a page cannot: an offset past the last match returns
    /// nothing, and nothing reads as the pattern being absent unless the count says otherwise.
    pub matched: usize,
    /// How many symbolic links the walk met and did not enter.
    ///
    /// A number and never a name. A search whose files are behind links reads nothing there, and
    /// without the count that reads as the pattern being absent or the glob being wrong (SEARCH-13).
    pub links: usize,
    /// Whether the call named one file as its target (SEARCH-11), so every row is from that file
    /// and its path is printed once above them rather than in front of each (SEARCH-10).
    ///
    /// Taken from whether the resolved target is a regular file, which is metadata of a path the
    /// routing gate vouched for. It is never inferred from the rows: a directory in which only one
    /// file matched is not a file named as the target, and is printed as a directory is.
    pub of_one_file: bool,
}

impl Matches {
    /// Whether the search returned nothing to show, in whichever shape it was asked for.
    pub fn is_empty(&self) -> bool {
        self.matches.is_empty() && self.tallies.is_empty()
    }

    /// How many of the lines in this result, matches and context together, were cut to
    /// [`MAX_MATCH_LINE`] bytes (SEARCH-16).
    ///
    /// Counted from the lines that are in the result, so a match an offset passed over or the size
    /// dropped is not in it. A number the workspace decides from lengths and the driver only
    /// carries.
    pub fn lines_shortened(&self) -> usize {
        self.matches.iter().filter(|m| m.cut).count()
            + self.context.iter().filter(|c| c.cut).count()
    }

    /// Where a further search continues, or that this page fell past the last match.
    ///
    /// `None` for an ordinary complete answer, and for one a cap other than the cap on matches
    /// stopped: a walk that gave up on the tree or ran out of time reached neither the end of the
    /// matches nor a count of them, so it has no page to offer and nothing to say about the end.
    /// Narrowing the search is the only advice left there.
    pub fn paging(&self) -> Option<Paging> {
        if self.unvisited || self.timed_out {
            return None;
        }
        if self.truncated {
            return Some(Paging::Continue(self.first_match + self.matches.len()));
        }
        (self.first_match > 1 && self.matches.is_empty() && self.matched > 0).then_some(
            Paging::PastTheEnd {
                found: self.matched,
            },
        )
    }
}

/// What a paged result has to say about the matches it did not return.
///
/// Either reaches the planner beside the reference rather than only inside the body, for the reason
/// a truncation notice does: by default the body is quarantined and the planner reads a reference
/// instead, so a sentence written into it reaches nobody who could act on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paging {
    /// The match cap cut the result short, and this offset asks for the rest.
    Continue(usize),
    /// The offset asked for is past the last match, and this many were found in all.
    ///
    /// Carried so that an empty page cannot be read as the pattern having gone from the tree
    /// between two calls. The count discloses no more than the body's own line count already does.
    PastTheEnd { found: usize },
}
