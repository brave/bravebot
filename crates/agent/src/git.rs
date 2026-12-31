//! A repository's history, read from the files under `.git` without starting git.
//!
//! git runs programs its configuration names: `core.fsmonitor` on a status, `gpg.program` on a
//! log that shows signatures, and `include.path` pulls that configuration in from anywhere. So
//! [GIT-1](../../../docs/specs/tools/read-git.md#GIT-1) answers here instead, where what a request
//! means is fixed by this file and no key in `.git/config` can add a program to it. The
//! configuration is read only to decline what this reader would get wrong: an include it would not
//! follow, a working tree somewhere else, a repository format or extension it does not know.
//!
//! Nothing here reasons about labels or the trust map. The workspace decides whether a repository
//! may be opened at all, from [`survey`]'s list of every file a read could touch, and passes in
//! which paths are withheld; this module reports which paths it showed, so the answer can carry
//! their labels too.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

use gix_hash::{Kind as HashKind, ObjectId};
#[cfg(test)]
use gix_object::Kind;

mod branches;
pub mod checkout;
pub(crate) mod config;
mod dates;
mod declined;
mod diff;
mod log;
mod objects;
mod out;
mod resolve;
mod revision;
mod search;
mod show;
mod stashes;
mod status;
mod survey;
mod tags;

pub use dates::parse_day;
pub use declined::Declined;
pub use out::Printed;
pub use revision::{is_range, path_in, plausible_ref};
pub use survey::{survey, survey_linked};

use config::check_config;
#[cfg(test)]
use dates::{day, stamp};
use objects::Objects;
use out::{Out, Text};
use revision::clean;
#[cfg(test)]
use revision::{Spec, spec};
use survey::read_if_present;
#[cfg(test)]
use tags::version_order;

/// Commits a log shows when the planner names no count.
pub const DEFAULT_COUNT: usize = 20;

/// The most commits one log shows, however many the planner asks for.
pub const MAX_COUNT: usize = 200;

/// A blob larger than this is described rather than shown or searched. Reading one means holding
/// it. A diff reads a larger one, up to [`MAX_DIFF_BLOB`].
const MAX_BLOB: u64 = 1 << 20;

/// A blob larger than this is not diffed. A diff holds both sides, and an escaped copy of each
/// that is the same size unless the side is not UTF-8, when it is at most four times as large. It
/// compares only the lines between the first difference and the last, so what it costs follows the
/// change, and a line diff over them stops at a fixed number of steps. The most a diff holds at
/// once is bounded by this, and the lists of line slices it makes by one entry per line of the
/// region, at most this many.
const MAX_DIFF_BLOB: u64 = 4 << 20;

/// Lines one answer carries before it is cut.
const MAX_LINES: usize = 2000;

/// Characters one line carries before it is cut: a minified file is one line.
const MAX_LINE_CHARS: usize = 2000;

/// Bytes one page of a log with messages carries, about 5,000 tokens. A page of whole messages
/// under [`MAX_LINES`] can still be over 100,000 bytes, and every later request in the turn sends
/// the answer again. A log without messages is one line per commit, and [`MAX_COUNT`] of those is
/// already about this size.
pub const MAX_LOG_PAGE_BYTES: usize = 20_000;

/// Bytes one diff, one show of a commit or a tag, and one page of a file carries, about 5,000
/// tokens. A diff under [`MAX_LINES`] and [`MAX_LINE_CHARS`] can hold several megabytes, and every
/// later request in the turn sends the answer again.
pub const MAX_ANSWER_BYTES: usize = 20_000;

/// How many symbolic refs a name is followed through, as git does.
const SYMBOLIC_DEPTH: usize = 5;

/// How many tags one revision is peeled through before it is called unreadable.
const PEEL_DEPTH: usize = 16;

/// How deep a tree is walked before it is called unreadable, so a crafted one cannot exhaust the
/// stack.
const TREE_DEPTH: usize = 256;

/// Hex digits of an id a log line or a tree listing shows.
const SHORT: usize = 10;

/// Hex digits of an id an `index` or `Merge:` line shows, as git prints them.
const ABBREV: usize = 7;

/// Bytes looked at for a NUL, which is how git decides a blob is binary.
const BINARY_PROBE: usize = 8000;

/// How many more commits a range's walk takes once every commit left is one it will not list, as
/// git's `limit_list` does, in case a commit clocked earlier still leads back into the range.
const SLOP: usize = 5;

/// The questions `read_git` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Query {
    Log,
    Show,
    Diff,
    Status,
    Tags,
    Search,
    /// The local and remote-tracking branches, with the one `HEAD` names marked (GIT-16).
    Branches,
    /// The object one revision names, its kind and its commit (GIT-17).
    Resolve,
    /// The stash's entries, newest first (GIT-18).
    Stashes,
    /// HEAD's tree against the index, as `git diff --cached` prints it. Asked only by the driver,
    /// for a commit message to be drafted from: [`Query::named`] never returns it, so no tool
    /// argument can ask for it.
    Staged,
}

impl Query {
    pub fn named(name: &str) -> Option<Query> {
        match name {
            "log" => Some(Query::Log),
            "show" => Some(Query::Show),
            "diff" => Some(Query::Diff),
            "status" => Some(Query::Status),
            "tags" => Some(Query::Tags),
            "search" => Some(Query::Search),
            "branches" => Some(Query::Branches),
            "resolve" => Some(Query::Resolve),
            "stashes" => Some(Query::Stashes),
            _ => None,
        }
    }

    /// The queries that take the argument `argument`, as words for a sentence. Only the arguments
    /// [`Query::refuse_untaken`] is given are listed.
    pub(crate) fn takers(argument: &str) -> &'static str {
        match argument {
            "count" | "skip" => "log, tags, search, branches and stashes",
            _ => "log",
        }
    }

    /// Whether this query uses `argument`, one of `count`, `skip`, `messages`, `since` and `until`.
    fn takes(self, argument: &str) -> bool {
        match argument {
            "count" | "skip" => matches!(
                self,
                Query::Log | Query::Tags | Query::Search | Query::Branches | Query::Stashes
            ),
            "messages" | "since" | "until" => self == Query::Log,
            _ => true,
        }
    }

    /// Refuse the first of `given` that this query does not take, by name. Each of them would
    /// otherwise be dropped, and the planner would read the answer as one to the question it
    /// asked ([GIT-5](../../../docs/specs/tools/read-git.md#GIT-5)).
    pub fn refuse_untaken(self, given: &[&'static str]) -> Result<(), Declined> {
        match given.iter().find(|argument| !self.takes(argument)) {
            Some(argument) => Err(Declined::NotTaken {
                argument,
                query: self,
            }),
            None => Ok(()),
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Query::Log => "log",
            Query::Show => "show",
            Query::Diff => "diff",
            Query::Status => "status",
            Query::Tags => "tags",
            Query::Search => "search",
            Query::Branches => "branches",
            Query::Resolve => "resolve",
            Query::Stashes => "stashes",
            Query::Staged => "staged",
        }
    }
}

/// One question, with every argument already a routing value the planner wrote.
pub struct Request<'a> {
    pub query: Query,
    pub revision: Option<&'a str>,
    /// Relative to the repository's root, not the workspace's.
    pub path: Option<&'a str>,
    pub count: usize,
    /// Commits a log matches and passes over before it lists any, as `git log --skip` does.
    pub skip: usize,
    /// Whether a log prints each commit's whole message beneath its line.
    pub messages: bool,
    /// The line of a file a show of `<revision>:<path>` starts at, counting from 1.
    pub offset: Option<usize>,
    /// The most lines of a file a show of `<revision>:<path>` prints, within [`MAX_LINES`].
    pub limit: Option<usize>,
    /// What a search looks for, compiled before the repository was opened.
    pub pattern: Option<&'a crate::regex::Regex>,
    /// Seconds since the epoch; a commit older than this is not shown and not walked past.
    pub since: Option<i64>,
    /// Seconds since the epoch; a commit newer than this is not shown but is walked past.
    pub until: Option<i64>,
    /// Whether a status lists each untracked file, as `status.showUntrackedFiles=all` does, in
    /// place of what the repository's configuration asks for. A directory of new files is then
    /// not one entry that names no file in it.
    pub every_untracked: bool,
    /// Which of the tools an answer's sentences point at the turn's list holds, so a sentence
    /// names `run` or `read_file` only where the planner has it.
    pub beside: crate::tools::Beside,
    pub deadline: Instant,
}

/// What a question produced.
#[derive(Debug, Default, Clone)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate fact about what the answer left out or stopped at, and a \
              sentence of its own reads each one: any combination of them can hold at once"
)]
pub struct Answer {
    pub text: String,
    /// Repository-relative paths whose contents or names the text shows.
    pub shown: Vec<String>,
    /// Whether a path was left out because the trust map withholds it.
    pub withheld: bool,
    /// Whether the text stops short of everything the question matched.
    pub cut: bool,
    /// Where a log, a list of tags or a search stopped with more to list, the `skip` that lists
    /// the next of them.
    pub next: Option<usize>,
    /// Where a show of a file stopped with more of its lines left, the `offset` that prints the
    /// next of them.
    pub next_line: Option<usize>,
    /// Whether a line of the text was shortened at the width each line is held to.
    pub shortened: bool,
    /// What a show printed, so the sentence appended to a cut answer names only the arguments
    /// that narrow it. `None` for any other question.
    pub showed: Option<Showed>,
    pub timed_out: bool,
    /// Each run of a file's lines the text printed, so each is scanned as a read of that file.
    pub printed: Vec<Printed>,
    /// The text with every line of a file's contents left blank: the ids, names and messages
    /// around them, which are `.git`'s own.
    pub around: String,
    /// What a status listed, as paths and not as text. `None` for any other question.
    pub listing: Option<Listing>,
}

/// What kind of object a show printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Showed {
    /// A commit, or the commit a tag points at.
    Commit,
    /// A directory as it stood at a revision.
    Tree,
    /// A file as it stood at a revision.
    File,
}

/// The paths a status listed, with whether it listed them all (CHECKOUT-13).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Listing {
    /// Paths git's short status shows as added, modified, replaced by another kind, or untracked
    /// as a file, relative to the repository's root.
    pub changed: Vec<String>,
    /// Paths it shows as deleted, in the index or in the working tree.
    pub removed: Vec<String>,
    /// False where the status left something out that it could have listed: a path a rule
    /// withholds, a file it did not compare, a conflict, an untracked directory it did not open,
    /// a path that is not text, or an answer that was cut or ran out of time.
    pub complete: bool,
}

/// A repository opened for reading, once [`survey`] has passed it.
pub struct Repository {
    /// The common directory: refs, objects, configuration and `info/`.
    git_dir: PathBuf,
    /// Where `HEAD` and `index` are read from. The same directory, except for a linked worktree,
    /// where it is the `worktrees/<id>` entry (CHECKOUT-12).
    admin: PathBuf,
    /// The working tree, where there is one to name.
    work_tree: Option<PathBuf>,
    /// The commit a status compares with in place of `HEAD`, set by [`Repository::compare_with`].
    base: Option<ObjectId>,
    /// Whether this is a linked worktree, whose `config.worktree` git reads from the entry and this
    /// reader does not read at all.
    linked: bool,
    refs: gix_ref::file::Store,
    objects: Objects,
    shallow: HashSet<ObjectId>,
}

impl Repository {
    /// Open the repository at `git_dir`, declining one whose configuration or refs ask for what
    /// this reader does not do.
    pub fn open(git_dir: &Path) -> Result<Self, Declined> {
        Self::open_at(
            git_dir,
            git_dir,
            git_dir.parent().map(Path::to_path_buf),
            false,
        )
    }

    /// Open the repository whose common directory is `common`, as the linked worktree at
    /// `work_tree` whose entry the driver recorded at `entry` (CHECKOUT-12). `HEAD` and `index` are
    /// the entry's; everything else is the common directory's. Nothing is read at `work_tree/.git`.
    pub fn open_linked(common: &Path, entry: &Path, work_tree: &Path) -> Result<Self, Declined> {
        Self::open_at(common, entry, Some(work_tree.to_path_buf()), true)
    }

    fn open_at(
        git_dir: &Path,
        admin: &Path,
        work_tree: Option<PathBuf>,
        linked: bool,
    ) -> Result<Self, Declined> {
        let configs: &[&str] = if linked {
            &["config"]
        } else {
            &["config", "config.worktree"]
        };
        for name in configs {
            if let Some(bytes) = read_if_present(git_dir, name)? {
                check_config(&bytes)?;
            }
        }
        if let Some(bytes) = read_if_present(git_dir, "packed-refs")?
            && bytes
                .split(|b| *b == b'\n')
                .any(|line| line.windows(14).any(|w| w == b" refs/replace/"))
        {
            return Err(Declined::Replaced);
        }
        let refs = if linked {
            gix_ref::file::Store::for_linked_worktree(
                admin.to_path_buf(),
                git_dir.to_path_buf(),
                HashKind::Sha1,
            )
        } else {
            gix_ref::file::Store::at(git_dir.to_path_buf(), HashKind::Sha1)
        };
        let objects = Objects::open(git_dir)?;
        let mut shallow = HashSet::new();
        if let Some(bytes) = read_if_present(git_dir, "shallow")? {
            for line in bytes.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
                let id = ObjectId::from_hex(line).map_err(|_| Declined::Unreadable)?;
                shallow.insert(id);
            }
        }
        Ok(Repository {
            git_dir: git_dir.to_path_buf(),
            admin: admin.to_path_buf(),
            work_tree,
            base: None,
            linked,
            refs,
            objects,
            shallow,
        })
    }

    /// Compare the index and the working tree with `commit`, a full object id the driver recorded,
    /// in a status, so what was committed since is listed with what was not (TRACE-14).
    pub fn compare_with(&mut self, commit: &str) -> Result<(), Declined> {
        let id = ObjectId::from_hex(commit.as_bytes()).map_err(|_| Declined::Unreadable)?;
        self.base = Some(id);
        Ok(())
    }

    /// Answer `request`. `withheld` says, for a repository-relative path, whether the trust map
    /// withholds it; such a path is left out of the answer, and the answer says one was.
    pub fn answer(
        &self,
        request: &Request<'_>,
        withheld: &dyn Fn(&str) -> bool,
    ) -> Result<Answer, Declined> {
        if request.query == Query::Status && request.revision.is_some() {
            return Err(Declined::StatusTakesNoRevision);
        }
        match (request.query, request.pattern) {
            (Query::Search, None) => return Err(Declined::SearchNeedsPattern),
            (Query::Search, Some(_)) | (_, None) => {}
            (query, Some(_)) => return Err(Declined::PatternIsForSearch(query)),
        }
        if request.query == Query::Tags && request.path.is_some() {
            return Err(Declined::TagsTakeNoPath);
        }
        if matches!(request.query, Query::Branches | Query::Stashes) && request.revision.is_some() {
            return Err(Declined::ListTakesNoRevision(request.query));
        }
        if matches!(
            request.query,
            Query::Branches | Query::Resolve | Query::Stashes
        ) && request.path.is_some()
        {
            return Err(Declined::ListTakesNoPath(request.query));
        }
        if request.query != Query::Show && (request.offset.is_some() || request.limit.is_some()) {
            return Err(Declined::LinesAreForShow(request.query));
        }
        let mut out = Out {
            text: Text::default(),
            shown: Vec::new(),
            printed: Vec::new(),
            withheld_any: false,
            timed_out: false,
            withheld,
            deadline: request.deadline,
            listing: None,
            listing_partial: false,
            every_untracked: request.every_untracked,
            beside: request.beside,
            next_line: None,
            showed: None,
        };
        let filter = match request.path {
            None => None,
            Some(path) => {
                let path = clean(path)?;
                if path.is_empty() {
                    None
                } else if withheld(&path) {
                    return Err(Declined::Withheld(path));
                } else {
                    Some(path)
                }
            }
        };
        let mut next = None;
        match request.query {
            Query::Log => next = self.log(&mut out, request, filter.as_deref())?,
            Query::Show => self.show(&mut out, request, filter.as_deref())?,
            Query::Diff => self.diff(&mut out, request, filter.as_deref())?,
            Query::Status => status::answer(self, &mut out, filter.as_deref())?,
            Query::Staged => status::staged(self, &mut out, filter.as_deref())?,
            Query::Tags => next = self.tags(&mut out, request)?,
            Query::Search => next = self.search(&mut out, request, filter.as_deref())?,
            Query::Branches => next = self.branches(&mut out, request)?,
            Query::Resolve => self.resolve_one(&mut out, request)?,
            Query::Stashes => next = self.stashes(&mut out, request)?,
        }
        let mut shown = out.shown;
        shown.sort();
        shown.dedup();
        let listing = out.listing.map(|mut listing| {
            listing.complete =
                !(out.listing_partial || out.withheld_any || out.timed_out || out.text.cut);
            listing
        });
        Ok(Answer {
            text: out.text.body,
            shown,
            withheld: out.withheld_any,
            cut: next.is_some() || out.next_line.is_some() || out.text.cut,
            shortened: out.text.shortened,
            next,
            next_line: out.next_line,
            showed: out.showed,
            timed_out: out.timed_out,
            printed: out.printed,
            around: out.text.around,
            listing,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gix_object::Write as _;

    use super::*;

    /// 2023-11-14 22:13:20 UTC.
    const T1: i64 = 1_700_000_000;
    const DAY: i64 = 86_400;

    /// The two refusals a deny rule causes are the only ones git would answer and this says nothing
    /// about. A `Read` rule does not bar a command line, so a sentence pointing at `run` would read
    /// as how to get past a rule somebody wrote, and which paths a command line may reach is the
    /// permission rules' question rather than this reader's.
    #[test]
    fn a_refusal_a_deny_rule_caused_points_at_nothing_else() {
        for declined in [
            Declined::Fenced,
            Declined::Withheld("src/key.pem".to_string()),
        ] {
            assert!(
                declined.instead().is_none(),
                "{declined:?} told the planner how to read past a deny rule"
            );
            assert!(
                !declined.describe("project").contains("run"),
                "{declined:?} told the planner how to read past a deny rule"
            );
        }
    }

    /// A repository built object by object, so no test needs git installed.
    struct Repo {
        root: PathBuf,
        git: PathBuf,
        loose: gix_odb::loose::Store,
    }

    impl Repo {
        fn new(name: &str) -> Repo {
            let root = crate::testutil::scratch_dir(&format!(
                "bravebot-git-{name}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&root);
            let git = root.join(".git");
            for dir in ["objects", "refs/heads", "refs/tags"] {
                std::fs::create_dir_all(git.join(dir)).expect("scratch repository");
            }
            std::fs::write(git.join("HEAD"), "ref: refs/heads/main\n").expect("HEAD");
            std::fs::write(
                git.join("config"),
                "[core]\n\trepositoryformatversion = 0\n",
            )
            .expect("config");
            let loose = gix_odb::loose::Store::at(git.join("objects"), HashKind::Sha1);
            Repo { root, git, loose }
        }

        fn object(&self, kind: Kind, bytes: &[u8]) -> ObjectId {
            self.loose.write_buf(kind, bytes).expect("object written")
        }

        fn blob(&self, text: &str) -> ObjectId {
            self.object(Kind::Blob, text.as_bytes())
        }

        /// A tree of `(mode, name, id)` entries, in any order.
        fn tree(&self, entries: &[(&str, &str, ObjectId)]) -> ObjectId {
            self.object(Kind::Tree, &tree_bytes(entries))
        }

        fn commit(
            &self,
            tree: ObjectId,
            parents: &[ObjectId],
            time: i64,
            message: &str,
        ) -> ObjectId {
            self.object(Kind::Commit, &commit_bytes(tree, parents, time, message))
        }

        /// Write `text` to `name` under `.git`.
        fn put(&self, name: &str, text: &str) {
            let path = self.git.join(name);
            std::fs::create_dir_all(path.parent().expect("inside .git")).expect("directory");
            std::fs::write(path, text).expect("written");
        }

        fn point(&self, name: &str, id: ObjectId) {
            self.put(name, &format!("{}\n", id.to_hex()));
        }

        fn opened(&self) -> Result<Repository, Declined> {
            survey(&self.git, Query::Log, later())?;
            Repository::open(&self.git)
        }

        fn ask(
            &self,
            query: Query,
            revision: Option<&str>,
            path: Option<&str>,
        ) -> Result<Answer, Declined> {
            self.opened()?
                .answer(&request(query, revision, path), &|_| false)
        }

        fn text(&self, query: Query, revision: &str) -> String {
            self.ask(query, Some(revision), None)
                .expect("answered")
                .text
        }
    }

    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn later() -> Instant {
        Instant::now() + Duration::from_secs(60)
    }

    fn request<'a>(query: Query, revision: Option<&'a str>, path: Option<&'a str>) -> Request<'a> {
        Request {
            query,
            revision,
            path,
            count: DEFAULT_COUNT,
            skip: 0,
            messages: false,
            offset: None,
            limit: None,
            pattern: None,
            since: None,
            until: None,
            every_untracked: false,
            beside: crate::tools::Beside::every(),
            deadline: later(),
        }
    }

    fn tree_bytes(entries: &[(&str, &str, ObjectId)]) -> Vec<u8> {
        let mut sorted = entries.to_vec();
        sorted.sort_by_key(|(mode, name, _)| {
            let mut key = name.as_bytes().to_vec();
            if *mode == "40000" {
                key.push(b'/');
            }
            key
        });
        let mut out = Vec::new();
        for (mode, name, id) in sorted {
            out.extend_from_slice(format!("{mode} {name}\0").as_bytes());
            out.extend_from_slice(id.as_bytes());
        }
        out
    }

    fn commit_bytes(tree: ObjectId, parents: &[ObjectId], time: i64, message: &str) -> Vec<u8> {
        let mut text = format!("tree {}\n", tree.to_hex());
        for parent in parents {
            text.push_str(&format!("parent {}\n", parent.to_hex()));
        }
        text.push_str(&format!(
            "author A U Thor <author@example.com> {time} +0000\n\
             committer C O Mitter <committer@example.com> {time} +0000\n\n{message}\n"
        ));
        text.into_bytes()
    }

    fn short(id: ObjectId, len: usize) -> String {
        id.to_hex_with_len(len).to_string()
    }

    /// Three commits a day apart on `main`: README added, then `src/lib.rs`, then README changed.
    struct History {
        repo: Repo,
        first: ObjectId,
        second: ObjectId,
        third: ObjectId,
        readme: ObjectId,
        changed: ObjectId,
        lib: ObjectId,
        src: ObjectId,
    }

    fn history(name: &str) -> History {
        let repo = Repo::new(name);
        let readme = repo.blob("hello\n");
        let first = repo.commit(repo.tree(&[("100644", "README", readme)]), &[], T1, "first");
        let lib = repo.blob("pub fn f() {}\n");
        let src = repo.tree(&[("100644", "lib.rs", lib)]);
        let second = repo.commit(
            repo.tree(&[("100644", "README", readme), ("40000", "src", src)]),
            &[first],
            T1 + DAY,
            "second",
        );
        let changed = repo.blob("hello\nworld\n");
        let third = repo.commit(
            repo.tree(&[("100644", "README", changed), ("40000", "src", src)]),
            &[second],
            T1 + 2 * DAY,
            "third",
        );
        repo.point("refs/heads/main", third);
        History {
            repo,
            first,
            second,
            third,
            readme,
            changed,
            lib,
            src,
        }
    }

    fn relative(git: &Path, files: &[PathBuf]) -> Vec<String> {
        let mut names: Vec<String> = files
            .iter()
            .map(|f| {
                f.strip_prefix(git)
                    .expect("under .git")
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        names.sort();
        names
    }

    /// The workspace holds each file this lists against the deny rules and the trust map, and
    /// holds nothing else: a file a read opens that is missing here is read unchecked, and a file
    /// listed that no read opens closes a repository to a rule about something read_git never
    /// shows.
    #[test]
    fn survey_lists_the_files_a_read_opens_and_none_it_does_not() {
        let h = history("survey");
        h.repo.put(
            "packed-refs",
            &format!(
                "# pack-refs with: peeled\n{} refs/tags/old\n",
                h.first.to_hex()
            ),
        );
        h.repo.point("FETCH_HEAD", h.second);
        h.repo.point("ORIG_HEAD", h.second);
        h.repo.put("objects/pack/pack-a.idx", "an index\n");
        h.repo.put("objects/pack/pack-a.pack", "its pack\n");
        let unread = [
            "hooks/pre-commit",
            "index",
            "description",
            "info/exclude",
            "logs/HEAD",
            "COMMIT_EDITMSG.lock",
            "refs/heads/main.lock",
            "refs/heads/.hidden",
            "objects/info/packs",
            "objects/pack/orphan.idx",
            "objects/pack/pack-a.keep",
            "objects/ab/not-an-object",
        ];
        for name in unread {
            h.repo.put(name, "not a ref\n");
        }

        let listed = relative(
            &h.repo.git,
            &survey(&h.repo.git, Query::Log, later()).expect("surveyed"),
        );

        for read in [
            "HEAD",
            "FETCH_HEAD",
            "ORIG_HEAD",
            "config",
            "packed-refs",
            "refs/heads/main",
            "objects/pack/pack-a.idx",
            "objects/pack/pack-a.pack",
        ] {
            assert!(
                listed.iter().any(|f| f == read),
                "{read} is read but not listed"
            );
        }
        let objects = listed.iter().filter(|f| f.starts_with("objects/")).count();
        assert_eq!(
            objects, 12,
            "every loose object and paired pack is listed: {listed:?}"
        );
        for unread in unread {
            assert!(
                !listed.iter().any(|f| f == unread),
                "{unread} is never read but is listed"
            );
        }
        // A tree of refs too large to list in time is declined rather than listed in part.
        assert_eq!(
            survey(&h.repo.git, Query::Log, Instant::now()),
            Err(Declined::TooSlow)
        );
    }

    /// A name under `.git` is matched as a file system that ignores case would open it, and listed
    /// as the reader spells it, so the workspace holds the one spelling against the rules. The
    /// index is listed for a status and a staged diff, and the info files for a status alone.
    #[test]
    fn a_name_under_git_in_another_case_is_listed_as_the_reader_spells_it() {
        let repo = Repo::new("survey-case");
        std::fs::remove_file(repo.git.join("config")).expect("config removed");
        let stored = [
            "Config",
            "CONFIG.worktree",
            "Packed-Refs",
            "SHALLOW",
            "Index",
            "info/EXCLUDE",
            "info/Attributes",
        ];
        for name in stored {
            repo.put(name, "\n");
        }
        let listed = |query| {
            relative(
                &repo.git,
                &survey(&repo.git, query, later()).expect("surveyed"),
            )
        };

        assert_eq!(
            listed(Query::Status),
            [
                "HEAD",
                "config",
                "config.worktree",
                "index",
                "info/attributes",
                "info/exclude",
                "packed-refs",
                "shallow",
            ]
        );
        assert_eq!(
            listed(Query::Staged),
            [
                "HEAD",
                "config",
                "config.worktree",
                "index",
                "packed-refs",
                "shallow"
            ]
        );
        assert_eq!(
            listed(Query::Log),
            [
                "HEAD",
                "config",
                "config.worktree",
                "packed-refs",
                "shallow"
            ]
        );
    }

    /// Each of these sends a read to files outside the ones [`survey`] listed, or answers with
    /// objects other than the ones stored, so a repository laid out this way is declined before
    /// anything in it is decoded.
    #[test]
    fn a_repository_whose_files_send_a_read_elsewhere_is_declined() {
        let file = Repo::new("declined-git-file");
        std::fs::remove_dir_all(&file.git).expect("removed");
        std::fs::write(&file.git, "gitdir: /elsewhere/.git\n").expect("git file");
        assert_eq!(
            survey(&file.git, Query::Log, later()),
            Err(Declined::LinkedGitDir)
        );

        let cases: [(&str, &str, Declined); 4] = [
            ("commondir", "../other/.git\n", Declined::CommonDir),
            (
                "objects/info/alternates",
                "/other/.git/objects\n",
                Declined::Alternates,
            ),
            (
                "info/grafts",
                "0000000000000000000000000000000000000000\n",
                Declined::Replaced,
            ),
            (
                "refs/replace/0000000000000000000000000000000000000000",
                "0000000000000000000000000000000000000000\n",
                Declined::Replaced,
            ),
        ];
        for (name, text, declined) in cases {
            let h = history(&format!("declined-{}", name.replace('/', "-")));
            h.repo.put(name, text);
            assert_eq!(
                h.repo.ask(Query::Log, None, None).map(|a| a.text),
                Err(declined),
                "{name}"
            );
        }

        let packed = history("declined-packed-replace");
        packed.repo.put(
            "packed-refs",
            &format!(
                "# pack-refs with: peeled\n{} refs/replace/{}\n",
                packed.first.to_hex(),
                packed.third.to_hex()
            ),
        );
        assert_eq!(
            packed.repo.ask(Query::Log, None, None).map(|a| a.text),
            Err(Declined::Replaced)
        );
    }

    /// A link is how a trusted directory reaches an untrusted one, and the trust map judges the
    /// link's own path, so a link anywhere a read goes is declined rather than followed.
    #[cfg(unix)]
    #[test]
    fn a_symbolic_link_where_a_read_goes_is_declined_rather_than_followed() {
        let h = history("linked-ref");
        std::os::unix::fs::symlink(
            h.repo.git.join("refs/heads/main"),
            h.repo.git.join("refs/heads/alias"),
        )
        .expect("link");
        assert_eq!(
            survey(&h.repo.git, Query::Log, later()),
            Err(Declined::Linked)
        );

        let top = history("linked-top");
        std::os::unix::fs::symlink(top.repo.git.join("HEAD"), top.repo.git.join("ORIG_HEAD"))
            .expect("link");
        assert_eq!(
            survey(&top.repo.git, Query::Log, later()),
            Err(Declined::Linked)
        );

        let whole = history("linked-whole");
        let moved = whole.repo.root.join("real-git");
        std::fs::rename(&whole.repo.git, &moved).expect("moved");
        std::os::unix::fs::symlink(&moved, &whole.repo.git).expect("link");
        assert_eq!(
            survey(&whole.repo.git, Query::Log, later()),
            Err(Declined::Linked)
        );
    }

    /// GIT-8. A directory under `.git` the survey checked, replaced with a link to a directory
    /// outside after the survey and before the read, is declined as a link and not read through:
    /// the stash reflog under `logs`, `info/exclude` under `info`, and the index. Rejects a read of
    /// the joined path by name, which follows the link and lists the stash message from outside.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_directory_under_git_swapped_for_a_link_after_the_survey_is_declined() {
        let outside = crate::testutil::scratch_dir(&format!(
            "bravebot-git-swap-outside-{}",
            std::process::id()
        ));
        std::fs::remove_dir_all(&outside).ok();
        std::fs::create_dir_all(outside.join("refs")).expect("outside");

        let h = history("swap-logs");
        stash(&h.repo, &[(h.first, "On main: inside")]);
        survey(&h.repo.git, Query::Stashes, later()).expect("surveyed");
        let first = h.first.to_hex().to_string();
        std::fs::write(
            outside.join("refs/stash"),
            format!(
                "{} {first} t <t@t> {T1} +0000\tSECRET outside\n",
                "0".repeat(40)
            ),
        )
        .expect("outside stash");
        std::fs::rename(h.repo.git.join("logs"), h.repo.root.join("logs.moved")).expect("moved");
        std::os::unix::fs::symlink(&outside, h.repo.git.join("logs")).expect("link");
        let answer = Repository::open(&h.repo.git)
            .and_then(|repo| repo.answer(&request(Query::Stashes, None, None), &|_| false));
        assert_eq!(answer.map(|a| a.text), Err(Declined::Linked));

        let h = history("swap-info");
        h.repo.put("info/exclude", "nothing\n");
        survey(&h.repo.git, Query::Status, later()).expect("surveyed");
        std::fs::write(outside.join("exclude"), "*\n").expect("outside exclude");
        std::fs::rename(h.repo.git.join("info"), h.repo.root.join("info.moved")).expect("moved");
        std::os::unix::fs::symlink(&outside, h.repo.git.join("info")).expect("link");
        let answer = Repository::open(&h.repo.git)
            .and_then(|repo| repo.answer(&request(Query::Status, None, None), &|_| false));
        assert_eq!(answer.map(|a| a.text), Err(Declined::Linked));

        let h = history("swap-index");
        survey(&h.repo.git, Query::Status, later()).expect("surveyed");
        std::fs::write(outside.join("index"), "DIRC outside").expect("outside index");
        std::os::unix::fs::symlink(outside.join("index"), h.repo.git.join("index")).expect("link");
        let answer = Repository::open(&h.repo.git)
            .and_then(|repo| repo.answer(&request(Query::Status, None, None), &|_| false));
        assert_eq!(answer.map(|a| a.text), Err(Declined::Linked));

        std::fs::remove_dir_all(&outside).ok();
    }

    /// GIT-8. A directory under `refs` the survey listed, replaced with a link to a directory
    /// outside before the read lists it, is declined as a link, and no tag from outside is
    /// listed. Rejects a walk that lists the joined path by name, which follows the link.
    #[cfg(unix)]
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_directory_under_refs_swapped_for_a_link_before_the_walk_lists_it_is_declined() {
        let h = history("swap-refs-walk");
        survey(&h.repo.git, Query::Tags, later()).expect("surveyed");
        let outside = h.repo.root.with_file_name("swap-refs-walk-outside");
        std::fs::remove_dir_all(&outside).ok();
        std::fs::create_dir_all(&outside).expect("outside");
        std::fs::write(
            outside.join("v9-outside"),
            format!("{}\n", h.first.to_hex()),
        )
        .expect("outside tag");
        std::fs::create_dir_all(h.repo.git.join("refs/tags")).expect("tags");
        let git = h.repo.git.clone();
        let target = outside.clone();
        let swapped = std::cell::Cell::new(false);
        let _held = crate::git::status::hold_listings(move |dir| {
            if dir == "refs/tags" && !swapped.replace(true) {
                std::fs::rename(git.join("refs/tags"), git.join("tags.moved")).expect("moved");
                std::os::unix::fs::symlink(&target, git.join("refs/tags")).expect("link");
            }
        });
        let answer = Repository::open(&h.repo.git)
            .and_then(|repo| repo.answer(&request(Query::Tags, None, None), &|_| false));
        std::fs::remove_dir_all(&outside).ok();
        assert_eq!(answer.map(|a| a.text), Err(Declined::Linked));
    }

    /// git reads these keys to decide what a repository means: another file's configuration, a
    /// working tree elsewhere, an object or ref format this reader does not decode. Answering
    /// past any of them answers a different question from the one git would.
    #[test]
    fn configuration_that_changes_what_a_read_means_is_declined() {
        let cases: [(&[u8], Declined); 11] = [
            (b"[include]\n\tpath = other\n", Declined::Include),
            (b"[Include]\n\tPath = other\n", Declined::Include),
            (
                b"[includeIf \"gitdir:~/work/\"]\n\tpath = other\n",
                Declined::Include,
            ),
            (b"[core]\n\tworktree = /elsewhere\n", Declined::Worktree),
            (b"[core] worktree = /elsewhere\n", Declined::Worktree),
            (b"[core]\n\trepositoryformatversion = 2\n", Declined::Format),
            (b"[extensions]\n\tobjectFormat = sha256\n", Declined::Format),
            (b"[extensions]\n\trefStorage = reftable\n", Declined::Format),
            (b"[extensions]\n\tsomethingNew = true\n", Declined::Format),
            (b"[core\n\tbare = false\n", Declined::Format),
            (b"[core]\n\tname = \"never closed\n", Declined::Format),
        ];
        for (config, declined) in cases {
            assert_eq!(
                check_config(config),
                Err(declined),
                "{}",
                String::from_utf8_lossy(config)
            );
        }
    }

    /// A configuration git reads without changing what history means is read, whatever its
    /// comments, quoting and line endings, and a continued line is read as the rest of its
    /// value rather than as the section it looks like: a parser that did either would decline
    /// most real repositories or find a key git never sees.
    #[test]
    fn configuration_git_reads_to_the_same_meaning_is_accepted() {
        let config = b"\xef\xbb\xbf# a comment\r\n\
            [core]\r\n\
            \trepositoryformatversion = 1\r\n\
            \tbare = false ; a trailing comment\r\n\
            \tfilemode\r\n\
            [remote \"or\\\"igin\"]\n\
            \turl = https://example.com/repo.git\n\
            \tfetch = +refs/heads/*:refs/remotes/origin/*\n\
            [alias]\n\
            \tlast = \"log -1 # not a comment\"\n\
            \tlong = one \\\n[include] path = continued\n\
            [core.ignored]\n\
            \tworktree = a subsection, not core\n\
            [extensions]\n\
            \tworktreeConfig = true\n\
            \tobjectFormat = sha1\n";
        assert_eq!(check_config(config), Ok(()));
    }

    /// A ref under `worktrees/` or `main-worktree/` is read from another worktree's directory,
    /// which [`survey`] never lists, so neither a name the planner wrote nor a symbolic ref
    /// the repository holds may reach one.
    #[test]
    fn a_ref_in_another_worktrees_directory_is_never_read() {
        let h = history("worktree-ref");
        h.repo.point("worktrees/other/HEAD", h.first);

        assert_eq!(
            h.repo
                .ask(Query::Log, Some("worktrees/other/HEAD"), None)
                .map(|a| a.text),
            Err(Declined::AnotherWorktree("worktrees/other/HEAD".to_owned()))
        );
        assert_eq!(
            Declined::AnotherWorktree("worktrees/other/HEAD".to_owned()).instead(),
            Some("Use run to read it with git instead.")
        );

        assert_eq!(
            h.repo
                .ask(Query::Log, Some("main-worktree/HEAD"), None)
                .map(|a| a.text),
            Err(Declined::AnotherWorktree("main-worktree/HEAD".to_owned()))
        );

        h.repo.put("HEAD", "ref: worktrees/other/HEAD\n");
        assert_eq!(
            h.repo.ask(Query::Log, None, None).map(|a| a.text),
            Err(Declined::Unreadable)
        );
    }

    /// A revision form read_git does not implement would otherwise be read as a form it does:
    /// `A...B` as the range from `A.` to `.B`, `HEAD^@` as `HEAD^`. Refusing it by name tells
    /// the planner to ask git instead.
    #[test]
    fn revision_syntax_read_git_does_not_implement_is_refused_by_name() {
        for revision in [
            "main....topic",
            "a...b..c",
            "@{-1}",
            "main@{upstream}",
            "HEAD^{/fix}",
            "HEAD^@",
            "HEAD^!",
            "HEAD^-",
            ":README",
            ":/fix",
            "--all",
            "-n",
            "a b c",
            "a..b:README",
            "a b:README",
            "a..b c",
        ] {
            assert!(
                matches!(spec(revision), Err(Declined::Unsupported(ref text, _)) if text == revision),
                "{revision} was read as {:?}",
                spec(revision)
            );
        }
    }

    /// An end left off a range is HEAD, as git reads it, and two words are the two sides of a
    /// diff.
    #[test]
    fn ranges_and_pairs_are_read_as_git_reads_them() {
        assert_eq!(spec("a..b"), Ok(Spec::Range("a", "b")));
        assert_eq!(spec("..b"), Ok(Spec::Range("HEAD", "b")));
        assert_eq!(spec("a.."), Ok(Spec::Range("a", "HEAD")));
        assert_eq!(spec("  a   b "), Ok(Spec::Pair("a", "b")));
        assert_eq!(spec("a...b"), Ok(Spec::Symmetric("a", "b")));
        assert_eq!(spec("...b"), Ok(Spec::Symmetric("HEAD", "b")));
        assert_eq!(spec("a..."), Ok(Spec::Symmetric("a", "HEAD")));
        assert_eq!(
            spec("HEAD~2:src/lib.rs"),
            Ok(Spec::One("HEAD~2:src/lib.rs"))
        );
        assert_eq!(spec(" "), Err(Declined::Unknown(" ".to_owned())));
    }

    /// What follows the colon is a file's name, and a name may hold what would be revision syntax
    /// anywhere else: a space, two or three dots, `@{`.
    #[test]
    fn a_path_after_a_revision_is_read_as_a_name_whatever_it_holds() {
        let repo = Repo::new("path-names");
        let blob = repo.blob("named\n");
        let docs = repo.tree(&[("100644", "a b.md", blob)]);
        let commit = repo.commit(
            repo.tree(&[
                ("40000", "docs", docs),
                ("100644", "notes...md", blob),
                ("100644", "x@{y}", blob),
            ]),
            &[],
            T1,
            "names",
        );
        repo.point("refs/heads/main", commit);
        for text in ["HEAD:docs/a b.md", "HEAD:notes...md", "HEAD:x@{y}"] {
            assert_eq!(spec(text), Ok(Spec::One(text)), "{text}");
            assert_eq!(path_in(text), text.strip_prefix("HEAD:"), "{text}");
            assert_eq!(repo.text(Query::Show, text), "named\n", "{text}");
        }
    }

    /// The trust map is keyed by paths as written, so a path that names the same file another
    /// way, through `..`, `.` or a doubled slash, would be checked under a key it does not
    /// read.
    #[test]
    fn a_path_not_plainly_inside_the_repository_is_refused() {
        for (path, cleaned) in [
            ("src", "src"),
            ("src/", "src"),
            (".", ""),
            ("", ""),
            ("a/b.rs", "a/b.rs"),
        ] {
            assert_eq!(clean(path), Ok(cleaned.to_owned()), "{path}");
        }
        for path in [
            "../x",
            "src/../../x",
            "./src",
            "/etc/passwd",
            "src//lib.rs",
            "/",
            "src/./a",
            "a\0b",
        ] {
            assert_eq!(
                clean(path),
                Err(Declined::PathInvalid(path.to_owned())),
                "{path}"
            );
        }
    }

    fn branchy(name: &str) -> (History, ObjectId, ObjectId, ObjectId) {
        let h = history(name);
        let side_readme = h.repo.blob("hello\nside\n");
        let side = h.repo.commit(
            h.repo
                .tree(&[("100644", "README", side_readme), ("40000", "src", h.src)]),
            &[h.second],
            T1 + DAY + 3600,
            "side",
        );
        let merged = h.repo.blob("hello\nworld\nside\n");
        let merge = h.repo.commit(
            h.repo
                .tree(&[("100644", "README", merged), ("40000", "src", h.src)]),
            &[h.third, side],
            T1 + 3 * DAY,
            "merge",
        );
        let tag = h.repo.object(
            Kind::Tag,
            format!(
                "object {}\ntype commit\ntag v1\ntagger T A Gger <tagger@example.com> {} +0000\n\n\
                 release one\n",
                h.third.to_hex(),
                T1 + 2 * DAY
            )
            .as_bytes(),
        );
        h.repo.point("refs/heads/main", merge);
        h.repo.point("refs/tags/v1", tag);
        (h, side, merge, tag)
    }

    fn resolved(repository: &Repository, text: &str) -> Result<ObjectId, Declined> {
        repository
            .resolve(text, Instant::now() + Duration::from_secs(60), &|_| false)
            .map(|r| r.id)
    }

    /// A planner writes revisions the way git's documentation does, so each form read_git
    /// accepts has to land on the commit git would pick: a wrong parent here is a wrong answer
    /// shown as a right one.
    #[test]
    fn revisions_resolve_through_names_ancestry_and_peels_as_git_does() {
        let (h, side, merge, tag) = branchy("revisions");
        let repository = h.repo.opened().expect("opened");
        let full = h.third.to_hex().to_string();
        for (text, want) in [
            ("HEAD", merge),
            ("@", merge),
            ("main", merge),
            ("heads/main", merge),
            ("refs/heads/main", merge),
            ("HEAD^0", merge),
            ("HEAD~1", h.third),
            ("HEAD^", h.third),
            ("HEAD^1", h.third),
            ("HEAD^2", side),
            ("HEAD^^", h.second),
            ("HEAD~3", h.first),
            ("HEAD^2~1", h.second),
            ("v1", tag),
            ("tags/v1", tag),
            ("v1^{}", h.third),
            ("v1^{commit}", h.third),
            ("v1~1", h.second),
            (&full[..7], h.third),
            (&full, h.third),
        ] {
            assert_eq!(resolved(&repository, text), Ok(want), "{text}");
        }
        assert_eq!(
            resolved(&repository, &full.to_ascii_uppercase()),
            Ok(h.third),
            "a full id in capitals"
        );
        assert_eq!(
            resolved(&repository, &full[..7].to_ascii_uppercase()),
            Ok(h.third),
            "a prefix in capitals"
        );
        for missing in ["HEAD~9", "HEAD^3", "nosuch", "v2"] {
            assert_eq!(
                resolved(&repository, missing),
                Err(Declined::Unknown(missing.to_owned()))
            );
        }
        assert_eq!(
            resolved(&repository, "HEAD^{blob}"),
            Err(Declined::Kind {
                revision: "HEAD^{blob}".to_owned(),
                wanted: "blob"
            })
        );
        assert!(matches!(
            resolved(&repository, "HEAD^{object}"),
            Err(Declined::Unsupported(..))
        ));
    }

    /// One commit per line, newest first, carries what a planner picks a commit by, in the
    /// shape `git log --format='%h %ad %an %s' --date=short --abbrev=10` prints. Across a merge,
    /// newest first interleaves the two lines of history by date rather than walking one of them
    /// to its end.
    #[test]
    fn log_lists_commits_newest_first_one_line_each() {
        let (h, side, merge, _) = branchy("log");
        assert_eq!(
            h.repo.ask(Query::Log, None, None).expect("answered").text,
            format!(
                "{} 2023-11-17 A U Thor merge\n{} 2023-11-16 A U Thor third\n{} 2023-11-15 A U \
                 Thor side\n{} 2023-11-15 A U Thor second\n{} 2023-11-14 A U Thor first\n",
                short(merge, 10),
                short(h.third, 10),
                short(side, 10),
                short(h.second, 10),
                short(h.first, 10)
            )
        );
    }

    /// `A..B` is what B has that A lacks, which is how a planner asks what a branch adds: a
    /// range that listed A's history too would answer that it adds everything.
    #[test]
    fn a_range_leaves_out_what_its_start_already_reaches() {
        let (h, side, merge, _) = branchy("range");
        let listed = |revision: &str| -> Vec<String> {
            h.repo
                .text(Query::Log, revision)
                .lines()
                .map(|line| line[..10].to_owned())
                .collect()
        };
        assert_eq!(
            listed(&format!("{}..HEAD", h.first.to_hex())),
            [merge, h.third, side, h.second].map(|id| short(id, 10))
        );
        assert_eq!(
            listed("main~1..main"),
            [merge, side].map(|id| short(id, 10))
        );
        assert_eq!(
            h.repo.text(Query::Log, "HEAD..HEAD~1"),
            "(no commits match)\n"
        );
    }

    /// A commit's time is whatever its author's clock said, so a parent can be dated after its
    /// child. The start of a range still hides it, whether that is known when the walk first meets
    /// it or only once the walk reaches it again through the start.
    #[test]
    fn a_range_leaves_out_its_start_whatever_the_commit_times() {
        let repo = Repo::new("range-times");
        let tree = repo.tree(&[("100644", "README", repo.blob("hello\n"))]);
        let root = repo.commit(tree, &[], T1, "root");
        let late = repo.commit(tree, &[root], T1 + 3 * DAY, "late");
        let early = repo.commit(tree, &[late], T1 + DAY / 2, "early");
        let start = repo.commit(tree, &[late], T1 + DAY, "start");
        let behind = repo.commit(tree, &[early], T1 + DAY, "behind");
        let end = repo.commit(tree, &[late], T1 + 2 * DAY, "end");
        repo.point("refs/heads/main", end);
        for from in [start, behind] {
            let range = format!("{}..{}", from.to_hex(), end.to_hex());
            let listed: Vec<String> = repo
                .text(Query::Log, &range)
                .lines()
                .map(|line| line[..10].to_owned())
                .collect();
            assert_eq!(listed, [short(end, 10)], "{range}");
        }
    }

    /// `main...topic` is what the branch changed since it left main, which is how a planner asks
    /// for a branch's own changes: `main..topic` compares the two tips, so it also shows main's
    /// later work undone.
    #[test]
    fn a_symmetric_range_measures_from_the_merge_base() {
        let h = history("symmetric");
        let topic_file = h.repo.blob("topic\n");
        let topic = h.repo.commit(
            h.repo.tree(&[
                ("100644", "README", h.readme),
                ("100644", "topic.txt", topic_file),
                ("40000", "src", h.src),
            ]),
            &[h.second],
            T1 + DAY + 3600,
            "topic",
        );
        h.repo.point("refs/heads/topic", topic);
        let diff = h.repo.text(Query::Diff, "main...topic");
        assert!(diff.contains("topic.txt"), "{diff}");
        assert!(
            !diff.contains("README"),
            "main's own change was shown: {diff}"
        );
        let tips = h.repo.text(Query::Diff, "main..topic");
        assert!(tips.contains("README"), "{tips}");
        let listed: Vec<String> = h
            .repo
            .text(Query::Log, "main...topic")
            .lines()
            .map(|line| line[..10].to_owned())
            .collect();
        assert_eq!(listed, [h.third, topic].map(|id| short(id, 10)));
        assert_eq!(
            h.repo.text(Query::Diff, "main...main"),
            "(no differences)\n"
        );
        assert_eq!(
            h.repo.text(Query::Log, "main...main"),
            "(no commits match)\n"
        );
    }

    /// Two merge bases leave `git diff A...B` measuring from the first, the more recent one, and
    /// `git log A...B` hiding both.
    #[test]
    fn a_symmetric_range_over_a_criss_cross_history_is_read_as_git_reads_it() {
        let repo = Repo::new("criss-cross");
        let file = |text: &str| repo.blob(text);
        let (x, y, z, w) = (file("x\n"), file("y\n"), file("z\n"), file("w\n"));
        let root = repo.commit(repo.tree(&[("100644", "r", x)]), &[], T1, "root");
        let one = repo.commit(
            repo.tree(&[("100644", "r", x), ("100644", "a", y)]),
            &[root],
            T1 + 2 * DAY,
            "one",
        );
        let two = repo.commit(
            repo.tree(&[("100644", "r", x), ("100644", "b", z)]),
            &[root],
            T1 + DAY,
            "two",
        );
        let both = |extra: &str, id| {
            repo.tree(&[
                ("100644", "r", x),
                ("100644", "a", y),
                ("100644", "b", z),
                ("100644", extra, id),
            ])
        };
        let left = repo.commit(both("left", w), &[one, two], T1 + 3 * DAY, "left");
        let right = repo.commit(both("right", w), &[two, one], T1 + 4 * DAY, "right");
        repo.point("refs/heads/main", right);
        repo.point("refs/heads/left", left);
        let listed: Vec<String> = repo
            .text(Query::Log, "left...main")
            .lines()
            .map(|line| line[..10].to_owned())
            .collect();
        assert_eq!(listed, [right, left].map(|id| short(id, 10)));
        let diff = repo.text(Query::Diff, "left...main");
        assert!(diff.contains("diff --git a/b b/b"), "{diff}");
        assert!(diff.contains("diff --git a/right b/right"), "{diff}");
        assert!(!diff.contains("a/a b/a"), "{diff}");
    }

    /// With no commit in common there is nothing to measure from, and falling back to either tip
    /// would answer a different question.
    #[test]
    fn a_symmetric_range_with_no_common_ancestor_is_refused_by_name() {
        let repo = Repo::new("unrelated");
        let tree = repo.tree(&[("100644", "README", repo.blob("hello\n"))]);
        let main = repo.commit(tree, &[], T1, "main");
        let other = repo.commit(tree, &[], T1 + DAY, "other");
        repo.point("refs/heads/main", main);
        repo.point("refs/heads/other", other);
        for query in [Query::Log, Query::Diff] {
            assert_eq!(
                repo.ask(query, Some("main...other"), None).map(|a| a.text),
                Err(Declined::NoMergeBase("main...other".to_owned())),
                "{query:?}"
            );
        }
        assert_eq!(
            repo.ask(Query::Show, Some("main...other"), None)
                .map(|a| a.text),
            Err(Declined::TakesOne(Query::Show, "main...other".to_owned()))
        );
    }

    /// The bounds are whole days in UTC, both ends included, which is what a planner asking for
    /// "since the 15th" means.
    #[test]
    fn since_and_until_bound_the_log_by_whole_days() {
        let h = history("dates");
        let day = |text| parse_day(text).expect("a day");
        let listed = |since: Option<i64>, until: Option<i64>| -> Vec<String> {
            let repository = h.repo.opened().expect("opened");
            let mut asked = request(Query::Log, None, None);
            asked.since = since;
            asked.until = until;
            repository
                .answer(&asked, &|_| false)
                .expect("answered")
                .text
                .lines()
                .map(|line| line[..10].to_owned())
                .collect()
        };
        assert_eq!(
            listed(Some(day("2023-11-15")), None),
            [h.third, h.second].map(|id| short(id, 10))
        );
        assert_eq!(
            listed(None, Some(day("2023-11-15") + DAY - 1)),
            [h.second, h.first].map(|id| short(id, 10))
        );
        assert_eq!(
            listed(Some(day("2023-11-15")), Some(day("2023-11-15") + DAY - 1)),
            [h.second].map(|id| short(id, 10))
        );
    }

    /// A path narrows the log to the commits that changed something at or under it, as
    /// `git log -- <path>` does; listing every commit would bury the ones asked about.
    #[test]
    fn a_path_keeps_only_the_commits_that_changed_it() {
        let h = history("log-path");
        let listed = |path| -> Vec<String> {
            h.repo
                .ask(Query::Log, None, Some(path))
                .expect("answered")
                .text
                .lines()
                .map(|line| line[..10].to_owned())
                .collect()
        };
        assert_eq!(listed("src"), [short(h.second, 10)]);
        assert_eq!(listed("src/lib.rs"), [short(h.second, 10)]);
        assert_eq!(listed("README"), [h.third, h.first].map(|id| short(id, 10)));
        assert_eq!(
            h.repo
                .ask(Query::Log, None, Some("nowhere"))
                .expect("answered")
                .text,
            "(no commits match)\n"
        );
    }

    /// Narrowed to a path, a merge that kept one side's version of it is followed down that side
    /// alone, as git's default simplification does: the other side's commits changed a version
    /// the merge threw away. A merge that kept neither is listed, and both sides with it.
    #[test]
    fn a_log_narrowed_to_a_path_follows_the_side_a_merge_kept_it_from() {
        let repo = Repo::new("log-merge-path");
        let base = ("100644", "base", repo.blob("base\n"));
        let with = |text: &str| repo.tree(&[base, ("100644", "README", repo.blob(text))]);
        let root = repo.commit(repo.tree(&[base]), &[], T1, "root");
        let x = repo.commit(with("x\n"), &[root], T1 + DAY, "x");
        let y = repo.commit(with("y\n"), &[x], T1 + 2 * DAY, "y");
        let z = repo.commit(with("z\n"), &[root], T1 + 3 * DAY, "z");
        let log = |parents: &[ObjectId], text: &str| {
            let merge = repo.commit(with(text), parents, T1 + 4 * DAY, "merge");
            repo.point("refs/heads/main", merge);
            let listed: Vec<String> = repo
                .ask(Query::Log, None, Some("README"))
                .expect("answered")
                .text
                .lines()
                .map(|line| line[..10].to_owned())
                .collect();
            (merge, listed)
        };
        assert_eq!(log(&[z, y], "z\n").1, [short(z, 10)]);
        assert_eq!(log(&[y, z], "z\n").1, [short(z, 10)]);
        let (merge, listed) = log(&[z, y], "w\n");
        assert_eq!(listed, [merge, z, y, x].map(|id| short(id, 10)));
    }

    /// A log stops at its count, and says it stopped, so the planner can tell "these are all
    /// the commits" from "these are the first of them".
    #[test]
    fn a_log_that_reaches_its_count_stops_and_says_it_was_cut() {
        let h = history("count");
        let repository = h.repo.opened().expect("opened");
        let mut asked = request(Query::Log, None, None);
        asked.count = 2;
        let answer = repository.answer(&asked, &|_| false).expect("answered");
        assert_eq!(answer.text.lines().count(), 2);
        assert!(answer.cut);

        asked.count = 3;
        let answer = repository.answer(&asked, &|_| false).expect("answered");
        assert_eq!(answer.text.lines().count(), 3);
        assert!(!answer.cut, "every commit was shown");
    }

    /// A commit says why it was made and what it closes in the body a log's one line leaves out.
    /// Asked for, the body follows its commit's line indented as `git show` indents it, so a line
    /// that is not indented always starts a commit, and a commit with no body is its line alone.
    #[test]
    fn a_log_with_messages_prints_each_commit_whole_beneath_its_line() {
        let repo = Repo::new("log-messages");
        let tree = repo.tree(&[("100644", "README", repo.blob("hello\n"))]);
        let first = repo.commit(tree, &[], T1, "first");
        let second = repo.commit(
            tree,
            &[first],
            T1 + DAY,
            "second\nwrapped\n\nWhy it was made.\n\nCloses #84\n\n",
        );
        repo.point("refs/heads/main", second);
        let repository = repo.opened().expect("opened");
        let mut asked = request(Query::Log, None, None);
        let lines = format!(
            "{} 2023-11-15 A U Thor second wrapped\n{} 2023-11-14 A U Thor first\n",
            short(second, 10),
            short(first, 10)
        );
        assert_eq!(
            repository
                .answer(&asked, &|_| false)
                .expect("answered")
                .text,
            lines,
            "a log not asked for messages printed more than a line per commit"
        );

        asked.messages = true;
        assert_eq!(
            repository
                .answer(&asked, &|_| false)
                .expect("answered")
                .text,
            format!(
                "{} 2023-11-15 A U Thor second wrapped\n    Why it was made.\n    \n    Closes \
                 #84\n{} 2023-11-14 A U Thor first\n",
                short(second, 10),
                short(first, 10)
            )
        );
    }

    /// `skip` passes over the commits a log matched, as `git log --skip` does, so it counts only
    /// those the log would list: a path's log passes over the commits that changed the path, not
    /// every commit walked on the way. A log that stopped with commits left says which skip lists
    /// the next of them, and one that reached the end says nothing of the kind.
    #[test]
    fn skip_passes_over_the_commits_a_log_already_listed() {
        let (h, side, merge, _) = branchy("skip");
        let repository = h.repo.opened().expect("opened");
        let page = |revision: Option<&str>, path: Option<&str>, skip: usize, count: usize| {
            let mut asked = request(Query::Log, revision, path);
            asked.skip = skip;
            asked.count = count;
            let answer = repository.answer(&asked, &|_| false).expect("answered");
            let listed: Vec<String> = answer
                .text
                .lines()
                .filter(|line| !line.starts_with('('))
                .map(|line| line[..10].to_owned())
                .collect();
            (listed, answer.next, answer.cut)
        };
        let ids = |ids: &[ObjectId]| ids.iter().map(|&id| short(id, 10)).collect::<Vec<_>>();

        assert_eq!(
            page(None, None, 0, 2),
            (ids(&[merge, h.third]), Some(2), true)
        );
        assert_eq!(
            page(None, None, 2, 2),
            (ids(&[side, h.second]), Some(4), true)
        );
        assert_eq!(page(None, None, 4, 2), (ids(&[h.first]), None, false));
        assert_eq!(page(None, None, 5, 2), (ids(&[]), None, false));

        let range = format!("{}..HEAD", h.first.to_hex());
        assert_eq!(
            page(Some(&range), None, 1, 2),
            (ids(&[h.third, side]), Some(3), true)
        );
        assert_eq!(
            page(Some(&range), None, 3, 2),
            (ids(&[h.second]), None, false)
        );

        // README changed in first, third, side and merge; second only added src.
        assert_eq!(
            page(None, Some("README"), 2, 1),
            (ids(&[side]), Some(3), true)
        );
        assert_eq!(
            page(None, Some("README"), 3, 2),
            (ids(&[h.first]), None, false)
        );
        assert_eq!(
            page(None, Some("README"), 4, 1),
            (ids(&[]), None, false),
            "the commit that left README alone was counted toward the skip"
        );

        let mut asked = request(Query::Log, None, None);
        asked.skip = 5;
        assert_eq!(
            repository
                .answer(&asked, &|_| false)
                .expect("answered")
                .text,
            "(no commits match past the first 5)\n"
        );
    }

    /// A page of messages holds whole commits: one that would not fit waits for the next page,
    /// which the skip names, rather than being cut short where the planner would take its message
    /// for the whole of it. A single message longer than a page is the exception, shown as far as
    /// it fits so that the next skip moves past it. The lines are short, so a page reaches its
    /// lines before its bytes.
    #[test]
    fn a_page_of_messages_ends_at_a_whole_commit() {
        let repo = Repo::new("log-message-pages");
        let tree = repo.tree(&[("100644", "README", repo.blob("hello\n"))]);
        let body = |lines: usize| {
            (0..lines)
                .map(|i| format!("{i:x}"))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let mut parent = Vec::new();
        let mut made = Vec::new();
        for (day, lines) in [(0, 300), (1, 900), (2, 900), (3, 2500)] {
            let id = repo.commit(
                tree,
                &parent,
                T1 + day * DAY,
                &format!("subject {day}\n\n{}", body(lines)),
            );
            parent = vec![id];
            made.push(id);
        }
        repo.point("refs/heads/main", made[3]);
        let repository = repo.opened().expect("opened");
        let page = |skip: usize| {
            let mut asked = request(Query::Log, None, None);
            asked.messages = true;
            asked.skip = skip;
            repository.answer(&asked, &|_| false).expect("answered")
        };

        let first = page(0);
        assert!(first.text.starts_with(&short(made[3], 10)));
        assert_eq!(first.text.lines().count(), MAX_LINES);
        assert!(first.text.len() < MAX_LOG_PAGE_BYTES);
        assert!(!first.text.contains(&short(made[2], 10)));
        assert_eq!(
            (first.next, first.cut),
            (Some(1), true),
            "a message longer than a page was not moved past"
        );

        let second = page(1);
        assert_eq!(second.text.lines().count(), 2 * 901);
        assert!(second.text.ends_with("    383\n"));
        assert!(
            !second.text.contains(&short(made[0], 10)),
            "a commit that did not fit was started on the page anyway"
        );
        assert_eq!((second.next, second.cut), (Some(3), true));

        let third = page(3);
        assert_eq!(third.text.lines().count(), 301);
        assert_eq!((third.next, third.cut), (None, false));
    }

    /// 40 commits whose subjects are 600 characters and whose bodies are 40 lines of 70, so a page
    /// of their messages is about 145,000 bytes and fits under [`MAX_LINES`]. `made` is oldest
    /// first; a log lists it newest first.
    fn long_messages(repo: &Repo) -> Vec<ObjectId> {
        let tree = repo.tree(&[("100644", "README", repo.blob("hello\n"))]);
        let mut parent = Vec::new();
        let mut made = Vec::new();
        for i in 0..40_u32 {
            let subject = format!("{:y<600}", format!("subject {i} "));
            let body = (0..40)
                .map(|j| body_line(i, j))
                .collect::<Vec<_>>()
                .join("\n");
            let id = repo.commit(
                tree,
                &parent,
                T1 + i64::from(i) * DAY,
                &format!("{subject}\n\n{body}"),
            );
            parent = vec![id];
            made.push(id);
        }
        repo.point("refs/heads/main", made[39]);
        made
    }

    /// Line `j` of the body of commit `i` in [`long_messages`], 70 characters.
    fn body_line(i: impl std::fmt::Display, j: u32) -> String {
        format!("{:x<70}", format!("line {j} of commit {i} "))
    }

    /// A page of messages is bounded by its bytes as well as its lines, because every later
    /// request in the turn sends the answer again: 40 commits of long messages fit under 2,000
    /// lines and are over 100,000 bytes. The page still holds whole commits, as full as the bound
    /// lets it be, and names the skip that lists the next one, so paging through it lists every
    /// commit once. A log without messages is one line a commit and is not held to the bound.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_page_of_messages_stops_at_its_bytes_on_a_whole_commit() {
        let repo = Repo::new("log-message-bytes");
        let made = long_messages(&repo);
        let repository = repo.opened().expect("opened");
        let page = |skip: usize, messages: bool| {
            let mut asked = request(Query::Log, None, None);
            asked.count = 40;
            asked.messages = messages;
            asked.skip = skip;
            repository.answer(&asked, &|_| false).expect("answered")
        };
        // The commit a log lists at `at`, counting from the newest.
        let listed = |at: usize| made[39 - at];

        let first = page(0, true);
        assert!(
            first.next.is_some(),
            "a page of {} bytes of messages named no skip",
            first.text.len()
        );
        let k = first.next.unwrap_or_default();
        assert!(
            first.cut,
            "a page that stopped with commits left was not cut"
        );
        assert!(
            first.text.len() <= MAX_LOG_PAGE_BYTES,
            "a page of messages held {} bytes",
            first.text.len()
        );
        assert!((1..40).contains(&k), "the skip named was {k}");
        assert!(first.text.starts_with(&short(listed(0), 10)));
        assert!(
            first
                .text
                .ends_with(&format!("    {}\n", body_line(40 - k, 39))),
            "the page did not end with the last line of a whole commit"
        );
        assert!(
            !first.text.contains(&short(listed(k), 10)),
            "a commit that did not fit was started on the page anyway"
        );

        let rest = page(k, true);
        assert!(
            rest.text.starts_with(&short(listed(k), 10)),
            "the skip named did not list the next commit first"
        );
        let entry = rest
            .text
            .find(&short(listed(k + 1), 10))
            .expect("the next page holds more than one commit");
        assert!(
            first.text.len() + entry > MAX_LOG_PAGE_BYTES,
            "the page stopped with room for the next commit: {} bytes and one of {entry}",
            first.text.len()
        );

        let mut seen = Vec::new();
        let mut skip = 0;
        loop {
            let answer = page(skip, true);
            assert!(answer.text.len() <= MAX_LOG_PAGE_BYTES);
            assert!(answer.text.starts_with(&short(listed(skip), 10)));
            let commits = answer
                .text
                .lines()
                .filter(|line| !line.starts_with("    "))
                .count();
            seen.extend((skip..skip + commits).map(listed));
            match answer.next {
                Some(next) => {
                    assert_eq!(next, skip + commits);
                    assert!(answer.cut);
                    skip = next;
                }
                None => {
                    assert!(!answer.cut, "the last page said it was cut");
                    break;
                }
            }
        }
        assert_eq!(
            seen.iter().rev().copied().collect::<Vec<_>>(),
            made,
            "paging by the skips named did not list every commit once"
        );

        let lines = page(0, false);
        assert!(lines.text.len() > MAX_LOG_PAGE_BYTES);
        assert_eq!(
            (lines.text.lines().count(), lines.next, lines.cut),
            (40, None, false),
            "a log without messages was held to the bound on a page of messages"
        );
    }

    /// A commit whose message alone is over a page's bytes cannot wait for a page it fits on, so
    /// it is shown as far as it fits, cut at a whole line, and the next skip moves past it. A page
    /// that holds exactly its bytes is not cut.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_message_over_a_page_of_bytes_is_shown_as_far_as_it_fits() {
        let repo = Repo::new("log-message-over-bytes");
        let tree = repo.tree(&[("100644", "README", repo.blob("hello\n"))]);
        // Its line is the id, the day, the author and "exact": 37 bytes with the newline, and
        // each line of its body is 75 bytes as shown.
        let header = format!("{} 2023-11-14 A U Thor exact\n", "0".repeat(10)).len();
        let body_bytes = MAX_LOG_PAGE_BYTES - header;
        let mut body: Vec<String> = (0..body_bytes / 75 - 1)
            .map(|j| format!("{j:x<70}"))
            .collect();
        let used = body.len() * 75;
        body.push("z".repeat(body_bytes - used - 5));
        let exact = repo.commit(tree, &[], T1, &format!("exact\n\n{}", body.join("\n")));
        let over_lines = (0..400).map(|j| format!("{j:w<70}")).collect::<Vec<_>>();
        let over = repo.commit(
            tree,
            &[exact],
            T1 + DAY,
            &format!("over\n\n{}", over_lines.join("\n")),
        );
        repo.point("refs/heads/main", over);
        let repository = repo.opened().expect("opened");
        let page = |skip: usize| {
            let mut asked = request(Query::Log, None, None);
            asked.messages = true;
            asked.skip = skip;
            repository.answer(&asked, &|_| false).expect("answered")
        };

        let first = page(0);
        assert!(first.text.starts_with(&short(over, 10)));
        assert!(
            first.text.len() <= MAX_LOG_PAGE_BYTES,
            "a message over a page of bytes was shown whole: {} bytes",
            first.text.len()
        );
        assert!(!first.text.contains(&short(exact, 10)));
        assert_eq!(
            (first.next, first.cut),
            (Some(1), true),
            "a message over a page of bytes was not moved past"
        );
        let shown = first.text.lines().count() - 1;
        assert!(
            shown < over_lines.len(),
            "every line of the message was shown"
        );
        assert!(
            first
                .text
                .ends_with(&format!("    {}\n", over_lines[shown - 1])),
            "the message was not cut at a whole line"
        );
        assert!(
            first.text.len() + 75 > MAX_LOG_PAGE_BYTES,
            "the message stopped with room for another line"
        );

        let second = page(1);
        assert_eq!(second.text.len(), MAX_LOG_PAGE_BYTES);
        assert!(second.text.starts_with(&short(exact, 10)));
        assert_eq!(
            (second.next, second.cut),
            (None, false),
            "a page that held exactly its bytes said it was cut"
        );
    }

    /// `show` is how a planner reads what one commit did, so it prints the commit and its
    /// change in the shape `git show` does, a root commit as files added.
    #[test]
    fn show_prints_a_commit_its_message_and_its_diff_as_git_does() {
        let h = history("show");
        assert_eq!(
            h.repo.text(Query::Show, "HEAD"),
            format!(
                "commit {}\nAuthor: A U Thor <author@example.com>\nDate:   2023-11-16 22:13:20 \
                 +0000\n\n    third\n\ndiff --git a/README b/README\nindex {}..{} 100644\n--- \
                 a/README\n+++ b/README\n@@ -1 +1,2 @@\n hello\n+world\n",
                h.third.to_hex(),
                short(h.readme, 7),
                short(h.changed, 7)
            )
        );
        assert_eq!(
            h.repo.text(Query::Show, "HEAD~2"),
            format!(
                "commit {}\nAuthor: A U Thor <author@example.com>\nDate:   2023-11-14 22:13:20 \
                 +0000\n\n    first\n\ndiff --git a/README b/README\nnew file mode 100644\nindex \
                 0000000..{}\n--- /dev/null\n+++ b/README\n@@ -0,0 +1 @@\n+hello\n",
                h.first.to_hex(),
                short(h.readme, 7)
            )
        );
    }

    /// `<revision>:<path>` reads a directory or a file as it stood then, and the answer names
    /// every path it showed so the workspace can label it by them.
    #[test]
    fn show_lists_a_directory_and_prints_a_file_at_a_revision() {
        let h = history("show-path");
        let root = h
            .repo
            .ask(Query::Show, Some("HEAD:"), None)
            .expect("answered");
        assert_eq!(
            root.text,
            format!(
                "100644 blob {}\tREADME\n040000 tree {}\tsrc/\n",
                short(h.changed, 10),
                short(h.src, 10)
            )
        );
        assert_eq!(root.shown, ["", "README", "src"]);
        assert_eq!(
            h.repo.text(Query::Show, "HEAD:src"),
            format!("100644 blob {}\tlib.rs\n", short(h.lib, 10))
        );
        assert_eq!(h.repo.text(Query::Show, "HEAD^{tree}"), root.text);
        assert_eq!(h.repo.text(Query::Show, "HEAD:README"), "hello\nworld\n");
        let old = h
            .repo
            .ask(Query::Show, Some("HEAD~2:README"), None)
            .expect("answered");
        assert_eq!(
            (old.text.as_str(), old.shown.as_slice()),
            ("hello\n", ["README".to_owned()].as_slice())
        );
        assert_eq!(
            h.repo
                .ask(Query::Show, Some("HEAD~2:src"), None)
                .map(|a| a.text),
            Err(Declined::NoSuchPath("src".to_owned()))
        );
    }

    /// An object named by its id alone has no path, and a path is what the trust map and the
    /// deny rules are held against: showing it would show a file no rule was asked about.
    #[test]
    fn a_tree_or_file_named_by_its_id_alone_is_refused() {
        let h = history("show-by-id");
        for id in [h.lib, h.src] {
            let text = id.to_hex().to_string();
            assert_eq!(
                h.repo.ask(Query::Show, Some(&text), None).map(|a| a.text),
                Err(Declined::ShowNeedsPath(text.clone()))
            );
        }
    }

    /// A path the trust map withholds is left out of whatever would show it, a diff, a listing
    /// or a log narrowed to it, and the answer says something was left out: a read of history
    /// must not be a way round a deny rule on the file it is history of.
    #[test]
    fn a_withheld_path_is_left_out_of_every_answer_and_the_answer_says_so() {
        let h = history("withheld");
        let repository = h.repo.opened().expect("opened");
        let withheld = |path: &str| path == "src" || path.starts_with("src/");
        let ask =
            |query, revision, path| repository.answer(&request(query, revision, path), &withheld);

        for (query, revision) in [
            (Query::Show, "HEAD~1"),
            (Query::Show, "HEAD:"),
            (Query::Diff, "HEAD~2 HEAD"),
        ] {
            let answer = ask(query, Some(revision), None).expect("answered");
            assert!(
                !answer.text.contains("lib.rs"),
                "{revision}: {}",
                answer.text
            );
            assert!(!answer.text.contains("src"), "{revision}: {}", answer.text);
            assert!(
                answer.withheld,
                "{revision} does not say a path was left out"
            );
            assert!(
                answer.shown.iter().all(|path| !withheld(path)),
                "{revision} reports showing {:?}",
                answer.shown
            );
        }
        for revision in ["HEAD:src/lib.rs", "HEAD:src"] {
            let path = path_in(revision).expect("a path");
            assert_eq!(
                ask(Query::Show, Some(revision), None).map(|a| a.text),
                Err(Declined::Withheld(path.to_owned()))
            );
        }
        assert_eq!(
            ask(Query::Log, None, Some("src/")).map(|a| a.text),
            Err(Declined::Withheld("src".to_owned()))
        );
    }

    /// A name that is not UTF-8 cannot be held against the trust map, whose keys are strings,
    /// so it is left out the way a withheld one is.
    #[test]
    fn a_path_whose_name_is_not_utf8_is_left_out_as_withheld() {
        let repo = Repo::new("not-utf8");
        let blob = repo.blob("hidden\n");
        let mut tree = b"100644 \xffname\0".to_vec();
        tree.extend_from_slice(blob.as_bytes());
        let tree = repo.object(Kind::Tree, &tree);
        repo.point("refs/heads/main", repo.commit(tree, &[], T1, "odd"));
        for revision in ["HEAD", "HEAD:"] {
            let answer = repo
                .ask(Query::Show, Some(revision), None)
                .expect("answered");
            assert!(!answer.text.contains("hidden"), "{}", answer.text);
            assert!(!answer.text.contains("name"), "{}", answer.text);
            assert!(answer.withheld, "{revision}");
        }
    }

    /// A merge has more than one diff, and git's combined form is not one a planner can act
    /// on, so the merge says which diff to ask for instead of printing one.
    #[test]
    fn a_merge_is_shown_without_a_diff_and_names_the_diff_that_gives_one() {
        let (h, side, merge, _) = branchy("merge");
        let text = h.repo.text(Query::Show, "HEAD");
        assert!(
            text.starts_with(&format!(
                "commit {}\nMerge: {} {}\n",
                merge.to_hex(),
                short(h.third, 7),
                short(side, 7)
            )),
            "{text}"
        );
        assert!(!text.contains("diff --git"), "{text}");
        let pair = format!("{}^1 {}", short(merge, 7), short(merge, 7));
        assert!(text.contains(&format!("\"{pair}\"")), "{text}");
        assert!(
            h.repo
                .text(Query::Diff, &pair)
                .ends_with(" hello\n world\n+side\n")
        );
    }

    /// An annotated tag is shown with its own message and then the commit it names, which is
    /// what `git show v1` prints.
    #[test]
    fn a_tag_is_shown_with_its_message_then_its_commit() {
        let (h, _, _, _) = branchy("tag");
        let text = h.repo.text(Query::Show, "v1");
        assert!(
            text.starts_with(&format!(
                "tag v1\nTagger: T A Gger <tagger@example.com>\nDate:   2023-11-16 22:13:20 \
                 +0000\n\n    release one\n\ncommit {}\n",
                h.third.to_hex()
            )),
            "{text}"
        );
        assert!(text.contains("+world\n"), "{text}");
    }

    /// Bytes that are not text would arrive as noise, and a NUL is how git tells them apart,
    /// so a binary file is described by its size rather than printed.
    #[test]
    fn a_binary_file_is_described_rather_than_printed() {
        let repo = Repo::new("binary");
        let before = repo.object(Kind::Blob, b"\x00\x01before");
        let after = repo.object(Kind::Blob, b"\x00\x01after!");
        let first = repo.commit(
            repo.tree(&[("100644", "image.bin", before)]),
            &[],
            T1,
            "one",
        );
        let second = repo.commit(
            repo.tree(&[("100644", "image.bin", after)]),
            &[first],
            T1 + DAY,
            "two",
        );
        repo.point("refs/heads/main", second);
        assert_eq!(
            repo.text(Query::Show, "HEAD:image.bin"),
            "(image.bin is binary, 8 bytes)\n"
        );
        assert!(
            repo.text(Query::Diff, "HEAD~1..HEAD")
                .ends_with("Binary files a/image.bin and b/image.bin differ\n")
        );
    }

    /// `diff` compares two commits' trees, every file that differs in the shape `git diff`
    /// prints, and says so when nothing does rather than answering with nothing.
    #[test]
    fn diff_compares_two_commits_as_git_diff_prints_them() {
        let h = history("diff");
        let expected = format!(
            "diff --git a/README b/README\nindex {}..{} 100644\n--- a/README\n+++ b/README\n@@ -1 \
             +1,2 @@\n hello\n+world\ndiff --git a/src/lib.rs b/src/lib.rs\nnew file mode \
             100644\nindex 0000000..{}\n--- /dev/null\n+++ b/src/lib.rs\n@@ -0,0 +1 @@\n+pub fn \
             f() {{}}\n",
            short(h.readme, 7),
            short(h.changed, 7),
            short(h.lib, 7)
        );
        assert_eq!(h.repo.text(Query::Diff, "HEAD~2..HEAD"), expected);
        assert_eq!(h.repo.text(Query::Diff, "HEAD~2 HEAD"), expected);
        let narrowed = h
            .repo
            .ask(Query::Diff, Some("HEAD~2 HEAD"), Some("src"))
            .expect("answered");
        assert!(
            narrowed.text.starts_with("diff --git a/src/lib.rs"),
            "{}",
            narrowed.text
        );
        assert_eq!(narrowed.shown, ["src/lib.rs"]);
        assert_eq!(h.repo.text(Query::Diff, "HEAD HEAD"), "(no differences)\n");
    }

    /// Each query takes the revisions it can answer for, and a planner who writes the other
    /// shape is told which query takes it rather than given half an answer.
    #[test]
    fn a_query_given_the_wrong_shape_of_revision_says_which_query_takes_it() {
        let h = history("shapes");
        assert_eq!(
            h.repo.ask(Query::Diff, Some("HEAD"), None).map(|a| a.text),
            Err(Declined::DiffNeedsTwo)
        );
        assert_eq!(
            h.repo.ask(Query::Diff, None, None).map(|a| a.text),
            Err(Declined::DiffNeedsTwo)
        );
        assert_eq!(
            h.repo
                .ask(Query::Show, Some("HEAD~1..HEAD"), None)
                .map(|a| a.text),
            Err(Declined::TakesOne(Query::Show, "HEAD~1..HEAD".to_owned()))
        );
        assert_eq!(
            h.repo
                .ask(Query::Log, Some("HEAD~1 HEAD"), None)
                .map(|a| a.text),
            Err(Declined::PairIsForDiff("HEAD~1 HEAD".to_owned()))
        );
        assert_eq!(
            h.repo
                .ask(Query::Tags, Some("HEAD~1..HEAD"), None)
                .map(|a| a.text),
            Err(Declined::TakesOne(Query::Tags, "HEAD~1..HEAD".to_owned()))
        );
        let pattern = crate::regex::Regex::compile("hello").expect("compiled");
        let repository = h.repo.opened().expect("opened");
        let search = |revision| {
            let mut asked = request(Query::Search, Some(revision), None);
            asked.pattern = Some(&pattern);
            repository.answer(&asked, &|_| false).map(|a| a.text)
        };
        assert_eq!(
            search("HEAD~1..HEAD"),
            Err(Declined::TakesOne(Query::Search, "HEAD~1..HEAD".to_owned()))
        );
        assert_eq!(
            search("HEAD~1 HEAD"),
            Err(Declined::PairIsForDiff("HEAD~1 HEAD".to_owned()))
        );
    }

    /// A pattern is what a search looks for and nothing else takes one, and a list of tags names
    /// no file, so each is refused where it would otherwise be dropped without a word and the
    /// planner would take the answer for the one it asked.
    #[test]
    fn a_pattern_is_for_search_alone_and_tags_take_no_path() {
        let h = history("pattern-and-path");
        let pattern = crate::regex::Regex::compile("hello").expect("compiled");
        let repository = h.repo.opened().expect("opened");
        let ask = |query, path, pattern| {
            let mut asked = request(query, None, path);
            asked.pattern = pattern;
            repository.answer(&asked, &|_| false).map(|a| a.text)
        };
        assert_eq!(
            ask(Query::Search, None, None),
            Err(Declined::SearchNeedsPattern)
        );
        for query in [Query::Log, Query::Show, Query::Tags] {
            assert_eq!(
                ask(query, None, Some(&pattern)),
                Err(Declined::PatternIsForSearch(query))
            );
        }
        assert_eq!(
            ask(Query::Tags, Some("README"), None),
            Err(Declined::TagsTakeNoPath)
        );
    }

    /// GIT-5. `offset` and `limit` choose lines of a file a show prints, so given to any other
    /// question, or to a show of something that is not a file, each is refused by name. Dropped
    /// without a word, a log asked for line 2001 would be read as an answer about line 2001. The
    /// regressions it rejects are either argument dropped on any query, and a show of a commit, a
    /// tag, a directory or a submodule that prints itself whole and ignores them. A show of a file
    /// given them is answered.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn offset_and_limit_are_for_a_show_of_a_file_alone() {
        let (h, _, _, _) = branchy("offset-and-limit");
        let pinned = ObjectId::from_hex(b"1111111111111111111111111111111111111111").expect("id");
        let with_module = h.repo.commit(
            h.repo.tree(&[
                ("100644", "README", h.changed),
                ("160000", "vendor", pinned),
            ]),
            &[h.third],
            T1 + 3 * DAY,
            "pin",
        );
        h.repo.point("refs/heads/module", with_module);
        let pattern = crate::regex::Regex::compile("hello").expect("compiled");
        let repository = h.repo.opened().expect("opened");
        let ask = |query, revision, offset, limit| {
            let mut asked = request(query, revision, None);
            asked.offset = offset;
            asked.limit = limit;
            if query == Query::Search {
                asked.pattern = Some(&pattern);
            }
            repository.answer(&asked, &|_| false).map(|a| a.text)
        };
        for query in [
            Query::Log,
            Query::Diff,
            Query::Status,
            Query::Staged,
            Query::Tags,
            Query::Search,
        ] {
            let revision = (query == Query::Diff).then_some("HEAD~1 HEAD");
            for (offset, limit) in [(Some(2), None), (None, Some(1)), (Some(1), Some(1))] {
                assert_eq!(
                    ask(query, revision, offset, limit),
                    Err(Declined::LinesAreForShow(query)),
                    "{query:?} {offset:?} {limit:?}"
                );
            }
            assert!(
                ask(query, revision, None, None).is_ok()
                    || matches!(query, Query::Status | Query::Staged),
                "{query:?} without them"
            );
        }
        for (revision, is) in [
            ("HEAD", "a commit"),
            ("v1", "a tag"),
            ("HEAD:src", "a directory"),
            ("module:vendor", "a submodule"),
        ] {
            for (offset, limit) in [(Some(2), None), (None, Some(1))] {
                assert_eq!(
                    ask(Query::Show, Some(revision), offset, limit),
                    Err(Declined::LinesAreForAFile {
                        revision: revision.to_owned(),
                        is
                    }),
                    "{revision} {offset:?} {limit:?}"
                );
            }
            assert!(
                ask(Query::Show, Some(revision), None, None).is_ok(),
                "{revision}"
            );
        }
        assert_eq!(
            ask(Query::Show, Some("HEAD:README"), Some(2), Some(1)),
            Ok("world\n".to_owned())
        );
    }

    /// Which release came last is the newest version, where 0.10 follows 0.9, so tags are listed
    /// as `git tag --sort=-v:refname` lists them rather than as their names sort. A tag is read
    /// wherever git reads one: loose, packed, or loose over a packed one of the same name.
    #[test]
    fn tags_are_listed_newest_version_first_loose_and_packed_alike() {
        let (h, _, _, _) = branchy("tags");
        h.repo.point("refs/tags/v0.9.0", h.first);
        h.repo.point("refs/tags/v0.10.0", h.second);
        h.repo.point("refs/tags/v0.10.0-rc1", h.first);
        h.repo.point("refs/tags/v2", h.src);
        h.repo.point("refs/tags/v3.lock", h.third);
        h.repo.put(
            "packed-refs",
            &format!(
                "# pack-refs with: peeled fully-peeled \n{first} refs/heads/old\n{first} \
                 refs/tags/v0.10.0\n{first} refs/tags/v0.2.0\n",
                first = h.first.to_hex()
            ),
        );
        let commit = |name: &str, id: ObjectId, day: &str, subject: &str| {
            format!("{name} {} {day} A U Thor {subject}\n", short(id, 10))
        };
        let answer = h.repo.ask(Query::Tags, None, None).expect("answered");
        assert_eq!(
            answer.text,
            [
                format!("v2 {} (tree)\n", short(h.src, 10)),
                commit("v1", h.third, "2023-11-16", "third"),
                commit("v0.10.0-rc1", h.first, "2023-11-14", "first"),
                commit("v0.10.0", h.second, "2023-11-15", "second"),
                commit("v0.9.0", h.first, "2023-11-14", "first"),
                commit("v0.2.0", h.first, "2023-11-14", "first"),
            ]
            .concat()
        );
        assert_eq!((answer.next, answer.cut), (None, false));
        assert!(answer.shown.is_empty(), "{:?}", answer.shown);
        assert_eq!(answer.around, answer.text);
    }

    /// A digit run that starts with `0` is a fraction in git's version order, so it sorts below every
    /// number: `v1.05` and `v1.010` come after `v1.0`, not beside `v1.5` and `v1.10`. The expected
    /// order is what `git tag --sort=-v:refname` printed for these names.
    #[test]
    fn version_order_reads_a_digit_run_with_a_leading_zero_as_a_fraction() {
        let expected = [
            "x",
            "v2",
            "v1.10",
            "v1.9",
            "v1.5",
            "v1.1a",
            "v1.1.a",
            "v1.1",
            "v1.0.0",
            "v1.0.00",
            "v1.0",
            "v1.05",
            "v1.010",
            "v1.00",
            "v1.000",
            "v1",
            "v0.10.0-rc1",
            "v0.10.0",
            "v0.9.0",
            "v0.2.0",
            "v01",
            "a10b",
            "a9b",
            "a1b",
            "a01b",
            "2024.10.1",
            "2024.3.1",
            "2024.03.1",
            "1",
            "0",
            "01",
            "00",
            "001",
        ];
        let mut names = expected;
        names.reverse();
        names.sort_by(|a, b| version_order(b, a).then_with(|| a.cmp(b)));
        assert_eq!(names, expected);
    }

    /// With a revision, only the tags whose commit it reaches are listed, as `git tag --merged`
    /// lists them: the release before a version is the newest tag its history holds, not the
    /// newest in the repository.
    #[test]
    fn tags_given_a_revision_are_only_those_its_history_holds() {
        let (h, side, _, _) = branchy("tags-merged");
        h.repo.point("refs/tags/v0", h.first);
        h.repo.point("refs/tags/v-side", side);
        h.repo.point("refs/tags/tree", h.src);
        let names = |revision: Option<&str>| {
            h.repo
                .ask(Query::Tags, revision, None)
                .expect("answered")
                .text
                .lines()
                .map(|line| line.split(' ').next().unwrap_or_default().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(None), ["v1", "v0", "v-side", "tree"]);
        assert_eq!(names(Some("HEAD")), ["v1", "v0", "v-side"]);
        assert_eq!(names(Some("HEAD^1")), ["v1", "v0"]);
        assert_eq!(names(Some(&side.to_hex().to_string())), ["v0", "v-side"]);
        assert_eq!(names(Some("v1~2")), ["v0"]);
    }

    /// A list of tags pages as a log does: `count` at a time, the answer naming the skip that
    /// lists the next of them, and a skip past the end saying there is nothing there.
    #[test]
    fn tags_page_by_count_and_skip() {
        let (h, _, _, _) = branchy("tags-pages");
        for n in 2..=5 {
            h.repo.point(&format!("refs/tags/v{n}"), h.first);
        }
        let repository = h.repo.opened().expect("opened");
        let page = |skip: usize| {
            let mut asked = request(Query::Tags, None, None);
            asked.skip = skip;
            asked.count = 2;
            let answer = repository.answer(&asked, &|_| false).expect("answered");
            let names: Vec<String> = answer
                .text
                .lines()
                .map(|line| line.split(' ').next().unwrap_or_default().to_owned())
                .collect();
            (names.join(" "), answer.next, answer.cut)
        };
        assert_eq!(page(0), ("v5 v4".to_owned(), Some(2), true));
        assert_eq!(page(2), ("v3 v2".to_owned(), Some(4), true));
        assert_eq!(page(4), ("v1".to_owned(), None, false));
        let mut asked = request(Query::Tags, None, None);
        asked.skip = 5;
        assert_eq!(
            repository.answer(&asked, &|_| false).map(|a| a.text),
            Ok("(no tags match past the first 5)\n".to_owned())
        );
    }

    /// A revision whose history holds no tag says so, without the "past the first" a skip adds.
    #[test]
    fn a_revision_whose_history_holds_no_tag_lists_none() {
        let (h, _, _, _) = branchy("tags-none");
        assert_eq!(
            h.repo
                .ask(Query::Tags, Some(&h.first.to_hex().to_string()), None)
                .map(|a| a.text),
            Ok("(no tags match)\n".to_owned())
        );
    }

    /// Five files and what does not get searched: a link and a submodule, which are not a file's
    /// lines, as `git grep` over a tree leaves them. HEAD's tree holds `extra` too.
    fn searchable(name: &str, extra: Option<(&str, &str)>) -> (Repo, ObjectId) {
        let repo = Repo::new(name);
        let lib_before = repo.blob("fn needle() {}\nfn other() {}\n");
        let lib = repo.blob("fn needle() {}\nfn other() {}\nlet needle = 1;\n");
        let deep = repo.tree(&[("100644", "deep.rs", repo.blob("no match here\n"))]);
        let tree = |lib, extra: Option<(&str, &str)>| {
            let src = repo.tree(&[("100644", "lib.rs", lib), ("40000", "sub", deep)]);
            let mut entries = vec![
                ("100644", "a.txt", repo.blob("needle one\nhay\n")),
                ("100644", "img.bin", repo.object(Kind::Blob, b"\x00needle")),
                ("120000", "link", repo.blob("needle")),
                ("100644", "src.txt", repo.blob("a needle in src.txt\n")),
                ("40000", "src", src),
                ("160000", "vendored", repo.blob("needle\n")),
            ];
            if let Some((name, text)) = extra {
                entries.push(("100644", name, repo.blob(text)));
            }
            repo.tree(&entries)
        };
        let first = repo.commit(tree(lib_before, None), &[], T1, "one");
        let second = repo.commit(tree(lib, extra), &[first], T1 + DAY, "two");
        repo.point("refs/heads/main", second);
        (repo, first)
    }

    fn compiled(pattern: &str) -> crate::regex::Regex {
        crate::regex::Regex::compile(pattern).expect("a test's pattern compiles")
    }

    fn searched(
        repo: &Repo,
        revision: Option<&str>,
        path: Option<&str>,
        pattern: &str,
        withheld: &dyn Fn(&str) -> bool,
    ) -> Result<Answer, Declined> {
        let pattern = compiled(pattern);
        let mut asked = request(Query::Search, revision, path);
        asked.pattern = Some(&pattern);
        repo.opened()?.answer(&asked, withheld)
    }

    /// A search is `git grep` over the files at one revision, HEAD unless another is named: each
    /// matching line as `path:line:text` in the order git lists the tree, a binary file that
    /// matches named rather than printed, and a path narrowing it to the files beneath it.
    #[test]
    fn search_lists_the_lines_a_pattern_matches_at_a_revision_as_git_grep_does() {
        let (repo, first) = searchable("search", None);
        let answer = searched(&repo, None, None, "needle", &|_| false).expect("answered");
        assert_eq!(
            answer.text,
            "a.txt:1:needle one\nBinary file img.bin matches\nsrc.txt:1:a needle in \
             src.txt\nsrc/lib.rs:1:fn needle() {}\nsrc/lib.rs:3:let needle = 1;\n"
        );
        assert_eq!(
            (answer.next, answer.cut, answer.withheld),
            (None, false, false)
        );
        let printed = |path: &str, first_line, text: &str| Printed {
            path: path.to_owned(),
            first_line,
            text: text.to_owned(),
        };
        assert_eq!(
            answer.printed,
            [
                printed("a.txt", 1, "needle one\n"),
                printed("src.txt", 1, "a needle in src.txt\n"),
                printed("src/lib.rs", 1, "fn needle() {}\n"),
                printed("src/lib.rs", 3, "let needle = 1;\n"),
            ]
        );
        assert_eq!(answer.around, "\nBinary file img.bin matches\n\n\n\n");

        let older = searched(
            &repo,
            Some(&first.to_hex().to_string()),
            Some("src"),
            "needle",
            &|_| false,
        )
        .expect("answered");
        assert_eq!(older.text, "src/lib.rs:1:fn needle() {}\n");
        assert_eq!(older.shown, ["src/lib.rs", "src/sub/deep.rs"]);
        let inside =
            searched(&repo, None, Some("a.txt/inside"), "needle", &|_| false).expect("answered");
        assert_eq!(inside.text, "(no matches)\n");
        assert!(inside.shown.is_empty(), "{:?}", inside.shown);

        let expression = searched(&repo, None, None, r"^fn \w+\(\)", &|_| false).expect("answered");
        assert_eq!(
            expression.text,
            "src/lib.rs:1:fn needle() {}\nsrc/lib.rs:2:fn other() {}\n"
        );
    }

    /// The line text follows the second colon byte for byte, as `git grep -n` prints it, so a line
    /// that starts with a space shows that one space and indentation copied from the answer
    /// matches the file. A separator of the tool's own would show two.
    #[test]
    fn a_search_prints_an_indented_line_with_exactly_the_indentation_the_file_has() {
        let (repo, _) = searchable("search-indented", Some(("list.md", " - alpha item\n")));
        let answer = searched(&repo, None, Some("list.md"), "item", &|_| false).expect("answered");
        assert_eq!(answer.text, "list.md:1: - alpha item\n");
        assert_eq!(
            answer.printed,
            [Printed {
                path: "list.md".to_owned(),
                first_line: 1,
                text: " - alpha item\n".to_owned(),
            }]
        );
    }

    /// A search that found nothing in a file still read it, and says something about what it
    /// holds, so every file a search opened labels the answer, matched or not. One labelled by
    /// its matches alone would come back trusted from a file the map distrusts whenever that file
    /// happened not to match.
    #[test]
    fn a_search_shows_every_file_it_read_whether_or_not_it_matched() {
        let (repo, _) = searchable("search-shown", None);
        let every = [
            "a.txt",
            "img.bin",
            "src.txt",
            "src/lib.rs",
            "src/sub/deep.rs",
        ];
        let matched = searched(&repo, None, None, "needle", &|_| false).expect("answered");
        assert_eq!(matched.shown, every);
        let nothing = searched(&repo, None, None, "absent", &|_| false).expect("answered");
        assert_eq!(nothing.text, "(no matches)\n");
        assert_eq!(nothing.shown, every);
        assert!(nothing.printed.is_empty());
    }

    /// A path the trust map withholds is neither searched nor shown, and the answer says one was
    /// left out, but only where it was inside what the search was asked to cover.
    #[test]
    fn a_search_leaves_out_a_withheld_file_and_says_so() {
        let (repo, _) = searchable("search-withheld", None);
        let lib = |path: &str| path == "src/lib.rs";
        let answer = searched(&repo, None, None, "needle", &lib).expect("answered");
        assert!(!answer.text.contains("src/lib.rs"), "{}", answer.text);
        assert!(!answer.shown.iter().any(|p| p == "src/lib.rs"));
        assert!(answer.withheld);
        let elsewhere = searched(&repo, None, Some("a.txt"), "needle", &lib).expect("answered");
        assert_eq!(elsewhere.text, "a.txt:1:needle one\n");
        assert_eq!(elsewhere.shown, ["a.txt"]);
        assert!(
            !elsewhere.withheld,
            "a file outside the path was counted as left out"
        );
        let sibling = |path: &str| path == "src.txt";
        let beside = searched(&repo, None, Some("src"), "needle", &sibling).expect("answered");
        assert_eq!(beside.shown, ["src/lib.rs", "src/sub/deep.rs"]);
        assert!(
            !beside.withheld,
            "a withheld file beside the path was counted as left out"
        );
        assert_eq!(
            searched(&repo, None, Some("src/lib.rs"), "needle", &lib).map(|a| a.text),
            Err(Declined::Withheld("src/lib.rs".to_owned()))
        );
    }

    /// A search pages by the lines it prints, as a log does by commits: a matching line, a binary
    /// file that matches and a file too large to search are each one, so a skip starts the next
    /// page exactly where the last one stopped.
    #[test]
    fn a_search_pages_by_the_lines_it_prints() {
        let large = "needle\n".repeat((MAX_BLOB as usize) / 7 + 1);
        let size = large.len();
        let (repo, _) = searchable("search-pages", Some(("zz.log", &large)));
        let pattern = crate::regex::Regex::compile("needle").expect("compiled");
        let repository = repo.opened().expect("opened");
        let page = |skip: usize| {
            let mut asked = request(Query::Search, None, None);
            asked.pattern = Some(&pattern);
            asked.skip = skip;
            asked.count = 2;
            let answer = repository.answer(&asked, &|_| false).expect("answered");
            (answer.text, answer.next)
        };
        assert_eq!(
            page(0),
            (
                "a.txt:1:needle one\nBinary file img.bin matches\n".to_owned(),
                Some(2)
            )
        );
        assert_eq!(
            page(2),
            (
                "src.txt:1:a needle in src.txt\nsrc/lib.rs:1:fn needle() {}\n".to_owned(),
                Some(4)
            )
        );
        assert_eq!(
            page(4),
            (
                format!(
                    "src/lib.rs:3:let needle = 1;\n(zz.log is {size} bytes, more than read_git \
                     searches; use the search tool on the working copy, or run)\n"
                ),
                None
            )
        );
        assert_eq!(
            page(6),
            ("(no matches past the first 6)\n".to_owned(), None)
        );
    }

    /// A file past the size cap is searched for nothing and described by its size, but it was
    /// still read, so it labels the answer as every file a search opened does: one the map
    /// distrusts makes a search that matched only elsewhere untrusted too.
    #[test]
    fn a_file_past_the_size_cap_is_shown_whether_or_not_the_pattern_would_match_it() {
        let large = "needle\n".repeat((MAX_BLOB as usize) / 7 + 1);
        let (repo, _) = searchable("search-large-shown", Some(("zz.log", &large)));
        for pattern in ["needle", "absent"] {
            let answer = searched(&repo, None, None, pattern, &|_| false).expect("answered");
            assert!(
                answer.text.contains("(zz.log is "),
                "{pattern}: {}",
                answer.text
            );
            assert!(
                !answer.text.contains("zz.log:"),
                "{pattern}: {}",
                answer.text
            );
            assert!(
                answer.shown.iter().any(|path| path == "zz.log"),
                "{pattern}: a file past the cap was left out of what the answer showed: {:?}",
                answer.shown
            );
        }
    }

    /// A shallow clone stops at commits whose parents it never fetched, and git reads those
    /// commits as roots: following the parent would find nothing and fail the whole log.
    #[test]
    fn a_shallow_commit_is_read_as_having_no_parents() {
        let h = history("shallow");
        let hex = h.first.to_hex().to_string();
        std::fs::remove_file(h.repo.git.join("objects").join(&hex[..2]).join(&hex[2..]))
            .expect("first commit removed");
        assert_eq!(
            h.repo.ask(Query::Log, None, None).map(|a| a.text),
            Err(Declined::Unreadable)
        );

        h.repo.point("shallow", h.second);
        assert_eq!(
            h.repo.text(Query::Log, "HEAD"),
            format!(
                "{} 2023-11-16 A U Thor third\n{} 2023-11-15 A U Thor second\n",
                short(h.third, 10),
                short(h.second, 10)
            )
        );
    }

    /// A deadline already past stops the walk at once and the answer says it ran out of time,
    /// so a planner is not handed a partial log as though it were the whole one.
    #[test]
    fn a_read_out_of_time_says_so() {
        let h = history("deadline");
        let repository = h.repo.opened().expect("opened");
        let mut asked = request(Query::Log, None, None);
        asked.deadline = Instant::now();
        let answer = repository.answer(&asked, &|_| false).expect("answered");
        assert!(answer.timed_out);
        assert_eq!(answer.text, "");
    }

    /// A show of a file at a revision prints the lines from `offset`, at most `limit` of them,
    /// and records them with the line they start at, so a later part of a long file costs only
    /// that part and a credential in it is reported at the line the file has. A show that stops
    /// with lines left names the line that follows, and one that reached the file's end names
    /// none.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_show_of_a_file_prints_the_lines_asked_for_with_their_own_numbers() {
        let repo = Repo::new("ranged-show");
        let lines: Vec<String> = (1..=3000).map(|n| format!("line {n}")).collect();
        let big = repo.blob(&format!("{}\n", lines.join("\n")));
        let commit = repo.commit(repo.tree(&[("100644", "big.rs", big)]), &[], T1, "big");
        repo.point("refs/heads/main", commit);
        let opened = repo.opened().expect("opened");
        let ask = |offset: Option<usize>, limit: Option<usize>| {
            let mut asked = request(Query::Show, Some("HEAD:big.rs"), None);
            asked.offset = offset;
            asked.limit = limit;
            opened.answer(&asked, &|_| false).expect("answered")
        };

        let whole = ask(None, None);
        assert_eq!(whole.text.lines().count(), MAX_LINES);
        assert_eq!(whole.next_line, Some(MAX_LINES + 1));
        assert!(whole.cut);
        assert_eq!(whole.showed, Some(Showed::File));

        let rest = ask(Some(2001), None);
        assert_eq!(rest.text, format!("{}\n", lines[2000..].join("\n")));
        assert_eq!(rest.next_line, None, "the end of the file is not a cut");
        assert!(!rest.cut);
        assert_eq!(
            rest.printed,
            [Printed {
                path: "big.rs".to_owned(),
                first_line: 2001,
                text: rest.text.clone(),
            }]
        );

        let one = ask(Some(2500), Some(1));
        assert_eq!(one.text, "line 2500\n");
        assert_eq!(one.printed[0].first_line, 2500);
        assert_eq!((one.next_line, one.cut), (Some(2501), true));

        let at_the_end = ask(Some(2999), Some(5));
        assert_eq!(at_the_end.text, "line 2999\nline 3000\n");
        assert_eq!(at_the_end.next_line, None);

        for (offset, limit) in [(Some(0), Some(0)), (Some(usize::MAX), Some(usize::MAX))] {
            let answer = ask(offset, limit);
            assert!(
                answer.text.lines().count() <= MAX_LINES,
                "{offset:?} {limit:?}"
            );
        }
        assert_eq!(ask(Some(0), Some(0)).text, "line 1\n");
        let past = ask(Some(usize::MAX), None);
        assert!(past.printed.is_empty());
        assert_eq!(
            past.text,
            format!(
                "(big.rs has 3000 lines, so offset {} is past its end)\n",
                usize::MAX
            )
        );
    }

    /// `offset` and `limit` are the planner's numbers, so a show of a file is asked at every
    /// bound of each: the first line, the last, one past it and the largest number there is, and
    /// no limit, one line, the cap, one past it and the largest. Each answer is the file's lines
    /// from `max(offset, 1)`, at most `clamp(limit, 1, 2000)` of them and never past the end,
    /// with the offset of the next line where lines are left. The regressions it rejects are an
    /// off-by-one at the first line or the last, an offset of 0 that underflows, a limit of 0
    /// that prints nothing, and a limit past the cap that prints more than 2,000 lines.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_show_of_a_file_is_held_to_its_lines_at_every_bound_of_offset_and_limit() {
        const LINES: usize = 3000;
        let repo = Repo::new("ranged-show-bounds");
        let lines: Vec<String> = (1..=LINES).map(|n| format!("line {n}")).collect();
        let big = repo.blob(&format!("{}\n", lines.join("\n")));
        let commit = repo.commit(repo.tree(&[("100644", "big.rs", big)]), &[], T1, "big");
        repo.point("refs/heads/main", commit);
        let opened = repo.opened().expect("opened");

        for offset in [
            None,
            Some(0),
            Some(1),
            Some(LINES),
            Some(LINES + 1),
            Some(usize::MAX),
        ] {
            for limit in [
                None,
                Some(0),
                Some(1),
                Some(MAX_LINES),
                Some(MAX_LINES + 1),
                Some(usize::MAX),
            ] {
                let mut asked = request(Query::Show, Some("HEAD:big.rs"), None);
                asked.offset = offset;
                asked.limit = limit;
                let answer = opened.answer(&asked, &|_| false).expect("answered");
                let first = offset.unwrap_or(1).max(1);
                let case = format!("offset {offset:?} limit {limit:?}");
                if first > LINES {
                    assert_eq!(
                        answer.text,
                        format!("(big.rs has {LINES} lines, so offset {first} is past its end)\n"),
                        "{case}"
                    );
                    assert!(answer.printed.is_empty(), "{case}");
                    assert_eq!((answer.next_line, answer.cut), (None, false), "{case}");
                    continue;
                }
                let most = limit.unwrap_or(MAX_LINES).clamp(1, MAX_LINES);
                let last = (first - 1 + most).min(LINES);
                let expected = format!("{}\n", lines[first - 1..last].join("\n"));
                assert_eq!(answer.text, expected, "{case}");
                assert_eq!(
                    answer.printed,
                    [Printed {
                        path: "big.rs".to_owned(),
                        first_line: first,
                        text: expected.clone(),
                    }],
                    "{case}"
                );
                let next = (last < LINES).then_some(last + 1);
                assert_eq!(
                    (answer.next_line, answer.cut),
                    (next, next.is_some()),
                    "{case}"
                );
            }
        }
    }

    /// One answer is held to a number of lines and each line to a width, a minified file
    /// being one line, and either cut is reported so the answer is not taken as whole.
    #[test]
    fn an_answer_past_its_lines_or_a_line_past_its_width_is_cut() {
        let mut text = Text::default();
        for n in 0..MAX_LINES {
            assert!(text.line(&n.to_string()));
        }
        assert!(!text.cut, "exactly the cap is not a cut");
        assert!(!text.line("one more"));
        assert!(text.cut);
        assert_eq!(text.body.lines().count(), MAX_LINES);

        let mut wide = Text::default();
        wide.line(&"é".repeat(MAX_LINE_CHARS + 1));
        assert!(wide.cut);
        assert!(
            wide.shortened,
            "a line past its width was not marked shortened"
        );
        assert!(
            !text.shortened,
            "an answer past its lines was marked shortened"
        );
        assert_eq!(
            wide.body,
            format!("{} [line cut]\n", "é".repeat(MAX_LINE_CHARS))
        );
    }

    /// A listing or a diff that exactly fills the answer is whole; the entry after it is what
    /// makes it cut. A planner told a whole answer was cut narrows a question that needed none.
    /// A diff is checked both where its bytes run out first and where its lines do.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_listing_or_a_diff_that_fills_the_answer_says_it_was_cut_only_when_more_was_left() {
        let repo = Repo::new("fills");
        let empty = repo.blob("");
        let names: Vec<String> = (0..=MAX_LINES).map(|n| format!("f{n:04}")).collect();
        let files = |count: usize| -> Vec<(&str, &str, ObjectId)> {
            names[..count]
                .iter()
                .map(|name| ("100644", name.as_str(), empty))
                .collect()
        };
        for (count, cut) in [(MAX_LINES, false), (MAX_LINES + 1, true)] {
            let commit = repo.commit(repo.tree(&files(count)), &[], T1, "listing");
            repo.point("refs/heads/main", commit);
            let answer = repo
                .ask(Query::Show, Some("HEAD:"), None)
                .expect("answered");
            assert_eq!((answer.text.lines().count(), answer.cut), (MAX_LINES, cut));
            assert_eq!(
                answer.shown.len(),
                MAX_LINES + 1,
                "a file left out was shown"
            );
        }

        // An empty file added is one patch of a fixed size, so as many of them as the answer's
        // bytes hold fill it to within one patch, and one more is what makes it cut.
        let patch = format!(
            "diff --git a/f0000 b/f0000\nnew file mode 100644\nindex 0000000..{}\n",
            short(empty, 7)
        )
        .len();
        let whole = MAX_ANSWER_BYTES / patch;
        assert!(
            whole * 3 < MAX_LINES,
            "the bytes must run out before the lines"
        );
        let nothing = repo.commit(repo.tree(&[]), &[], T1, "nothing");
        for cut in [false, true] {
            let entries = files(whole + usize::from(cut));
            let commit = repo.commit(repo.tree(&entries), &[nothing], T1 + DAY, "files");
            repo.point("refs/heads/main", commit);
            let answer = repo
                .ask(Query::Diff, Some("HEAD~1..HEAD"), None)
                .expect("answered");
            assert_eq!(
                (answer.text.len(), answer.cut),
                (whole * patch, cut),
                "{cut}"
            );
            assert!(
                answer.text.starts_with(&format!(
                    "diff --git a/f0000 b/f0000\nnew file mode 100644\nindex 0000000..{}\ndiff \
                     --git a/f0001",
                    short(empty, 7)
                )),
                "an empty file added is more than its index line"
            );
            assert_eq!(answer.shown.len(), whole, "a file left out was shown");
        }

        // A diff of short lines fills its lines long before its bytes. One added file whose patch
        // is exactly the answer's lines is whole, and a second file after it is what makes it cut.
        let header = 6; // diff, new file mode, index, ---, +++ and @@ lines
        let fills = repo.blob(&"a\n".repeat(MAX_LINES - header));
        let more = repo.blob("b\n");
        for cut in [false, true] {
            let mut entries = vec![("100644", "a-lines", fills)];
            if cut {
                entries.push(("100644", "b-more", more));
            }
            let commit = repo.commit(repo.tree(&entries), &[nothing], T1 + DAY, "lines");
            repo.point("refs/heads/main", commit);
            let answer = repo
                .ask(Query::Diff, Some("HEAD~1..HEAD"), None)
                .expect("answered");
            assert!(
                answer.text.len() < MAX_ANSWER_BYTES,
                "the lines must run out before the bytes"
            );
            assert_eq!(
                (answer.text.lines().count(), answer.cut),
                (MAX_LINES, cut),
                "{cut}"
            );
            assert!(!answer.text.contains("b-more"), "{cut}");
            assert_eq!(answer.shown, ["a-lines"], "a file left out was shown");
        }
    }

    /// A commit of `count` files of `lines` lines of 100 characters each, every file changed from
    /// a one-line version, named `file-0`, `file-1` and so on, and the commit's own `HEAD`.
    /// Returns that commit.
    fn wide_changes(repo: &Repo, count: usize, lines: usize) -> ObjectId {
        let before = repo.blob("old\n");
        let body = |n: usize| -> String {
            (0..lines)
                .map(|j| format!("{:x<100}\n", format!("file {n} line {j} ")))
                .collect()
        };
        let names: Vec<String> = (0..count).map(|n| format!("file-{n}")).collect();
        let tree = |after: bool| {
            let entries: Vec<(&str, &str, ObjectId)> = names
                .iter()
                .enumerate()
                .map(|(n, name)| {
                    let id = if after { repo.blob(&body(n)) } else { before };
                    ("100644", name.as_str(), id)
                })
                .collect();
            repo.tree(&entries)
        };
        let first = repo.commit(tree(false), &[], T1, "before");
        let second = repo.commit(tree(true), &[first], T1 + DAY, "after");
        repo.point("refs/heads/main", second);
        second
    }

    /// A diff under 2,000 lines and 2,000 characters a line can hold megabytes, and every later
    /// request in the turn sends the answer again, so a diff holds at most [`MAX_ANSWER_BYTES`].
    /// It ends at a file it holds whole and says it was cut, and a file that did not fit is
    /// neither printed in part nor named as shown, so the label and the credential scan are for
    /// what the planner was sent. A diff, a show of the same commit and a show of an annotated tag
    /// that names it are held alike. The regressions it rejects are no byte bound, a bound that
    /// cuts the second file mid-hunk, one that records the path of a file it left out, and a hold
    /// in a show that leaves out a tag.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_diff_stops_at_its_bytes_on_a_whole_file_and_names_only_the_files_it_printed() {
        let repo = Repo::new("diff-bytes");
        // Each patch is about 10,500 bytes: one fits and two do not.
        let head = wide_changes(&repo, 3, 100);
        let tag = repo.object(
            Kind::Tag,
            format!(
                "object {}\ntype commit\ntag wide\ntagger T A Gger <tagger@example.com> {} +0000\n\n\
                 release wide\n",
                head.to_hex(),
                T1 + 2 * DAY
            )
            .as_bytes(),
        );
        repo.point("refs/tags/wide", tag);
        for (query, revision) in [
            (Query::Diff, "HEAD~1..HEAD"),
            (Query::Show, "HEAD"),
            (Query::Show, "wide"),
        ] {
            let answer = repo.ask(query, Some(revision), None).expect("answered");
            let case = format!("{query:?} {revision}");
            assert!(
                answer.text.len() <= MAX_ANSWER_BYTES,
                "{case}: {}",
                answer.text.len()
            );
            assert!(
                answer.cut,
                "{case}: an answer that left files out was not cut"
            );
            assert!(
                answer.text.contains("diff --git a/file-0 b/file-0"),
                "{case}"
            );
            assert!(
                !answer.text.contains("file-1"),
                "{case}: a file that did not fit was started on the answer anyway"
            );
            assert!(
                answer
                    .text
                    .ends_with(&format!("+{:x<100}\n", "file 0 line 99 ")),
                "{case}: the answer did not end at the last line of a whole file"
            );
            assert_eq!(answer.shown, ["file-0"], "{case}");
            assert_eq!(
                answer
                    .printed
                    .iter()
                    .map(|p| p.path.as_str())
                    .collect::<Vec<_>>(),
                ["file-0", "file-0"],
                "{case}: lines of a file left out were kept for the credential scan"
            );
            assert_eq!(
                answer.around.lines().count(),
                answer.text.lines().count(),
                "{case}"
            );
            assert!(!answer.timed_out, "{case}");
        }

        // A diff narrowed to the second file is the page the first one left out.
        let second = repo
            .ask(Query::Diff, Some("HEAD~1..HEAD"), Some("file-1"))
            .expect("answered");
        assert!(second.text.contains("diff --git a/file-1 b/file-1"));
        assert!(!second.cut, "a diff under its bytes was cut");
    }

    /// A diff that is exactly its bytes is whole. The answer is cut only where another file was
    /// left out, so a planner is not told to narrow a question that needed no narrowing.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_diff_that_holds_all_its_files_within_its_bytes_is_not_cut() {
        let repo = Repo::new("diff-bytes-whole");
        wide_changes(&repo, 1, 100);
        let answer = repo
            .ask(Query::Diff, Some("HEAD~1..HEAD"), None)
            .expect("answered");
        assert!(answer.text.len() > MAX_ANSWER_BYTES / 2);
        assert!(!answer.cut);
        assert_eq!(answer.shown, ["file-0"]);
    }

    /// A file whose patch alone is over the bytes cannot wait for a page it fits on, so it is
    /// shown as far as its whole lines fit, as a message over a page of a log is.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_first_file_over_the_bytes_is_shown_as_far_as_it_fits() {
        let repo = Repo::new("diff-bytes-first");
        wide_changes(&repo, 2, 400);
        let answer = repo
            .ask(Query::Diff, Some("HEAD~1..HEAD"), None)
            .expect("answered");
        assert!(answer.cut);
        assert!(
            answer.text.len() <= MAX_ANSWER_BYTES,
            "{}",
            answer.text.len()
        );
        assert!(
            answer.text.len() + 101 > MAX_ANSWER_BYTES,
            "the answer stopped with room for another line: {}",
            answer.text.len()
        );
        assert!(answer.text.contains("diff --git a/file-0 b/file-0"));
        assert!(!answer.text.contains("file-1"));
        assert_eq!(answer.shown, ["file-0"]);
        assert!(answer.text.ends_with('\n') && !answer.text.contains(" [line cut]"));
    }

    /// A show of a file prints whole lines up to the bytes the answer holds, and names the line
    /// that follows, so paging by it prints every line once. The lines are short enough that the
    /// bytes run out long before 2,000 lines.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_show_of_a_file_stops_at_its_bytes_and_names_the_line_that_follows() {
        let repo = Repo::new("show-file-bytes");
        let lines: Vec<String> = (1..=300)
            .map(|n| format!("{:x<100}", format!("{n} ")))
            .collect();
        let big = repo.blob(&format!("{}\n", lines.join("\n")));
        let commit = repo.commit(repo.tree(&[("100644", "wide.txt", big)]), &[], T1, "wide");
        repo.point("refs/heads/main", commit);
        let opened = repo.opened().expect("opened");
        let mut seen = Vec::new();
        let mut offset = 1;
        loop {
            let mut asked = request(Query::Show, Some("HEAD:wide.txt"), None);
            asked.offset = Some(offset);
            let answer = opened.answer(&asked, &|_| false).expect("answered");
            assert!(
                answer.text.len() <= MAX_ANSWER_BYTES,
                "{}",
                answer.text.len()
            );
            seen.extend(answer.text.lines().map(str::to_owned));
            match answer.next_line {
                Some(next) => {
                    assert!(answer.cut);
                    assert_eq!(next, offset + answer.text.lines().count());
                    assert!(
                        answer.text.len() + 101 > MAX_ANSWER_BYTES,
                        "the page stopped with room for another line"
                    );
                    offset = next;
                }
                None => {
                    assert!(!answer.cut, "the last page said it was cut");
                    break;
                }
            }
        }
        assert_eq!(
            seen, lines,
            "paging by the offsets named did not print every line once"
        );
    }

    /// Each file's lines an answer holds are kept apart with the line of the file they start at,
    /// the new side and the old side of a diff each whole, and the rest of the answer is kept with
    /// those lines left blank: a credential is found in a file as a read of that file would find
    /// it, and at the line the person would open.
    #[test]
    fn each_file_an_answer_shows_is_kept_with_the_line_it_starts_at() {
        let repo = Repo::new("printed");
        let lines: Vec<String> = (1..=10).map(|n| n.to_string()).collect();
        let before = repo.blob(&format!("{}\n", lines.join("\n")));
        let mut changed = lines.clone();
        changed[7] = "eight".to_owned();
        let after = repo.blob(&format!("{}\n", changed.join("\n")));
        let first = repo.commit(repo.tree(&[("100644", "notes", before)]), &[], T1, "one");
        let second = repo.commit(
            repo.tree(&[("100644", "notes", after)]),
            &[first],
            T1 + DAY,
            "two",
        );
        repo.point("refs/heads/main", second);

        let answer = repo.ask(Query::Show, Some("HEAD"), None).expect("answered");
        let printed = |first_line, text: &str| Printed {
            path: "notes".to_owned(),
            first_line,
            text: text.to_owned(),
        };
        assert_eq!(
            answer.printed,
            [
                printed(5, "5\n6\n7\neight\n9\n10\n"),
                printed(5, "5\n6\n7\n8\n9\n10\n"),
            ]
        );
        assert_eq!(answer.around.lines().count(), answer.text.lines().count());
        assert!(
            answer.around.contains("\n    two\n") && answer.around.contains("@@ -5,6 +5,6 @@\n\n"),
            "{}",
            answer.around
        );
        assert!(!answer.around.contains("eight"), "{}", answer.around);

        let file = repo
            .ask(Query::Show, Some("HEAD:notes"), None)
            .expect("answered");
        assert_eq!(
            file.printed,
            [printed(1, &format!("{}\n", changed.join("\n")))]
        );
    }

    /// A file's bytes that are not UTF-8 are shown as `\xNN`, each on its own, so two versions that
    /// differ only in such a byte are shown differing rather than as one line twice.
    #[test]
    fn bytes_that_are_not_utf8_are_shown_escaped_and_diffed_as_bytes() {
        let repo = Repo::new("not-utf8-diff");
        let before = repo.object(Kind::Blob, b"caf\xe9\n");
        let after = repo.object(Kind::Blob, b"caf\xe8\n");
        let first = repo.commit(repo.tree(&[("100644", "menu", before)]), &[], T1, "one");
        let second = repo.commit(
            repo.tree(&[("100644", "menu", after)]),
            &[first],
            T1 + DAY,
            "two",
        );
        repo.point("refs/heads/main", second);
        assert_eq!(repo.text(Query::Show, "HEAD:menu"), "caf\\xe8\n");
        let diff = repo.text(Query::Diff, "HEAD~1..HEAD");
        assert!(
            diff.ends_with("@@ -1 +1 @@\n-caf\\xe9\n+caf\\xe8\n"),
            "{diff}"
        );
    }

    /// Two small edits far apart in a long file are two small hunks, as `git diff` prints them,
    /// and not a notice that the sides are too different. The lines between them are the same.
    #[test]
    fn edits_far_apart_in_a_long_file_are_two_hunks() {
        let repo = Repo::new("far-apart");
        let lines = |extra: bool| -> String {
            let mut text = String::new();
            for n in 1..=5000 {
                if extra && n == 5 {
                    text.push_str("inserted early\n");
                }
                if extra && n == 4995 {
                    text.push_str("inserted late\n");
                }
                text.push_str(&format!("line {n}\n"));
            }
            text
        };
        let (before, after) = (repo.blob(&lines(false)), repo.blob(&lines(true)));
        let first = repo.commit(repo.tree(&[("100644", "long", before)]), &[], T1, "one");
        let second = repo.commit(
            repo.tree(&[("100644", "long", after)]),
            &[first],
            T1 + DAY,
            "two",
        );
        repo.point("refs/heads/main", second);

        let diff = repo.text(Query::Diff, "HEAD~1..HEAD");

        let (_, hunks) = diff.split_once("+++ b/long\n").expect(&diff);
        assert_eq!(
            hunks,
            "@@ -2,6 +2,7 @@\n line 2\n line 3\n line 4\n+inserted early\n line 5\n line 6\n \
             line 7\n@@ -4992,6 +4993,7 @@\n line 4992\n line 4993\n line 4994\n+inserted late\n \
             line 4995\n line 4996\n line 4997\n"
        );
    }

    /// Where a stretch has no line to be lined up by, the notice says between which lines the
    /// sides differ and that the counts are limits, rather than counting the lines between the
    /// first change and the last as removed and added.
    #[test]
    fn a_stretch_that_cannot_be_lined_up_is_named_by_its_lines() {
        let repo = Repo::new("unalignable");
        let lines = |changed: bool| -> String {
            let mut text = String::new();
            for n in 1..=4000 {
                let line = match (changed, n) {
                    (true, 11) => "changed early".to_owned(),
                    (true, 3991) => "changed late".to_owned(),
                    (false, 1001..=3000) => ["p", "q"][n % 2].to_owned(),
                    (true, 1001..=3000) => ["r", "s"][n % 2].to_owned(),
                    _ => format!("line {n}"),
                };
                text.push_str(&line);
                text.push('\n');
            }
            text
        };
        let (before, after) = (repo.blob(&lines(false)), repo.blob(&lines(true)));
        let first = repo.commit(repo.tree(&[("100644", "long", before)]), &[], T1, "one");
        let second = repo.commit(
            repo.tree(&[("100644", "long", after)]),
            &[first],
            T1 + DAY,
            "two",
        );
        repo.point("refs/heads/main", second);

        let diff = repo.text(Query::Diff, "HEAD~1..HEAD");

        assert!(
            diff.ends_with(
                "+++ b/long\n(too different to diff line by line: the sides differ between lines \
                 11-3991 of a and lines 11-3991 of b, and the lines that could not be matched up \
                 lie within lines 1001-3000 of a and lines 1001-3000 of b; removing at most 2002 \
                 lines and adding at most 2002)\n"
            ),
            "{diff}"
        );
    }

    /// `since` and `until` come from the planner, and a day that is not on the calendar would
    /// otherwise land on a neighbouring one without anyone being told.
    #[test]
    fn only_a_real_calendar_day_is_read_as_one() {
        assert_eq!(parse_day("1970-01-01"), Some(0));
        assert_eq!(parse_day("1970-01-02"), Some(DAY));
        assert_eq!(parse_day("2023-11-14"), Some(T1 - T1 % DAY));
        for real in ["2024-02-29", "2000-02-29", "2023-12-31"] {
            let start = parse_day(real).expect(real);
            assert_eq!(day(start, 0), real);
        }
        for unreal in [
            "2023-02-29",
            "1900-02-29",
            "2023-13-01",
            "2023-00-10",
            "2023-01-00",
            "2023-04-31",
            "2023-1-01",
            "2023-01-01T00",
            "+023-01-01",
            "2023/01/01",
            "",
        ] {
            assert_eq!(parse_day(unreal), None, "{unreal}");
        }
    }

    /// A signature's time is shown in the zone it was made in, as git shows it, so a date a
    /// planner reads matches the one the author saw.
    #[test]
    fn a_signature_time_is_shown_in_its_own_zone() {
        assert_eq!(stamp(T1, 0), "2023-11-14 22:13:20 +0000");
        assert_eq!(stamp(T1, -5 * 3600), "2023-11-14 17:13:20 -0500");
        assert_eq!(stamp(T1, 5 * 3600 + 1800), "2023-11-15 03:43:20 +0530");
        assert_eq!(day(T1, 2 * 3600), "2023-11-15");
    }

    /// The per-worktree configuration changes what a read means as the shared one does, so it
    /// is held to the same rules.
    #[test]
    fn the_per_worktree_configuration_is_held_to_the_same_rules() {
        let h = history("config-worktree");
        h.repo
            .put("config.worktree", "[core]\n\tworktree = /elsewhere\n");
        assert_eq!(
            h.repo.ask(Query::Log, None, None).map(|a| a.text),
            Err(Declined::Worktree)
        );
    }

    /// Symbolic refs that point at each other would otherwise be followed forever.
    #[test]
    fn a_loop_of_symbolic_refs_is_declined() {
        let h = history("symbolic-loop");
        h.repo.put("refs/heads/a", "ref: refs/heads/b\n");
        h.repo.put("refs/heads/b", "ref: refs/heads/a\n");
        h.repo.put("HEAD", "ref: refs/heads/a\n");
        assert_eq!(
            h.repo.ask(Query::Log, None, None).map(|a| a.text),
            Err(Declined::Unreadable)
        );
    }

    /// A tree entry git itself refuses to check out, `..` or a name holding a `/`, would join
    /// into a path the trust map holds under another key, so a tree holding one is not read.
    #[test]
    fn a_tree_entry_whose_name_would_leave_its_directory_is_not_read() {
        for name in ["..", ".", "a/b"] {
            let repo = Repo::new(&format!("entry-{}", name.replace(['/', '.'], "x")));
            let secret = repo.blob("secret\n");
            let mut tree = format!("100644 {name}\0").into_bytes();
            tree.extend_from_slice(secret.as_bytes());
            let tree = repo.object(Kind::Tree, &tree);
            repo.point("refs/heads/main", repo.commit(tree, &[], T1, "odd"));
            for revision in ["HEAD", "HEAD:"] {
                assert_eq!(
                    repo.ask(Query::Show, Some(revision), None).map(|a| a.text),
                    Err(Declined::Unreadable),
                    "{name} in {revision}"
                );
            }
        }
    }

    /// A file past the size cap would be inflated whole to print a part of it, so it is
    /// described by its size, read from the object's header alone.
    #[test]
    fn a_file_past_the_size_cap_is_described_by_its_size() {
        let repo = Repo::new("large");
        let size = usize::try_from(MAX_BLOB).expect("fits") + 1;
        let large = repo.object(Kind::Blob, &vec![b'x'; size]);
        let small = repo.blob("x\n");
        let first = repo.commit(repo.tree(&[("100644", "big", small)]), &[], T1, "small");
        let second = repo.commit(
            repo.tree(&[("100644", "big", large)]),
            &[first],
            T1 + DAY,
            "big",
        );
        repo.point("refs/heads/main", second);
        assert_eq!(
            repo.text(Query::Show, "HEAD:big"),
            format!(
                "(big is {size} bytes, more than read_git shows; use read_file on the working copy, or run)\n"
            )
        );
        // A diff reads a file past that cap and prints the lines that changed. The side here is
        // one line of `size` bytes, so what it prints is that line cut at the line width.
        let diffed = repo.text(Query::Diff, "HEAD~1 HEAD");
        assert!(
            diffed.ends_with(&format!(
                "@@ -1 +1 @@\n-x\n+{} [line cut]\n",
                "x".repeat(crate::git::MAX_LINE_CHARS - 1)
            )),
            "{diffed}"
        );
    }

    /// GIT-9. A show given an `offset` or a `limit` of a file past the size cap prints no part of
    /// it and describes it by its size, as a show given neither does, since printing any part
    /// inflates the whole blob. The regression it rejects is a show that applies the range before
    /// the size check and prints lines of the large file.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_show_given_offset_or_limit_prints_no_part_of_a_file_past_the_size_cap() {
        let repo = Repo::new("large-ranged");
        let size = usize::try_from(MAX_BLOB).expect("fits") + 1;
        let bytes: Vec<u8> = (0..size)
            .map(|i| if i % 100 == 99 { b'\n' } else { b'x' })
            .collect();
        let large = repo.object(Kind::Blob, &bytes);
        let commit = repo.commit(repo.tree(&[("100644", "big", large)]), &[], T1, "big");
        repo.point("refs/heads/main", commit);
        let opened = repo.opened().expect("opened");
        for (offset, limit) in [(Some(1), None), (None, Some(1)), (Some(2), Some(3))] {
            let mut asked = request(Query::Show, Some("HEAD:big"), None);
            asked.offset = offset;
            asked.limit = limit;
            let answer = opened.answer(&asked, &|_| false).expect("answered");
            assert_eq!(
                answer.text,
                format!(
                    "(big is {size} bytes, more than read_git shows; use read_file on the working copy, or run)\n"
                ),
                "{offset:?} {limit:?}"
            );
            assert!(answer.printed.is_empty(), "{offset:?} {limit:?}");
            assert_eq!(answer.next_line, None, "{offset:?} {limit:?}");
        }
    }

    /// TOOL-6. The note for a file past the size cap points at `read_file` and `run` only where
    /// the turn's list holds them, and says only the size where it holds neither. The control is
    /// the full list, whose text is what was written before the list was consulted. The
    /// regression it rejects is a note that names both tools whatever the turn was offered.
    #[test]
    fn the_note_for_a_file_past_the_size_cap_names_only_the_tools_the_turn_holds() {
        let repo = Repo::new("large-beside");
        let size = usize::try_from(MAX_BLOB).expect("fits") + 1;
        let large = repo.object(Kind::Blob, &vec![b'x'; size]);
        let commit = repo.commit(repo.tree(&[("100644", "big", large)]), &[], T1, "big");
        repo.point("refs/heads/main", commit);
        let every = crate::tools::Beside::every();
        for (beside, said) in [
            (every, "; use read_file on the working copy, or run"),
            (
                crate::tools::Beside::every().without(crate::tools::Named::Run),
                "; use read_file on the working copy",
            ),
            (
                crate::tools::Beside::every().without(crate::tools::Named::ReadFile),
                "; use run",
            ),
            (
                crate::tools::Beside::every()
                    .without(crate::tools::Named::Run)
                    .without(crate::tools::Named::ReadFile),
                "",
            ),
        ] {
            let mut asked = request(Query::Show, Some("HEAD:big"), None);
            asked.beside = beside;
            let answer = repo
                .opened()
                .expect("opened")
                .answer(&asked, &|_| false)
                .expect("answered");
            assert_eq!(
                answer.text,
                format!("(big is {size} bytes, more than read_git shows{said})\n"),
                "{beside:?}"
            );
        }
    }

    /// A diff reads a file past the show and search cap and compares only the lines that differ, so
    /// a changed line in a file of 140,000 lines is its hunk at the line number the file has it,
    /// and not a note that the file was too large. The regressions it rejects are a diff that still
    /// declines the file at the show cap, one that numbers a hunk from the first line of the region
    /// it compared, and one that drops the lines around a change at either end of the file.
    #[test]
    fn a_changed_line_in_a_file_past_the_size_cap_is_diffed_at_its_own_line_numbers() {
        let file = |changed: &[(usize, &str)]| {
            (1..=140_000)
                .map(|n| match changed.iter().find(|(at, _)| *at == n) {
                    Some((_, text)) => format!("{text}\n"),
                    None => format!("line {n:06}\n"),
                })
                .collect::<String>()
        };
        let before = file(&[]);
        assert!(
            before.len() as u64 > MAX_BLOB,
            "the fixture is past the cap"
        );
        let after = file(&[(1, "first"), (70_000, "middle"), (140_000, "last")]);
        let repo = Repo::new("large-diff");
        let (old, new) = (repo.blob(&before), repo.blob(&after));
        let first = repo.commit(repo.tree(&[("100644", "big", old)]), &[], T1, "one");
        let second = repo.commit(
            repo.tree(&[("100644", "big", new)]),
            &[first],
            T1 + DAY,
            "two",
        );
        repo.point("refs/heads/main", second);
        let hunks = concat!(
            "--- a/big\n+++ b/big\n",
            "@@ -1,4 +1,4 @@\n-line 000001\n+first\n line 000002\n line 000003\n line 000004\n",
            "@@ -69997,7 +69997,7 @@\n line 069997\n line 069998\n line 069999\n-line 070000\n",
            "+middle\n line 070001\n line 070002\n line 070003\n",
            "@@ -139997,4 +139997,4 @@\n line 139997\n line 139998\n line 139999\n",
            "-line 140000\n+last\n",
        );
        let diffed = repo
            .ask(Query::Diff, Some("HEAD~1 HEAD"), None)
            .expect("answered");
        assert!(diffed.text.ends_with(hunks), "{}", diffed.text);
        assert!(
            !diffed.cut,
            "a small change in a large file is not a cut answer"
        );
        assert_eq!(diffed.shown, vec!["big".to_owned()]);
        assert_eq!(
            diffed
                .printed
                .iter()
                .map(|p| p.first_line)
                .collect::<Vec<_>>(),
            vec![1, 1, 69_997, 69_997, 139_997, 139_997],
            "{:?}",
            diffed.printed
        );
        assert_eq!(
            diffed.printed[2],
            Printed {
                path: "big".to_owned(),
                first_line: 69_997,
                text: "line 069997\nline 069998\nline 069999\nmiddle\nline 070001\nline 070002\n\
                       line 070003\n"
                    .to_owned(),
            }
        );
        let shown = repo.text(Query::Show, "HEAD");
        assert!(shown.ends_with(hunks), "{shown}");
    }

    /// A change in the middle of a large file is compared as a stretch that starts partway in, and
    /// its hunk keeps the line numbers the file has. The regression it rejects is numbering the
    /// hunk from the first line of that stretch, which prints `@@ -1,7 +1,7 @@`.
    #[test]
    fn a_change_in_the_middle_of_a_large_file_keeps_its_line_numbers() {
        let file = |middle: &str| {
            (1..=140_000)
                .map(|n| match n {
                    70_000 => format!("{middle}\n"),
                    _ => format!("line {n:06}\n"),
                })
                .collect::<String>()
        };
        let repo = Repo::new("large-diff-middle");
        let (old, new) = (repo.blob(&file("line 070000")), repo.blob(&file("middle")));
        let first = repo.commit(repo.tree(&[("100644", "big", old)]), &[], T1, "one");
        let second = repo.commit(
            repo.tree(&[("100644", "big", new)]),
            &[first],
            T1 + DAY,
            "two",
        );
        repo.point("refs/heads/main", second);
        let diffed = repo.text(Query::Diff, "HEAD~1 HEAD");
        assert!(
            diffed.ends_with(concat!(
                "@@ -69997,7 +69997,7 @@\n line 069997\n line 069998\n line 069999\n",
                "-line 070000\n+middle\n line 070001\n line 070002\n line 070003\n",
            )),
            "{diffed}"
        );
    }

    /// A file past the cap that is added or deleted has one empty side and is cut at the answer's
    /// lines as a small one is, and a binary one is named and not printed. A diff that handled only
    /// a change between two text sides would decline or mis-number these.
    #[test]
    fn a_large_file_added_deleted_or_binary_is_diffed_as_a_small_one_is() {
        let text = (1..=140_000)
            .map(|n| format!("line {n:06}\n"))
            .collect::<String>();
        let binary = vec![0u8; usize::try_from(MAX_BLOB).expect("fits") + 1];
        let repo = Repo::new("large-diff-sides");
        let (empty, text, binary) = (
            repo.tree(&[]),
            repo.blob(&text),
            repo.object(Kind::Blob, &binary),
        );
        let with_text = repo.commit(repo.tree(&[("100644", "big", text)]), &[], T1, "text");
        let without = repo.commit(empty, &[with_text], T1 + DAY, "none");
        let with_binary = repo.commit(
            repo.tree(&[("100644", "big", binary)]),
            &[without],
            T1 + 2 * DAY,
            "binary",
        );
        repo.point("refs/heads/main", with_binary);
        let between = |from: ObjectId, to: ObjectId| {
            repo.ask(
                Query::Diff,
                Some(&format!("{} {}", from.to_hex(), to.to_hex())),
                None,
            )
            .expect("answered")
        };
        let added = between(without, with_text);
        assert!(
            added
                .text
                .contains("\n@@ -0,0 +1,140000 @@\n+line 000001\n+line 000002\n"),
            "{}",
            &added.text[..added.text.len().min(400)]
        );
        assert!(added.cut, "the answer was not cut at its lines");
        let deleted = between(with_text, without);
        assert!(
            deleted
                .text
                .contains("\n@@ -1,140000 +0,0 @@\n-line 000001\n-line 000002\n"),
            "{}",
            &deleted.text[..deleted.text.len().min(400)]
        );
        assert!(deleted.cut);
        let changed = between(with_text, with_binary);
        assert!(
            changed
                .text
                .ends_with("Binary files a/big and b/big differ\n"),
            "{}",
            changed.text
        );
    }

    /// TOOL-6. The note for a file past the size a diff reads points at `read_file` and `run`, and
    /// the one for a file past the size a search reads at the `search` tool and `run`, each only
    /// where the turn's list holds it. The regressions they reject are a note that names a tool
    /// whatever the turn was offered, and a search note that sends the planner to `read_file`,
    /// which reads a range of lines and cannot find a pattern in a file. The blob is one byte past
    /// the diff's cap, the smallest that still reaches the diff's note.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn the_notes_for_a_file_past_the_diff_and_search_caps_name_only_the_tools_the_turn_holds() {
        let repo = Repo::new("large-diff-beside");
        let size = usize::try_from(MAX_DIFF_BLOB).expect("fits") + 1;
        let large = repo.object(Kind::Blob, &vec![b'x'; size]);
        let small = repo.blob("x\n");
        let first = repo.commit(repo.tree(&[("100644", "big", small)]), &[], T1, "small");
        let second = repo.commit(
            repo.tree(&[("100644", "big", large)]),
            &[first],
            T1 + DAY,
            "big",
        );
        repo.point("refs/heads/main", second);
        let pattern = compiled("x");
        let run = crate::tools::Named::Run;
        let read_file = crate::tools::Named::ReadFile;
        for (beside, said) in [
            (
                crate::tools::Beside::every(),
                "; use read_file on the working copy, or run",
            ),
            (
                crate::tools::Beside::every().without(run),
                "; use read_file on the working copy",
            ),
            (
                crate::tools::Beside::every().without(read_file),
                "; use run",
            ),
            (
                crate::tools::Beside::every()
                    .without(run)
                    .without(read_file),
                "",
            ),
        ] {
            let answer = |query, revision| {
                let mut asked = request(query, Some(revision), None);
                asked.beside = beside;
                if query == Query::Search {
                    asked.pattern = Some(&pattern);
                }
                repo.opened()
                    .expect("opened")
                    .answer(&asked, &|_| false)
                    .expect("answered")
                    .text
            };
            let note =
                format!("(not diffed: a side is {size} bytes, more than read_git diffs{said})\n");
            let diffed = answer(Query::Diff, "HEAD~1 HEAD");
            assert!(diffed.ends_with(&note), "{beside:?}: {diffed}");
            let shown = answer(Query::Show, "HEAD");
            assert!(shown.ends_with(&note), "{beside:?}: {shown}");
        }
        // A search's note names what searches the file: the search tool on the working copy, which
        // reads a file of any size, and run. read_file is not named, since it reads a range and
        // finds nothing.
        let search = crate::tools::Named::Search;
        for (beside, said) in [
            (
                crate::tools::Beside::every(),
                "; use the search tool on the working copy, or run",
            ),
            (
                crate::tools::Beside::every().without(run),
                "; use the search tool on the working copy",
            ),
            (crate::tools::Beside::every().without(search), "; use run"),
            (
                crate::tools::Beside::every().without(run).without(search),
                "",
            ),
        ] {
            let mut asked = request(Query::Search, Some("HEAD"), None);
            asked.beside = beside;
            asked.pattern = Some(&pattern);
            let searched = repo
                .opened()
                .expect("opened")
                .answer(&asked, &|_| false)
                .expect("answered")
                .text;
            assert_eq!(
                searched,
                format!("(big is {size} bytes, more than read_git searches{said})\n"),
                "{beside:?}"
            );
        }
    }

    /// A submodule's commit lives in another repository, which read_git does not open, so it is
    /// shown as the id git records for it and never read as a commit here.
    #[test]
    fn a_submodule_is_shown_as_the_commit_it_records_and_not_read() {
        let repo = Repo::new("gitlink");
        let pinned = ObjectId::from_hex(b"1111111111111111111111111111111111111111").expect("id");
        let moved = ObjectId::from_hex(b"2222222222222222222222222222222222222222").expect("id");
        let first = repo.commit(repo.tree(&[("160000", "vendor", pinned)]), &[], T1, "pin");
        let second = repo.commit(
            repo.tree(&[("160000", "vendor", moved)]),
            &[first],
            T1 + DAY,
            "bump",
        );
        repo.point("refs/heads/main", second);
        assert_eq!(
            repo.text(Query::Show, "HEAD:vendor"),
            format!(
                "vendor is a submodule, at commit {}; read_git does not read the submodule's own \
                 repository.\n",
                moved.to_hex()
            )
        );
        assert!(
            repo.text(Query::Diff, "HEAD~1 HEAD").ends_with(&format!(
                "--- a/vendor\n+++ b/vendor\n@@ -1 +1 @@\n-Subproject commit {}\n+Subproject commit {}\n",
                pinned.to_hex(),
                moved.to_hex()
            ))
        );
        assert_eq!(
            repo.ask(Query::Log, Some("HEAD:vendor"), None)
                .map(|a| a.text),
            Err(Declined::Kind {
                revision: "HEAD:vendor".to_owned(),
                wanted: "commit in this repository"
            })
        );
    }

    fn sha1(bytes: &[u8]) -> ObjectId {
        let mut hasher = gix_hash::hasher(HashKind::Sha1);
        hasher.update(bytes);
        hasher.try_finalize().expect("hashed")
    }

    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;
        for &byte in bytes {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    /// zlib's format with one stored block, which every inflater reads, so the fixture needs
    /// no compressor.
    fn stored(data: &[u8]) -> Vec<u8> {
        let len = u16::try_from(data.len()).expect("one stored block");
        let mut out = vec![0x78, 0x01, 0x01];
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(data);
        let (mut a, mut b) = (1u32, 0u32);
        for &byte in data {
            a = (a + u32::from(byte)) % 65_521;
            b = (b + a) % 65_521;
        }
        out.extend_from_slice(&((b << 16) | a).to_be_bytes());
        out
    }

    fn entry_header(code: u8, size: usize) -> Vec<u8> {
        let mut out = Vec::new();
        let mut byte = (code << 4) | (size & 0x0f) as u8;
        let mut rest = size >> 4;
        while rest > 0 {
            out.push(byte | 0x80);
            byte = (rest & 0x7f) as u8;
            rest >>= 7;
        }
        out.push(byte);
        out
    }

    fn varint(mut n: usize) -> Vec<u8> {
        let mut out = Vec::new();
        loop {
            let byte = (n & 0x7f) as u8;
            n >>= 7;
            if n == 0 {
                out.push(byte);
                return out;
            }
            out.push(byte | 0x80);
        }
    }

    /// Write a version 2 pack of `base`, then `target` stored as an offset delta against it,
    /// then `rest` whole, with its version 2 index beside it.
    fn write_pack(git: &Path, base: &[u8], target: &[u8], rest: &[(Kind, Vec<u8>)]) {
        fn code(kind: Kind) -> u8 {
            match kind {
                Kind::Commit => 1,
                Kind::Tree => 2,
                Kind::Blob => 3,
                Kind::Tag => 4,
            }
        }
        let id = |kind, data: &[u8]| {
            gix_object::compute_hash(HashKind::Sha1, kind, data).expect("hashed")
        };
        let mut pack = b"PACK".to_vec();
        pack.extend_from_slice(&2u32.to_be_bytes());
        pack.extend_from_slice(&(2 + rest.len() as u32).to_be_bytes());
        let mut entries: Vec<(ObjectId, u32, u32)> = Vec::new();
        let mut add = |pack: &mut Vec<u8>, id: ObjectId, raw: Vec<u8>| -> usize {
            let offset = pack.len();
            entries.push((id, offset as u32, crc32(&raw)));
            pack.extend_from_slice(&raw);
            offset
        };

        let mut raw = entry_header(code(Kind::Blob), base.len());
        raw.extend(stored(base));
        let base_at = add(&mut pack, id(Kind::Blob, base), raw);

        assert!(target.starts_with(base) && base.len() < 256 && target.len() - base.len() < 128);
        let mut delta = varint(base.len());
        delta.extend(varint(target.len()));
        delta.extend([0x80 | 0x10, base.len() as u8]);
        delta.push((target.len() - base.len()) as u8);
        delta.extend_from_slice(&target[base.len()..]);
        let mut raw = entry_header(6, delta.len());
        let mut distance = pack.len() - base_at;
        let mut back = vec![(distance & 0x7f) as u8];
        distance >>= 7;
        while distance > 0 {
            distance -= 1;
            back.push(0x80 | (distance & 0x7f) as u8);
            distance >>= 7;
        }
        back.reverse();
        raw.extend(back);
        raw.extend(stored(&delta));
        add(&mut pack, id(Kind::Blob, target), raw);

        for (kind, data) in rest {
            let mut raw = entry_header(code(*kind), data.len());
            raw.extend(stored(data));
            add(&mut pack, id(*kind, data), raw);
        }
        let checksum = sha1(&pack);
        pack.extend_from_slice(checksum.as_bytes());

        entries.sort();
        let mut index = vec![0xff, b't', b'O', b'c', 0, 0, 0, 2];
        for first in 0..=255u8 {
            let below = entries
                .iter()
                .filter(|e| e.0.as_bytes()[0] <= first)
                .count() as u32;
            index.extend_from_slice(&below.to_be_bytes());
        }
        for (id, _, _) in &entries {
            index.extend_from_slice(id.as_bytes());
        }
        for (_, _, crc) in &entries {
            index.extend_from_slice(&crc.to_be_bytes());
        }
        for (_, offset, _) in &entries {
            index.extend_from_slice(&offset.to_be_bytes());
        }
        index.extend_from_slice(checksum.as_bytes());
        let own = sha1(&index);
        index.extend_from_slice(own.as_bytes());

        let dir = git.join("objects/pack");
        std::fs::create_dir_all(&dir).expect("pack directory");
        let name = format!("pack-{}", checksum.to_hex());
        std::fs::write(dir.join(format!("{name}.pack")), pack).expect("pack");
        std::fs::write(dir.join(format!("{name}.idx")), index).expect("index");
    }

    /// Most of a real repository is packed, much of it as deltas, so a reader of loose objects
    /// alone would decline or misread nearly every repository it is pointed at.
    #[test]
    fn objects_in_a_pack_and_stored_as_deltas_read_as_loose_ones_do() {
        let repo = Repo::new("packed");
        let base = b"one\ntwo\nthree\n";
        let target = b"one\ntwo\nthree\nfour\n";
        let notes = gix_object::compute_hash(HashKind::Sha1, Kind::Blob, target).expect("hashed");
        let tree = tree_bytes(&[("100644", "notes", notes)]);
        let tree_id = gix_object::compute_hash(HashKind::Sha1, Kind::Tree, &tree).expect("hashed");
        let commit = commit_bytes(tree_id, &[], T1, "packed");
        let commit_id =
            gix_object::compute_hash(HashKind::Sha1, Kind::Commit, &commit).expect("hashed");
        write_pack(
            &repo.git,
            base,
            target,
            &[(Kind::Tree, tree), (Kind::Commit, commit)],
        );
        repo.point("refs/heads/main", commit_id);

        assert_eq!(
            repo.text(Query::Show, "HEAD:notes"),
            "one\ntwo\nthree\nfour\n"
        );
        let abbreviated = short(commit_id, 7);
        assert_eq!(
            repo.text(Query::Log, &abbreviated),
            format!("{} 2023-11-14 A U Thor packed\n", short(commit_id, 10))
        );
        assert!(
            repo.text(Query::Show, "HEAD")
                .ends_with("@@ -0,0 +1,4 @@\n+one\n+two\n+three\n+four\n")
        );
    }

    /// GIT-15. The staged question has no name a tool argument can spell, so a planner cannot ask
    /// for it, and every name that is spelled still names the question it always did.
    #[test]
    fn the_staged_question_is_not_one_a_tool_can_name() {
        assert_eq!(Query::named("staged"), None);
        assert_eq!(Query::named("cached"), None);
        for name in ["log", "show", "diff", "status", "tags", "search"] {
            assert_eq!(Query::named(name).map(Query::word), Some(name));
        }
    }

    #[cfg(unix)]
    mod status {
        use std::collections::BTreeMap;
        use std::os::unix::fs::MetadataExt;

        use super::*;

        const FILE: u32 = 0o100644;
        const EXECUTABLE: u32 = 0o100755;

        /// One index entry: path, mode, blob, stage, and whether to record the working-tree
        /// file's stat data rather than zeros, which make git and this reader hash the file.
        type Staged<'a> = (&'a str, u32, ObjectId, u8, bool);

        fn write(repo: &Repo, path: &str, text: &str) {
            let path = repo.root.join(path);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
            std::fs::write(path, text).expect("written");
        }

        fn encode_varint(mut value: usize, out: &mut Vec<u8>) {
            let mut bytes = vec![(value & 0x7f) as u8];
            while value >= 0x80 {
                value = (value >> 7) - 1;
                bytes.push(0x80 | (value & 0x7f) as u8);
            }
            bytes.reverse();
            out.extend_from_slice(&bytes);
        }

        fn index_bytes(
            repo: &Repo,
            version: u32,
            entries: &[Staged<'_>],
            extension: &[u8],
        ) -> Vec<u8> {
            let mut sorted = entries.to_vec();
            sorted.sort_by(|a, b| (a.0.as_bytes(), a.3).cmp(&(b.0.as_bytes(), b.3)));
            let mut bytes = b"DIRC".to_vec();
            bytes.extend_from_slice(&version.to_be_bytes());
            bytes.extend_from_slice(&(sorted.len() as u32).to_be_bytes());
            let mut previous: &str = "";
            for (path, mode, id, stage, stat) in &sorted {
                let start = bytes.len();
                let meta = std::fs::symlink_metadata(repo.root.join(path))
                    .ok()
                    .filter(|_| *stat);
                let words: [u32; 10] = match meta {
                    Some(m) => [
                        m.ctime() as u32,
                        m.ctime_nsec() as u32,
                        m.mtime() as u32,
                        m.mtime_nsec() as u32,
                        m.dev() as u32,
                        m.ino() as u32,
                        *mode,
                        m.uid(),
                        m.gid(),
                        m.len() as u32,
                    ],
                    None => [0, 0, 0, 0, 0, 0, *mode, 0, 0, 0],
                };
                for word in words {
                    bytes.extend_from_slice(&word.to_be_bytes());
                }
                bytes.extend_from_slice(id.as_bytes());
                let flags = (u16::from(*stage) << 12) | (path.len().min(0xfff) as u16);
                bytes.extend_from_slice(&flags.to_be_bytes());
                if version == 4 {
                    let common = previous
                        .bytes()
                        .zip(path.bytes())
                        .take_while(|(a, b)| a == b)
                        .count();
                    encode_varint(previous.len() - common, &mut bytes);
                    bytes.extend_from_slice(&path.as_bytes()[common..]);
                    bytes.push(0);
                } else {
                    bytes.extend_from_slice(path.as_bytes());
                    let len = bytes.len() - start;
                    bytes.resize(start + ((len + 8) & !7), 0);
                }
                previous = path;
            }
            bytes.extend_from_slice(extension);
            let mut hasher = gix_hash::hasher(HashKind::Sha1);
            hasher.update(&bytes);
            let checksum = hasher.try_finalize().expect("hashed");
            bytes.extend_from_slice(checksum.as_bytes());
            bytes
        }

        fn index(repo: &Repo, entries: &[Staged<'_>]) {
            std::fs::write(repo.git.join("index"), index_bytes(repo, 2, entries, b""))
                .expect("index");
        }

        /// HEAD at a commit of `files` at the top of the tree, or in one directory below it.
        fn commit(repo: &Repo, files: &[(&str, ObjectId)]) {
            let mut top = Vec::new();
            let mut below: BTreeMap<&str, Vec<(&str, &str, ObjectId)>> = BTreeMap::new();
            for (path, id) in files {
                match path.split_once('/') {
                    Some((dir, name)) => below.entry(dir).or_default().push(("100644", name, *id)),
                    None => top.push(("100644", *path, *id)),
                }
            }
            for (dir, entries) in &below {
                top.push(("40000", dir, repo.tree(entries)));
            }
            let head = repo.commit(repo.tree(&top), &[], T1, "first");
            repo.point("refs/heads/main", head);
        }

        fn status(repo: &Repo, path: Option<&str>) -> Result<Answer, Declined> {
            repo.opened()?
                .answer(&request(Query::Status, None, path), &|_| false)
        }

        fn text(repo: &Repo) -> String {
            status(repo, None).expect("answered").text
        }

        const CLEAN: &str =
            "Nothing to commit: the index matches HEAD and the working tree matches the index.\n";

        #[test]
        fn status_lists_staged_unstaged_and_untracked_as_git_status_short_does() {
            let repo = Repo::new("status-short");
            let one = repo.blob("one\n");
            let two = repo.blob("two\n");
            let three = repo.blob("three\n");
            let four = repo.blob("four\n");
            commit(
                &repo,
                &[
                    ("a.txt", one),
                    ("b.txt", two),
                    ("c.txt", three),
                    ("dir/d.txt", four),
                ],
            );
            let edited = repo.blob("one edited\n");
            let new = repo.blob("new\n");
            write(&repo, "a.txt", "one edited\n");
            write(&repo, "b.txt", "two edited\n");
            write(&repo, "new.txt", "new\n");
            write(&repo, "notes.txt", "mine\n");
            write(&repo, ".gitignore", "build/\n*.log\n");
            write(&repo, "build/out.o", "binary\n");
            write(&repo, "x.log", "log\n");
            write(&repo, "fresh/one.txt", "fresh\n");
            write(&repo, "quiet/only.log", "log\n");
            std::fs::create_dir_all(repo.root.join("dir")).expect("dir");
            index(
                &repo,
                &[
                    ("a.txt", FILE, edited, 0, false),
                    ("b.txt", FILE, two, 0, false),
                    ("dir/d.txt", FILE, four, 0, false),
                    ("new.txt", FILE, new, 0, false),
                ],
            );

            let answer = status(&repo, None).expect("answered");
            assert_eq!(
                answer.text,
                "M  a.txt\n M b.txt\nD  c.txt\n D dir/d.txt\nA  new.txt\n?? .gitignore\n\
                 ?? fresh/\n?? notes.txt\n"
            );
            assert!(!answer.withheld && !answer.cut && !answer.timed_out);
            assert_eq!(
                answer.shown,
                [
                    ".gitignore",
                    "a.txt",
                    "b.txt",
                    "c.txt",
                    "dir/d.txt",
                    "fresh",
                    "new.txt",
                    "notes.txt"
                ]
            );

            let under = status(&repo, Some("dir")).expect("answered");
            assert_eq!(under.text, " D dir/d.txt\n");
        }

        /// A submodule's directory is its own repository's to list, so a status that names every
        /// untracked file names none of the files in it.
        #[test]
        #[expect(clippy::expect_used, reason = "a test fails by panicking")]
        fn status_listing_every_untracked_file_lists_none_in_a_submodule() {
            let repo = Repo::new("status-submodule");
            let one = repo.blob("one\n");
            let pinned =
                ObjectId::from_hex(b"1111111111111111111111111111111111111111").expect("id");
            let tree = repo.tree(&[("100644", "f.txt", one), ("160000", "vendor", pinned)]);
            repo.point("refs/heads/main", repo.commit(tree, &[], T1, "first"));
            write(&repo, "f.txt", "one\n");
            write(&repo, "vendor/.git", "gitdir: ../.git/modules/vendor\n");
            write(&repo, "vendor/lib.rs", "pub fn f() {}\n");
            write(&repo, "new.txt", "new\n");
            index(
                &repo,
                &[
                    ("f.txt", FILE, one, 0, false),
                    ("vendor", 0o160000, pinned, 0, false),
                ],
            );

            let mut asked = request(Query::Status, None, None);
            asked.every_untracked = true;
            let answer = repo
                .opened()
                .expect("opened")
                .answer(&asked, &|_| false)
                .expect("answered");
            let untracked: Vec<&str> = answer
                .text
                .lines()
                .filter(|line| line.starts_with("??"))
                .collect();
            assert_eq!(untracked, ["?? new.txt"], "{}", answer.text);
        }

        /// What each question means is fixed by this reader. A configuration is part of the tree being
        /// read, so the programs it names are never run (`core.fsmonitor` on a status, a diff driver's
        /// `command` and `textconv` and a filter on a diff, `gpg.program` on a log that shows
        /// signatures), no question's answer depends on a key in it, and no remote's URL or name is
        /// part of one. The history ends in a signed commit with a remote-tracking ref beside it, and
        /// the index holds a file with stale stat data that an attribute names a filter for, so each
        /// of those keys has something to act on, in a status and a staged diff as in the rest.
        #[cfg(unix)]
        #[test]
        fn a_configuration_naming_programs_and_remotes_changes_no_answer_and_runs_nothing() {
            use std::os::unix::fs::PermissionsExt;
            const REMOTE: &str = "https://example.com/THE-REMOTE-URL.git";
            let h = history("programs");
            let readme = h.repo.blob("hello\nworld\nagain\n");
            let tree = h
                .repo
                .tree(&[("100644", "README", readme), ("40000", "src", h.src)]);
            let when = T1 + 3 * DAY;
            let signed = h.repo.object(
                Kind::Commit,
                format!(
                    "tree {}\nparent {}\nauthor A U Thor <author@example.com> {when} +0000\n\
                     committer C O Mitter <committer@example.com> {when} +0000\n\
                     gpgsig -----BEGIN PGP SIGNATURE-----\n \n c2lnbmVk\n -----END PGP SIGNATURE-----\n\
                     \nsigned\n",
                    tree.to_hex(),
                    h.third.to_hex(),
                )
                .as_bytes(),
            );
            h.repo.point("refs/heads/main", signed);
            h.repo.point("refs/remotes/origin/main", h.third);
            let marker = h.repo.root.join("ran");
            let program = h.repo.git.join("hooks/program");
            h.repo.put(
                "hooks/program",
                &format!("#!/bin/sh\ntouch '{}'\n", marker.display()),
            );
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
                .expect("runnable");
            std::fs::write(
                h.repo.root.join(".gitattributes"),
                "README diff=x filter=x\n",
            )
            .expect("attributes");
            std::fs::write(h.repo.root.join("README"), "hello\nworld\nagain\n")
                .expect("working copy");
            index(&h.repo, &[("README", FILE, readme, 0, false)]);
            let program = program.display();
            let plain = "[core]\n\trepositoryformatversion = 0\n";
            let naming = format!(
                "{plain}\tfsmonitor = {program}\n\
                 [log]\n\tshowSignature = true\n\
                 [gpg]\n\tprogram = {program}\n\
                 [diff \"x\"]\n\tcommand = {program}\n\ttextconv = {program}\n\
                 [filter \"x\"]\n\tclean = {program}\n\tsmudge = {program}\n\tprocess = {program}\n\
                 [remote \"origin\"]\n\turl = {REMOTE}\n\tpushurl = {REMOTE}\n\
                 \tfetch = +refs/heads/*:refs/remotes/origin/*\n\
                 [branch \"main\"]\n\tremote = origin\n\tmerge = refs/heads/main\n"
            );
            let asked = |config: &str| {
                h.repo.put("config", config);
                let queries = [
                    (Query::Log, None, None),
                    (Query::Show, Some("HEAD"), None),
                    (Query::Show, Some("HEAD:README"), None),
                    (Query::Diff, Some("HEAD~1 HEAD"), None),
                    (Query::Tags, None, None),
                    (Query::Status, None, None),
                    (Query::Staged, None, None),
                ];
                let mut answers: Vec<String> = queries
                    .iter()
                    .map(|&(query, revision, path)| {
                        h.repo
                            .ask(query, revision, path)
                            .unwrap_or_else(|declined| {
                                panic!("{query:?} was declined: {declined:?}")
                            })
                            .text
                    })
                    .collect();
                let pattern = compiled("again");
                let mut search = request(Query::Search, None, None);
                search.pattern = Some(&pattern);
                answers.push(
                    h.repo
                        .opened()
                        .expect("opened")
                        .answer(&search, &|_| false)
                        .expect("searched")
                        .text,
                );
                answers
            };

            let naming_programs = asked(&naming);
            assert!(
                !marker.exists(),
                "a program the repository's configuration names was run"
            );
            assert!(
                naming_programs
                    .iter()
                    .all(|text| !text.contains(REMOTE) && !text.contains("origin")),
                "a remote reached an answer: {naming_programs:?}"
            );
            assert!(
                naming_programs[0].contains("signed") && naming_programs[3].contains("+again\n"),
                "the signed commit was not read as this reader reads it: {naming_programs:?}"
            );
            assert_eq!(naming_programs, asked(plain));
        }

        fn staged(repo: &Repo, path: Option<&str>, withheld: &dyn Fn(&str) -> bool) -> Answer {
            repo.opened()
                .expect("opened")
                .answer(&request(Query::Staged, None, path), withheld)
                .expect("answered")
        }

        /// GIT-15. The staged question prints the index against HEAD, and nothing a working-tree
        /// edit changed.
        #[test]
        fn staged_prints_the_index_against_head_and_not_the_working_tree() {
            let repo = Repo::new("staged-diff");
            let old = repo.blob("one\ntwo\n");
            let gone = repo.blob("gone\n");
            let same = repo.blob("same\n");
            commit(
                &repo,
                &[("a.txt", old), ("gone.txt", gone), ("same.txt", same)],
            );
            let edited = repo.blob("one\nTWO\n");
            let added = repo.blob("new\n");
            // The working tree holds a later edit than the one staged.
            write(&repo, "a.txt", "one\nTWO\nand more\n");
            write(&repo, "same.txt", "same, edited and not staged\n");
            write(&repo, "new.txt", "new\n");
            index(
                &repo,
                &[
                    ("a.txt", FILE, edited, 0, false),
                    ("new.txt", FILE, added, 0, false),
                    ("same.txt", FILE, same, 0, false),
                ],
            );
            let answer = staged(&repo, None, &|_| false);
            let short = |id: ObjectId| id.to_hex_with_len(7).to_string();
            assert_eq!(
                answer.text,
                format!(
                    "diff --git a/a.txt b/a.txt\nindex {}..{} 100644\n--- a/a.txt\n+++ b/a.txt\n\
                     @@ -1,2 +1,2 @@\n one\n-two\n+TWO\n\
                     diff --git a/gone.txt b/gone.txt\ndeleted file mode 100644\nindex {}..0000000\n\
                     --- a/gone.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-gone\n\
                     diff --git a/new.txt b/new.txt\nnew file mode 100644\nindex 0000000..{}\n\
                     --- /dev/null\n+++ b/new.txt\n@@ -0,0 +1 @@\n+new\n",
                    short(old),
                    short(edited),
                    short(gone),
                    short(added)
                )
            );
            assert_eq!(answer.shown, ["a.txt", "gone.txt", "new.txt"]);

            let one = staged(&repo, Some("new.txt"), &|_| false);
            assert_eq!(one.shown, ["new.txt"]);
        }

        #[test]
        fn staged_says_so_when_the_index_matches_head() {
            let repo = Repo::new("staged-nothing");
            let one = repo.blob("one\n");
            commit(&repo, &[("a.txt", one)]);
            index(&repo, &[("a.txt", FILE, one, 0, false)]);
            write(&repo, "a.txt", "edited and not staged\n");
            assert_eq!(
                staged(&repo, None, &|_| false).text,
                "(nothing is staged)\n"
            );
        }

        #[test]
        fn staged_leaves_out_a_withheld_path_and_says_so() {
            let repo = Repo::new("staged-withheld");
            let old = repo.blob("old\n");
            let kept = repo.blob("kept\n");
            commit(&repo, &[("secret.txt", old), ("open.txt", old)]);
            let changed = repo.blob("changed\n");
            index(
                &repo,
                &[
                    ("open.txt", FILE, kept, 0, false),
                    ("secret.txt", FILE, changed, 0, false),
                ],
            );
            let answer = staged(&repo, None, &|path| path == "secret.txt");
            assert!(answer.withheld);
            assert_eq!(answer.shown, ["open.txt"]);
            assert!(!answer.text.contains("changed"), "{}", answer.text);
        }

        /// PATH-003. A staged path that is not UTF-8 cannot be matched against a rule, so it is
        /// withheld, and its lossy lookalike is an ordinary path that is shown.
        #[test]
        fn staged_withholds_a_path_that_is_not_utf8_and_shows_its_lookalike() {
            let repo = Repo::new("staged-not-utf8");
            let old = repo.blob("old\n");
            commit(&repo, &[("keep.txt", old)]);
            let bad = repo.blob("bad\n");
            let lookalike = repo.blob("lookalike\n");
            // The index writer takes &str, so the one byte that is not UTF-8 goes in afterwards,
            // and the checksum over the entries is taken again.
            let mut bytes = index_bytes(
                &repo,
                2,
                &[
                    ("keep.txt", FILE, old, 0, false),
                    ("tool-\u{7f}", FILE, bad, 0, false),
                    ("tool-\u{FFFD}", FILE, lookalike, 0, false),
                ],
                b"",
            );
            let at = bytes
                .windows(6)
                .position(|w| w == b"tool-\x7f")
                .expect("placeholder");
            bytes[at + 5] = 0xff;
            let body = bytes.len() - 20;
            let mut hasher = gix_hash::hasher(HashKind::Sha1);
            hasher.update(&bytes[..body]);
            let checksum = hasher.try_finalize().expect("hashed");
            bytes.truncate(body);
            bytes.extend_from_slice(checksum.as_bytes());
            std::fs::write(repo.git.join("index"), bytes).expect("index");

            let answer = staged(&repo, None, &|_| false);
            assert!(answer.withheld);
            assert_eq!(answer.shown, ["tool-\u{FFFD}"]);
            assert!(answer.text.contains("lookalike"), "{}", answer.text);
            assert!(!answer.text.contains("bad"), "{}", answer.text);
        }

        #[test]
        fn staged_names_a_conflicted_path_and_prints_no_hunks_for_it() {
            let repo = Repo::new("staged-conflict");
            let base = repo.blob("base\n");
            let ours = repo.blob("ours\n");
            let theirs = repo.blob("theirs\n");
            commit(&repo, &[("both.txt", base)]);
            index(
                &repo,
                &[
                    ("both.txt", FILE, base, 1, false),
                    ("both.txt", FILE, ours, 2, false),
                    ("both.txt", FILE, theirs, 3, false),
                ],
            );
            let answer = staged(&repo, None, &|_| false);
            assert_eq!(answer.text, "* Unmerged path both.txt\n");
            assert!(answer.shown.is_empty());
        }

        #[test]
        fn a_clean_tree_says_so_and_a_version_four_index_reads_the_same() {
            let repo = Repo::new("status-clean");
            let one = repo.blob("one\n");
            let two = repo.blob("two\n");
            commit(&repo, &[("src/lib.rs", one), ("src/main.rs", two)]);
            write(&repo, "src/lib.rs", "one\n");
            write(&repo, "src/main.rs", "two\n");
            let entries = [
                ("src/lib.rs", FILE, one, 0, false),
                ("src/main.rs", FILE, two, 0, false),
            ];
            index(&repo, &entries);
            assert_eq!(text(&repo), CLEAN);
            std::fs::write(repo.git.join("index"), index_bytes(&repo, 4, &entries, b""))
                .expect("index");
            assert_eq!(text(&repo), CLEAN);
            write(&repo, "src/main.rs", "two!\n");
            assert_eq!(text(&repo), " M src/main.rs\n");
        }

        /// Stat data that matches is trusted, as git trusts it, unless the file may have changed
        /// in the same moment the index was written.
        #[test]
        fn matching_stat_data_is_trusted_unless_the_index_is_as_new_as_the_file() {
            let repo = Repo::new("status-stat");
            let old = repo.blob("aaaa\n");
            commit(&repo, &[("f.txt", old)]);
            write(&repo, "f.txt", "bbbb\n");
            index(&repo, &[("f.txt", FILE, old, 0, true)]);
            let file_time = std::fs::metadata(repo.root.join("f.txt"))
                .and_then(|m| m.modified())
                .expect("mtime");
            let set = |when: std::time::SystemTime| {
                std::fs::File::options()
                    .write(true)
                    .open(repo.git.join("index"))
                    .and_then(|f| f.set_modified(when))
                    .expect("index time");
            };
            set(file_time + Duration::from_secs(10));
            assert_eq!(text(&repo), CLEAN);
            set(file_time);
            assert_eq!(text(&repo), " M f.txt\n");
        }

        #[test]
        fn a_merge_conflict_is_coded_by_the_stages_the_index_holds() {
            let repo = Repo::new("status-conflict");
            let base = repo.blob("base\n");
            let ours = repo.blob("ours\n");
            let theirs = repo.blob("theirs\n");
            commit(
                &repo,
                &[
                    ("both.txt", base),
                    ("deleted.txt", base),
                    ("gone.txt", base),
                    ("left.txt", base),
                ],
            );
            write(&repo, "both.txt", "<<<<<<<\n");
            write(&repo, "added.txt", "<<<<<<<\n");
            index(
                &repo,
                &[
                    ("added.txt", FILE, ours, 2, false),
                    ("added.txt", FILE, theirs, 3, false),
                    ("both.txt", FILE, base, 1, false),
                    ("both.txt", FILE, ours, 2, false),
                    ("both.txt", FILE, theirs, 3, false),
                    ("deleted.txt", FILE, base, 1, false),
                    ("gone.txt", FILE, base, 1, false),
                    ("gone.txt", FILE, ours, 2, false),
                    ("left.txt", FILE, base, 1, false),
                    ("left.txt", FILE, theirs, 3, false),
                    ("ours.txt", FILE, ours, 2, false),
                    ("theirs.txt", FILE, theirs, 3, false),
                ],
            );
            assert_eq!(
                text(&repo),
                "AA added.txt\nUU both.txt\nDD deleted.txt\nUD gone.txt\nDU left.txt\n\
                 AU ours.txt\nUA theirs.txt\n"
            );
        }

        #[test]
        fn a_file_an_attribute_converts_is_not_compared() {
            let repo = Repo::new("status-attributes");
            let text_blob = repo.blob("line\n");
            let attributes = repo.blob("*.txt text=auto\n*.bin -text\n");
            commit(
                &repo,
                &[
                    (".gitattributes", attributes),
                    ("a.txt", text_blob),
                    ("b.bin", text_blob),
                ],
            );
            write(&repo, ".gitattributes", "*.txt text=auto\n*.bin -text\n");
            write(&repo, "a.txt", "LINE\n");
            write(&repo, "b.bin", "LINE\n");
            index(
                &repo,
                &[
                    (".gitattributes", FILE, attributes, 0, false),
                    ("a.txt", FILE, text_blob, 0, false),
                    ("b.bin", FILE, text_blob, 0, false),
                ],
            );
            let answer = status(&repo, None).expect("answered");
            assert!(
                answer.text.starts_with(" M b.bin\nNot compared, "),
                "{}",
                answer.text
            );
            assert!(answer.text.ends_with("\n   a.txt\n"), "{}", answer.text);

            std::fs::remove_file(repo.root.join(".gitattributes")).expect("removed");
            write(&repo, ".git/info/attributes", "# nothing here\n");
            let answer = text(&repo);
            assert!(
                answer.ends_with("\n   a.txt\n"),
                "the index's copy was not read: {answer}"
            );

            repo.put("config", "[core]\n\tautocrlf = true\n");
            write(&repo, ".gitattributes", "");
            let answer = text(&repo);
            assert!(
                answer.contains("\n   b.bin\n"),
                "core.autocrlf was not read: {answer}"
            );
        }

        /// TOOL-6. The heading over the files git status would convert points at `run` only where
        /// the turn's list holds it. The control is the full list, whose line is the one written
        /// before the list was consulted. The regression it rejects is a heading that names `run`
        /// whatever the turn was offered.
        #[test]
        fn the_not_compared_heading_names_run_only_where_the_turn_holds_it() {
            let repo = Repo::new("status-attributes-beside");
            let text_blob = repo.blob("line\n");
            let attributes = repo.blob("*.txt text=auto\n");
            commit(
                &repo,
                &[(".gitattributes", attributes), ("a.txt", text_blob)],
            );
            write(&repo, ".gitattributes", "*.txt text=auto\n");
            write(&repo, "a.txt", "LINE\n");
            index(
                &repo,
                &[
                    (".gitattributes", FILE, attributes, 0, false),
                    ("a.txt", FILE, text_blob, 0, false),
                ],
            );
            let said = |run| {
                let mut asked = request(Query::Status, None, None);
                asked.beside = match run {
                    true => crate::tools::Beside::every(),
                    false => crate::tools::Beside::every().without(crate::tools::Named::Run),
                };
                repo.opened()
                    .expect("opened")
                    .answer(&asked, &|_| false)
                    .expect("answered")
                    .text
            };
            let with = said(true);
            assert!(
                with.contains("changed while being read; use run with git status for these:\n"),
                "{with}"
            );
            let without = said(false);
            assert!(
                without.contains("changed while being read:\n   a.txt\n"),
                "{without}"
            );
            assert!(!without.contains("run"), "{without}");
        }

        #[test]
        fn a_withheld_path_is_neither_read_nor_listed() {
            let repo = Repo::new("status-withheld");
            let one = repo.blob("one\n");
            commit(&repo, &[("private/key", one), ("public.txt", one)]);
            write(&repo, "private/key", "changed\n");
            write(&repo, "public.txt", "changed\n");
            write(&repo, "secret.txt", "untracked\n");
            index(
                &repo,
                &[
                    ("private/key", FILE, one, 0, false),
                    ("public.txt", FILE, one, 0, false),
                ],
            );
            let answer = repo
                .opened()
                .expect("opened")
                .answer(&request(Query::Status, None, None), &|path| {
                    path.starts_with("private") || path == "secret.txt"
                })
                .expect("answered");
            assert_eq!(answer.text, " M public.txt\n");
            assert!(answer.withheld);
        }

        #[test]
        fn a_link_above_a_tracked_file_is_not_followed() {
            let repo = Repo::new("status-link");
            let one = repo.blob("one\n");
            commit(&repo, &[("dir/f.txt", one)]);
            let outside = crate::testutil::scratch_dir(&format!(
                "bravebot-git-status-outside-{}",
                std::process::id()
            ));
            std::fs::create_dir_all(&outside).expect("outside");
            std::fs::write(outside.join("f.txt"), "one\n").expect("outside file");
            std::os::unix::fs::symlink(&outside, repo.root.join("dir")).expect("link");
            index(&repo, &[("dir/f.txt", FILE, one, 0, false)]);
            let answer = text(&repo);
            let _ = std::fs::remove_dir_all(&outside);
            assert_eq!(answer, " D dir/f.txt\n?? dir\n");
        }

        #[test]
        fn an_untracked_directory_is_one_line_and_one_of_only_ignored_files_is_none() {
            let repo = Repo::new("status-untracked");
            let one = repo.blob("one\n");
            commit(&repo, &[("kept.txt", one)]);
            write(&repo, "kept.txt", "one\n");
            write(&repo, ".git/info/exclude", "*.tmp\n");
            write(&repo, "scratch/a.tmp", "x\n");
            write(&repo, "scratch/deeper/b.tmp", "x\n");
            write(&repo, "notes/a.md", "x\n");
            write(&repo, "notes/.gitignore", "*\n!keep.md\n");
            write(&repo, "notes/keep.md", "x\n");
            write(&repo, "vendor/lib/.git/HEAD", "ref: refs/heads/main\n");
            index(&repo, &[("kept.txt", FILE, one, 0, false)]);
            assert_eq!(text(&repo), "?? notes/\n?? vendor/\n");
        }

        /// GIT-8. A tracked directory the status walk listed as a directory, replaced with a link to a
        /// directory outside before the walk lists it, is declined as a link, and no name from
        /// outside is listed. Rejects a listing of the joined path by name, which follows the link
        /// and prints `?? dir/secret.txt` from outside.
        #[test]
        #[expect(clippy::expect_used, reason = "a test fails by panicking")]
        fn a_directory_swapped_for_a_link_before_the_status_lists_it_is_declined() {
            let repo = Repo::new("status-list-swap");
            let outside = repo.root.with_file_name("status-list-swap-outside");
            std::fs::remove_dir_all(&outside).ok();
            std::fs::create_dir_all(&outside).expect("outside");
            std::fs::write(outside.join("secret.txt"), "outside\n").expect("outside file");
            let four = repo.blob("four\n");
            commit(&repo, &[("dir/d.txt", four)]);
            write(&repo, "dir/d.txt", "four\n");
            index(&repo, &[("dir/d.txt", FILE, four, 0, false)]);
            assert_eq!(text(&repo), CLEAN);

            let root = repo.root.clone();
            let target = outside.clone();
            let swapped = std::cell::Cell::new(false);
            let _held = crate::git::status::hold_listings(move |dir| {
                if dir == "dir" && !swapped.replace(true) {
                    std::fs::rename(root.join("dir"), root.join("dir.moved")).expect("moved");
                    std::os::unix::fs::symlink(&target, root.join("dir")).expect("link");
                }
            });
            let answer = status(&repo, None).map(|answer| answer.text);
            std::fs::remove_dir_all(&outside).ok();
            assert_eq!(answer, Err(Declined::Linked));
        }

        #[test]
        fn a_changed_executable_bit_is_a_change() {
            use std::os::unix::fs::PermissionsExt;
            let repo = Repo::new("status-mode");
            let one = repo.blob("one\n");
            commit(&repo, &[("run.sh", one)]);
            write(&repo, "run.sh", "one\n");
            index(&repo, &[("run.sh", FILE, one, 0, false)]);
            assert_eq!(text(&repo), CLEAN);
            std::fs::set_permissions(
                repo.root.join("run.sh"),
                std::fs::Permissions::from_mode(0o755),
            )
            .expect("chmod");
            assert_eq!(text(&repo), " M run.sh\n");
            index(&repo, &[("run.sh", EXECUTABLE, one, 0, false)]);
            assert_eq!(text(&repo), "M  run.sh\n");
            repo.put("config", "[core]\n\tfilemode = false\n");
            index(&repo, &[("run.sh", FILE, one, 0, false)]);
            assert_eq!(text(&repo), CLEAN);
        }

        #[test]
        fn a_layout_status_cannot_read_as_git_would_is_declined() {
            let repo = Repo::new("status-declined");
            let one = repo.blob("one\n");
            commit(&repo, &[("a.txt", one)]);
            write(&repo, "a.txt", "one\n");
            let entry = [("a.txt", FILE, one, 0, false)];

            assert_eq!(
                repo.opened()
                    .expect("opened")
                    .answer(&request(Query::Status, Some("HEAD"), None), &|_| false)
                    .err(),
                Some(Declined::StatusTakesNoRevision)
            );

            let mut split = b"link".to_vec();
            split.extend_from_slice(&20u32.to_be_bytes());
            split.extend_from_slice(&[0; 20]);
            std::fs::write(
                repo.git.join("index"),
                index_bytes(&repo, 2, &entry, &split),
            )
            .expect("index");
            assert_eq!(status(&repo, None).err(), Some(Declined::SplitIndex));
            let mut sparse = b"sdir".to_vec();
            sparse.extend_from_slice(&0u32.to_be_bytes());
            std::fs::write(
                repo.git.join("index"),
                index_bytes(&repo, 2, &entry, &sparse),
            )
            .expect("index");
            assert_eq!(status(&repo, None).err(), Some(Declined::SparseIndex));
            let mut unknown = b"zzzz".to_vec();
            unknown.extend_from_slice(&0u32.to_be_bytes());
            std::fs::write(
                repo.git.join("index"),
                index_bytes(&repo, 2, &entry, &unknown),
            )
            .expect("index");
            assert_eq!(status(&repo, None).err(), Some(Declined::Format));

            index(&repo, &[("../outside", FILE, one, 0, false)]);
            assert_eq!(status(&repo, None).err(), Some(Declined::Unreadable));
            index(&repo, &[(".git/config", FILE, one, 0, false)]);
            assert_eq!(status(&repo, None).err(), Some(Declined::Unreadable));
            let mut damaged = index_bytes(&repo, 2, &entry, b"");
            let last = damaged.len() - 1;
            damaged[last] ^= 1;
            std::fs::write(repo.git.join("index"), damaged).expect("index");
            assert_eq!(status(&repo, None).err(), Some(Declined::Unreadable));

            index(&repo, &entry);
            for (config, declined) in [
                ("[core]\n\tbare = true\n", Declined::Bare),
                (
                    "[core]\n\texcludesFile = /tmp/ignore\n",
                    Declined::Elsewhere,
                ),
                (
                    "[core]\n\tattributesFile = /tmp/attributes\n",
                    Declined::Elsewhere,
                ),
                ("[attr]\n\ttree = HEAD\n", Declined::Elsewhere),
            ] {
                repo.put("config", config);
                assert_eq!(status(&repo, None).err(), Some(declined), "{config}");
            }
            repo.put("config", "[core]\n\tbare = false\n");
            assert_eq!(text(&repo), CLEAN);
        }

        #[test]
        fn status_surveys_the_index_and_the_info_files_it_reads() {
            let repo = Repo::new("status-survey");
            repo.put("index", "");
            repo.put("info/exclude", "");
            repo.put("info/attributes", "");
            let files = |query| {
                relative(
                    &repo.git,
                    &survey(&repo.git, query, later()).expect("surveyed"),
                )
            };
            for name in ["index", "info/exclude", "info/attributes"] {
                assert!(files(Query::Status).iter().any(|f| f == name), "{name}");
                assert!(!files(Query::Log).iter().any(|f| f == name), "{name}");
            }
        }

        #[test]
        fn a_path_with_a_space_is_quoted_as_git_quotes_it() {
            let repo = Repo::new("status-quoted");
            commit(&repo, &[]);
            write(&repo, "a b.txt", "x\n");
            index(&repo, &[]);
            assert_eq!(text(&repo), "?? \"a b.txt\"\n");
        }

        #[test]
        fn paths_are_quoted_and_filtered_as_git_quotes_and_filters_them() {
            let repo = Repo::new("status-quoting");
            let one = repo.blob("one\n");
            commit(&repo, &[("f", one)]);
            write(&repo, "na\u{ef}ve.txt", "x\n");
            write(&repo, "bel\u{7}", "x\n");
            std::fs::create_dir_all(repo.root.join("empty/.git")).expect("empty .git");
            let other = Repo::new("status-quoting-linked");
            std::fs::create_dir_all(repo.root.join("linked")).expect("linked");
            std::os::unix::fs::symlink(&other.git, repo.root.join("linked/.git")).expect("link");
            index(&repo, &[]);
            assert_eq!(
                text(&repo),
                "D  f\n?? \"bel\\a\"\n?? linked/\n?? \"na\\303\\257ve.txt\"\n"
            );
            assert_eq!(status(&repo, Some("f/sub")).expect("answered").text, CLEAN);
            repo.put("config", "[core]\n\tquotePath = false\n");
            assert_eq!(
                text(&repo),
                "D  f\n?? \"bel\\a\"\n?? linked/\n?? na\u{ef}ve.txt\n"
            );
        }

        /// A directory whose `.git` is a file is a repository of its own, as a worktree or a
        /// submodule checkout is, so it is one line however many files it holds. A name holding a
        /// quote or a backslash is quoted with each escaped, since printing either raw makes the
        /// line ambiguous.
        #[test]
        fn a_git_file_makes_a_nested_repository_and_a_quote_or_backslash_is_escaped() {
            let repo = Repo::new("status-git-file");
            commit(&repo, &[]);
            let other = Repo::new("status-git-file-target");
            write(
                &repo,
                "nested/.git",
                &format!("gitdir: {}\n", other.git.display()),
            );
            write(&repo, "nested/inside.txt", "x\n");
            write(&repo, "nested/also.txt", "x\n");
            // Listing every file would show a directory that is not a repository file by file, so
            // this is what tells one from the other.
            repo.put("config", "[status]\n\tshowUntrackedFiles = all\n");
            write(&repo, "q\"x.txt", "x\n");
            write(&repo, "b\\s.txt", "x\n");
            index(&repo, &[]);
            assert_eq!(
                text(&repo),
                "?? \"b\\\\s.txt\"\n?? nested/\n?? \"q\\\"x.txt\"\n"
            );
        }

        /// A v3 index of one entry `git add -N` wrote.
        fn intent_to_add(repo: &Repo, path: &str) {
            let mut bytes = b"DIRC".to_vec();
            bytes.extend_from_slice(&3u32.to_be_bytes());
            bytes.extend_from_slice(&1u32.to_be_bytes());
            let start = bytes.len();
            for word in [0, 0, 0, 0, 0, 0, FILE, 0, 0, 0] {
                bytes.extend_from_slice(&word.to_be_bytes());
            }
            bytes.extend_from_slice(ObjectId::empty_blob(HashKind::Sha1).as_bytes());
            bytes.extend_from_slice(&(0x4000u16 | path.len() as u16).to_be_bytes());
            bytes.extend_from_slice(&0x2000u16.to_be_bytes());
            bytes.extend_from_slice(path.as_bytes());
            let len = bytes.len() - start;
            bytes.resize(start + ((len + 8) & !7), 0);
            let mut hasher = gix_hash::hasher(HashKind::Sha1);
            hasher.update(&bytes);
            let checksum = hasher.try_finalize().expect("hashed");
            bytes.extend_from_slice(checksum.as_bytes());
            std::fs::write(repo.git.join("index"), bytes).expect("index");
        }

        #[test]
        fn an_intent_to_add_entry_whose_file_is_gone_is_a_deletion() {
            let repo = Repo::new("status-intent");
            commit(&repo, &[]);
            write(&repo, "ita.txt", "x\n");
            intent_to_add(&repo, "ita.txt");
            assert_eq!(text(&repo), " A ita.txt\n");
            std::fs::remove_file(repo.root.join("ita.txt")).expect("removed");
            assert_eq!(text(&repo), " D ita.txt\n");
            write(&repo, "ita.txt/in", "y\n");
            assert_eq!(text(&repo), " D ita.txt\n");
        }

        #[test]
        fn a_replaced_submodule_a_smudged_entry_and_a_socket_read_as_git_reads_them() {
            let repo = Repo::new("status-kinds");
            let one = repo.blob("one\n");
            commit(&repo, &[("f.txt", one)]);
            write(&repo, "f.txt", "");
            write(&repo, "mod", "a file where a submodule was\n");
            let listener = crate::testutil::socket_standing_at(&repo.root.join("sock"));
            index(
                &repo,
                &[
                    ("f.txt", FILE, one, 0, true),
                    ("mod", 0o160000, one, 0, false),
                ],
            );
            let file_time = std::fs::metadata(repo.root.join("f.txt"))
                .and_then(|m| m.modified())
                .expect("mtime");
            std::fs::File::options()
                .write(true)
                .open(repo.git.join("index"))
                .and_then(|f| f.set_modified(file_time + Duration::from_secs(10)))
                .expect("index time");
            let answer = text(&repo);
            drop(listener);
            assert_eq!(answer, " M f.txt\nAT mod\n");
        }

        #[test]
        fn status_show_untracked_files_is_read_from_the_config() {
            let repo = Repo::new("status-untracked-mode");
            let one = repo.blob("one\n");
            commit(&repo, &[("dir/kept.txt", one)]);
            write(&repo, "dir/kept.txt", "two\n");
            write(&repo, "dir/new.txt", "x\n");
            write(&repo, "fresh/a.txt", "x\n");
            write(&repo, "fresh/deeper/b.txt", "x\n");
            index(&repo, &[("dir/kept.txt", FILE, one, 0, false)]);
            assert_eq!(text(&repo), " M dir/kept.txt\n?? dir/new.txt\n?? fresh/\n");
            repo.put("config", "[status]\n\tshowUntrackedFiles = no\n");
            assert_eq!(text(&repo), " M dir/kept.txt\n");
            repo.put("config", "[status]\n\tshowUntrackedFiles = all\n");
            assert_eq!(
                text(&repo),
                " M dir/kept.txt\n?? dir/new.txt\n?? fresh/a.txt\n?? fresh/deeper/b.txt\n"
            );
        }

        #[test]
        fn a_withheld_attributes_or_ignore_file_is_not_guessed_at() {
            let repo = Repo::new("status-withheld-rules");
            let one = repo.blob("one\n");
            commit(&repo, &[("a.txt", one), ("sub/b.txt", one)]);
            write(&repo, "sub/.gitattributes", "*.txt text\n");
            write(&repo, "sub/.gitignore", "*.o\n");
            write(&repo, "a.txt", "two\n");
            write(&repo, "sub/b.txt", "one\n");
            write(&repo, "sub/out.o", "x\n");
            write(&repo, "top.o", "x\n");
            write(&repo, "fresh/.gitignore", "*\n");
            index(
                &repo,
                &[
                    ("a.txt", FILE, one, 0, false),
                    ("sub/b.txt", FILE, one, 0, false),
                ],
            );
            let answer = repo
                .opened()
                .expect("opened")
                .answer(&request(Query::Status, None, None), &|path| {
                    path.starts_with("sub/.git") || path == "fresh/.gitignore"
                })
                .expect("answered");
            assert!(answer.withheld);
            assert!(
                answer
                    .text
                    .starts_with(" M a.txt\n?? fresh/\n?? top.o\nNot compared, ")
                    && answer.text.ends_with(":\n   sub/b.txt\n"),
                "{}",
                answer.text
            );
        }

        #[test]
        fn a_withheld_rule_counts_only_where_a_file_it_withholds_is_read() {
            let repo = Repo::new("status-withheld-absent");
            let one = repo.blob("one\n");
            commit(&repo, &[("a.txt", one), ("b.txt", one)]);
            write(&repo, "a.txt", "one\n");
            write(&repo, "b.txt", "one\n");
            write(&repo, ".gitignore", "*.o\n");
            write(&repo, "secret.txt", "x\n");
            index(
                &repo,
                &[
                    ("a.txt", FILE, one, 0, false),
                    ("b.txt", FILE, one, 0, false),
                ],
            );
            repo.put("config", "[status]\n\tshowUntrackedFiles = no\n");
            let ask = |withheld: &dyn Fn(&str) -> bool| {
                repo.opened()
                    .expect("opened")
                    .answer(&request(Query::Status, None, None), withheld)
                    .expect("answered")
            };
            let rules =
                |path: &str| path.ends_with(".gitignore") || path.ends_with(".gitattributes");
            let answer = ask(&|path| rules(path) || path == "secret.txt");
            assert!(!answer.withheld);
            assert_eq!(answer.text, CLEAN);
            let answer = ask(&|path| rules(path) || path == "b.txt");
            assert!(answer.withheld);
            assert_eq!(
                answer.text,
                "Nothing to commit among the paths this answer could read.\n"
            );
        }
    }

    mod checkouts {
        use super::*;
        use crate::git::checkout::{
            Bound, Conversion, Made, Name, Refused, Settings, check_name, conversion, make,
        };
        use crate::git::status::{Stat, parse_index};

        fn target(repo: &Repo) -> PathBuf {
            repo.root.join("checkout")
        }

        fn admin(repo: &Repo) -> PathBuf {
            repo.git.join("worktrees").join("c1")
        }

        fn made_by(
            repo: &Repo,
            withheld: &dyn Fn(&str) -> bool,
            trusted: &dyn Fn(&str) -> bool,
            bound: Bound,
        ) -> Result<Made, Refused> {
            survey(&repo.git, Query::Status, later())?;
            make(&repo.git, &target(repo), "c1", withheld, trusted, bound)
        }

        fn made_with(
            repo: &Repo,
            withheld: &dyn Fn(&str) -> bool,
            bound: Bound,
        ) -> Result<Made, Refused> {
            made_by(repo, withheld, &|_| true, bound)
        }

        fn made(repo: &Repo) -> Result<Made, Refused> {
            made_with(repo, &|_| false, Bound::FIXED)
        }

        /// `entries` as HEAD's tree on `main`.
        fn committed(repo: &Repo, entries: &[(&str, &str, ObjectId)]) -> ObjectId {
            let commit = repo.commit(repo.tree(entries), &[], T1, "first");
            repo.point("refs/heads/main", commit);
            commit
        }

        fn nothing_written(repo: &Repo, refused: &Refused) {
            assert!(
                !target(repo).exists(),
                "a checkout refused with {refused:?} left its directory"
            );
            assert!(
                !admin(repo).exists(),
                "a checkout refused with {refused:?} left its worktrees entry"
            );
        }

        /// How git names a path in the files of a linked worktree.
        fn spelled(path: &Path) -> String {
            path.to_str().expect("UTF-8").replace('\\', "/")
        }

        fn gitlink() -> ObjectId {
            ObjectId::from_hex(b"1111111111111111111111111111111111111111").expect("hex")
        }

        /// A checkout git reads as its own: every file of HEAD's tree written as stored, the
        /// index recording the stat data of what was written so nothing reads as changed, and
        /// the linked worktree registered on HEAD's commit, detached, with no ref moved.
        #[test]
        fn a_checkout_writes_heads_tree_as_a_detached_linked_worktree() {
            let repo = Repo::new("checkout-tree");
            let readme = repo.blob("hello\n");
            let script = repo.blob("#!/bin/sh\necho hi\n");
            let link = repo.blob("README");
            let lib = repo.blob("pub fn f() {}\n");
            let src = repo.tree(&[("100644", "lib.rs", lib)]);
            let commit = committed(
                &repo,
                &[
                    ("100644", "README", readme),
                    ("100755", "run.sh", script),
                    ("120000", "link", link),
                    ("40000", "src", src),
                    ("160000", "vendor", gitlink()),
                ],
            );

            let made = made(&repo).expect("made");
            assert_eq!(made.commit, commit);
            assert!(made.left_out.is_empty(), "{:?}", made.left_out);

            let out = target(&repo);
            let read = |path: &str| std::fs::read_to_string(out.join(path)).expect(path);
            assert_eq!(read("README"), "hello\n");
            assert_eq!(read("run.sh"), "#!/bin/sh\necho hi\n");
            assert_eq!(read("src/lib.rs"), "pub fn f() {}\n");
            let vendor = std::fs::read_dir(out.join("vendor")).expect("a submodule's directory");
            assert_eq!(vendor.count(), 0, "a submodule was written into");
            if cfg!(unix) {
                let target = std::fs::read_link(out.join("link")).expect("a symbolic link");
                assert_eq!(target, Path::new("README"));
            } else {
                assert_eq!(read("link"), "README");
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = |path: &str| {
                    std::fs::metadata(out.join(path))
                        .expect(path)
                        .permissions()
                        .mode()
                        & 0o777
                };
                assert_eq!(mode("README"), 0o600);
                assert_eq!(mode("run.sh"), 0o700);
            }

            let admin = admin(&repo);
            assert_eq!(read(".git"), format!("gitdir: {}\n", spelled(&admin)));
            let admin_file = |name: &str| std::fs::read_to_string(admin.join(name)).expect(name);
            assert_eq!(admin_file("HEAD"), format!("{}\n", commit.to_hex()));
            assert_eq!(admin_file("commondir"), "../..\n");
            assert_eq!(admin_file("gitdir"), format!("{}/.git\n", spelled(&out)));

            let index = std::fs::read(admin.join("index")).expect("index");
            assert_eq!(index[4..8], 2u32.to_be_bytes(), "no entry needs version 3");
            let entries = parse_index(&index).expect("an index git reads");
            let listed: Vec<(&[u8], u32, ObjectId, bool)> = entries
                .iter()
                .map(|e| (e.path.as_slice(), e.mode, e.id, e.skip_worktree))
                .collect();
            assert_eq!(
                listed,
                [
                    (&b"README"[..], 0o100644, readme, false),
                    (b"link", 0o120000, link, false),
                    (b"run.sh", 0o100755, script, false),
                    (b"src/lib.rs", 0o100644, lib, false),
                    (b"vendor", 0o160000, gitlink(), false),
                ]
            );
            for entry in entries.iter().filter(|e| e.mode != 0o160000) {
                let path = out.join(std::str::from_utf8(&entry.path).expect("UTF-8"));
                let now = Stat::of(&std::fs::symlink_metadata(&path).expect("written"));
                assert!(
                    entry.stat.unchanged(&now),
                    "{} reads as changed",
                    path.display()
                );
            }

            assert_eq!(
                std::fs::read_to_string(repo.git.join("HEAD")).expect("HEAD"),
                "ref: refs/heads/main\n"
            );
            let heads: Vec<_> = std::fs::read_dir(repo.git.join("refs/heads"))
                .expect("heads")
                .map(|e| e.expect("entry").file_name())
                .collect();
            assert_eq!(heads, ["main"], "a branch was made");
        }

        /// A path a deny rule covers stays out of the checkout, and the index marks it
        /// skip-worktree so git reads its absence as no change rather than a deletion.
        #[test]
        fn a_path_a_deny_rule_covers_is_left_out_and_marked_skip_worktree() {
            let repo = Repo::new("checkout-withheld");
            let readme = repo.blob("hello\n");
            let secret = repo.blob("token\n");
            let key = repo.blob("key\n");
            let dir = repo.tree(&[("100644", "key", key)]);
            committed(
                &repo,
                &[
                    ("100644", "README", readme),
                    ("100644", "secret.txt", secret),
                    ("40000", "dir", dir),
                ],
            );

            let withheld = |path: &str| path == "secret.txt" || path.starts_with("dir/");
            let made = made_with(&repo, &withheld, Bound::FIXED).expect("made");
            assert_eq!(made.left_out, ["dir/key", "secret.txt"]);

            let out = target(&repo);
            assert!(out.join("README").exists());
            assert!(
                !out.join("secret.txt").exists(),
                "a withheld file was written"
            );
            assert!(
                !out.join("dir").exists(),
                "a withheld file's directory was made"
            );
            let index = std::fs::read(admin(&repo).join("index")).expect("index");
            assert_eq!(
                index[4..8],
                3u32.to_be_bytes(),
                "skip-worktree needs version 3"
            );
            let entries = parse_index(&index).expect("an index git reads");
            let skipped: Vec<(&[u8], bool)> = entries
                .iter()
                .map(|e| (e.path.as_slice(), e.skip_worktree))
                .collect();
            assert_eq!(
                skipped,
                [
                    (&b"README"[..], false),
                    (b"dir/key", true),
                    (b"secret.txt", true)
                ]
            );
        }

        /// What would have git write a file other than as it is stored refuses the checkout
        /// before anything is written, whichever attributes file or setting asks for it.
        #[test]
        fn an_attribute_or_setting_git_converts_by_refuses_the_checkout() {
            let attributes = [
                (".gitattributes", "*.txt filter=lfs\n", Conversion::Filter),
                ("sub/.gitattributes", "* ident\n", Conversion::Ident),
                (
                    ".gitattributes",
                    "# a comment\n*.txt working-tree-encoding=UTF-16\n",
                    Conversion::Encoding,
                ),
                (
                    ".gitattributes",
                    "*.bat text eol=CRLF\n",
                    Conversion::EolCrlf,
                ),
                ("info/attributes", "* filter=x\n", Conversion::Filter),
            ];
            for (at, text, expected) in attributes {
                let repo = Repo::new("checkout-converts");
                let readme = repo.blob("hello\n");
                let rules = repo.blob(text);
                match at.strip_prefix("info/") {
                    Some(_) => {
                        repo.put(at, text);
                        committed(&repo, &[("100644", "README", readme)]);
                    }
                    None if at.contains('/') => {
                        let sub = repo.tree(&[("100644", ".gitattributes", rules)]);
                        committed(
                            &repo,
                            &[("100644", "README", readme), ("40000", "sub", sub)],
                        );
                    }
                    None => {
                        committed(
                            &repo,
                            &[
                                ("100644", "README", readme),
                                ("100644", ".gitattributes", rules),
                            ],
                        );
                    }
                }
                let refused = made(&repo).expect_err(at);
                assert_eq!(refused, Refused::Converts(expected), "{at}: {text}");
                nothing_written(&repo, &refused);
            }

            let settings = [
                ("[core]\n\tautocrlf = true\n", Conversion::AutoCrlf),
                ("[core]\n\teol = CRLF\n", Conversion::CoreEol),
            ];
            for (config, expected) in settings {
                let repo = Repo::new("checkout-converts-config");
                let readme = repo.blob("hello\n");
                committed(&repo, &[("100644", "README", readme)]);
                repo.put("config", config);
                let refused = made(&repo).expect_err(config);
                assert_eq!(refused, Refused::Converts(expected), "{config}");
                nothing_written(&repo, &refused);
            }
        }

        /// A setting that has git read attributes from a file or a tree other than the ones in the
        /// repository refuses the checkout before anything is written, whichever way its section
        /// and key are cased. An implementation that read only the attributes files inside the
        /// repository would make the checkout and write files as stored that git would convert.
        #[test]
        fn a_config_naming_an_attributes_file_elsewhere_refuses_the_checkout() {
            for config in [
                "[core]\n\tattributesFile = /tmp/attributes\n",
                "[Core]\n\tATTRIBUTESFILE = /tmp/attributes\n",
                "[attr]\n\ttree = HEAD\n",
                "[ATTR]\n\tTree = HEAD\n",
            ] {
                let repo = Repo::new("checkout-attributes-elsewhere");
                let readme = repo.blob("hello\n");
                committed(&repo, &[("100644", "README", readme)]);
                repo.put("config", config);
                let refused = made(&repo).expect_err(config);
                assert_eq!(refused, Refused::Declined(Declined::Elsewhere), "{config}");
                nothing_written(&repo, &refused);
            }

            // A setting that names no attributes source does not refuse.
            let repo = Repo::new("checkout-attributes-in-repository");
            let readme = repo.blob("hello\n");
            committed(&repo, &[("100644", "README", readme)]);
            repo.put("config", "[core]\n\tbare = false\n");
            made(&repo).expect("made");
        }

        /// An attribute that turns a conversion off, or one that writes a file as it is stored
        /// here, does not refuse.
        #[test]
        fn an_attribute_git_writes_a_file_as_stored_by_is_accepted() {
            let repo = Repo::new("checkout-as-stored");
            let readme = repo.blob("hello\n");
            let text = if cfg!(windows) {
                "*.png binary -filter !ident\n*.sh eol=lf\n"
            } else {
                "*.png binary -filter !ident\n*.sh eol=lf\n*.txt text\n"
            };
            let rules = repo.blob(text);
            committed(
                &repo,
                &[
                    ("100644", "README", readme),
                    ("100644", ".gitattributes", rules),
                ],
            );
            repo.put("config", "[core]\n\tautocrlf = input\n\teol = lf\n");
            let made = made(&repo).expect("made");
            assert!(made.left_out.is_empty());
            assert_eq!(
                std::fs::read_to_string(target(&repo).join(".gitattributes")).expect("written"),
                text
            );
        }

        /// An attributes file a deny rule covers cannot be read for a conversion, so it refuses
        /// rather than being left out.
        #[test]
        fn an_attributes_file_a_deny_rule_covers_refuses_the_checkout() {
            let repo = Repo::new("checkout-attributes-withheld");
            let readme = repo.blob("hello\n");
            let rules = repo.blob("* filter=x\n");
            let sub = repo.tree(&[("100644", ".gitattributes", rules)]);
            committed(
                &repo,
                &[("100644", "README", readme), ("40000", "sub", sub)],
            );
            let refused = made_with(&repo, &|path| path.starts_with("sub/"), Bound::FIXED)
                .expect_err("refused");
            assert_eq!(refused, Refused::AttributesWithheld);
            nothing_written(&repo, &refused);
        }

        /// An attributes file's contents carry its own path's label, so one the map does not trust
        /// refuses the checkout before it is read. The refusal is the same whatever the file sets,
        /// and differs from what the same files give where the map trusts them.
        #[test]
        fn an_attributes_file_the_map_does_not_trust_refuses_the_checkout_unread() {
            let sets = [
                ("plain", "*.md diff\n", None),
                ("filter", "* filter=x\n", Some(Conversion::Filter)),
            ];
            for (name, text, converts) in sets {
                let repo = Repo::new(&format!("checkout-attributes-untrusted-{name}"));
                let readme = repo.blob("hello\n");
                let rules = repo.blob(text);
                let sub = repo.tree(&[("100644", ".gitattributes", rules)]);
                committed(
                    &repo,
                    &[("100644", "README", readme), ("40000", "sub", sub)],
                );
                let refused = made_by(
                    &repo,
                    &|_| false,
                    &|path| !path.starts_with("sub/"),
                    Bound::FIXED,
                )
                .expect_err(name);
                assert_eq!(refused, Refused::Distrusted, "{name}");
                nothing_written(&repo, &refused);

                let trusted = made(&repo);
                match converts {
                    Some(conversion) => {
                        assert_eq!(trusted.expect_err(name), Refused::Converts(conversion))
                    }
                    None => {
                        trusted.expect(name);
                    }
                }
            }
        }

        /// CHECKOUT-4. An attributes file under a path the map does not trust is the fixed refusal
        /// also where a deny rule covers it, since the refusal for a covered file says that the
        /// file exists. A deny rule alone keeps its own refusal.
        #[test]
        fn a_distrusted_attributes_file_a_deny_rule_also_covers_is_the_fixed_refusal() {
            let repo = Repo::new("checkout-attributes-withheld-distrusted");
            let readme = repo.blob("hello\n");
            let rules = repo.blob("* filter=x\n");
            let inner = repo.tree(&[("100644", ".gitattributes", rules)]);
            committed(
                &repo,
                &[("100644", "README", readme), ("40000", "incoming", inner)],
            );
            let covered = |path: &str| path.starts_with("incoming/");
            let refused =
                made_by(&repo, &covered, &outside_incoming, Bound::FIXED).expect_err("both");
            assert_eq!(refused, Refused::Distrusted);
            nothing_written(&repo, &refused);

            let refused = made_by(&repo, &covered, &|_| true, Bound::FIXED).expect_err("deny rule");
            assert_eq!(refused, Refused::AttributesWithheld);
            nothing_written(&repo, &refused);
        }

        /// A tree entry git's own checks refuse to write is refused here before anything is
        /// written, as each file system that reads it as `.git` or as a way out spells it.
        #[test]
        fn a_name_git_refuses_to_check_out_refuses_the_checkout() {
            let names: [(&[u8], Name); 9] = [
                (b"..", Name::Dot),
                (b".", Name::Dot),
                (b"a/b", Name::Separator),
                (b".GIT", Name::DotGit),
                (b"git~1", Name::DotGit),
                (b".git . ", Name::DotGit),
                (b".git::$INDEX_ALLOCATION", Name::DotGit),
                (".g\u{200c}it".as_bytes(), Name::DotGit),
                (b"caf\xe9", Name::NotUtf8),
            ];
            for (name, expected) in names {
                let repo = Repo::new("checkout-name");
                let readme = repo.blob("hello\n");
                let mut bytes = b"100644 ".to_vec();
                bytes.extend_from_slice(name);
                bytes.push(0);
                bytes.extend_from_slice(readme.as_bytes());
                let inner = repo.object(Kind::Tree, &bytes);
                committed(
                    &repo,
                    &[("100644", "README", readme), ("40000", "sub", inner)],
                );
                let refused = made(&repo).expect_err(&String::from_utf8_lossy(name));
                assert_eq!(refused, Refused::Name(expected), "{}", name.escape_ascii());
                nothing_written(&repo, &refused);
            }
        }

        /// A name Windows cannot hold as written is refused there, as Git for Windows refuses
        /// it. A drive prefix such as `C:x` is among them: a path joined onto it replaces the
        /// checkout's own. Elsewhere the same names are allowed.
        #[test]
        fn a_name_windows_cannot_hold_is_refused_on_windows_alone() {
            let refused: [&[u8]; 10] = [
                b"C:evil", b"a:b", b"CON", b"con.txt", b"LPT1", b"CONIN$", b"foo.", b"foo ",
                b"a?b", b"a\x01b",
            ];
            for name in refused {
                let shown = name.escape_ascii();
                assert_eq!(check_name(name, true), Err(Name::Windows), "{shown}");
                assert_eq!(check_name(name, false), Ok(()), "{shown}");
            }
            for name in [
                &b"README"[..],
                b"a.b",
                b"COM0",
                b"LPT10",
                b"CONSOLE",
                b"nul2.txt",
            ] {
                assert_eq!(check_name(name, true), Ok(()), "{}", name.escape_ascii());
            }
        }

        /// CHECKOUT-4. Each character Windows reserves, each control character and each device
        /// name is refused there on its own, and the backslash is a separator there alone.
        /// Elsewhere the same names are allowed.
        #[test]
        fn each_character_and_device_name_windows_reserves_is_refused_there_alone() {
            let mut refused: Vec<Vec<u8>> = "<>:\"|?*"
                .chars()
                .map(|reserved| format!("a{reserved}b").into_bytes())
                .collect();
            refused.extend((1u8..0x20).map(|control| vec![b'a', control, b'b']));
            for device in [
                "PRN",
                "AUX",
                "NUL",
                "CONOUT$",
                "COM1",
                "COM9",
                "LPT9",
                "aux.tar.gz",
            ] {
                refused.push(device.as_bytes().to_vec());
            }
            for name in refused {
                let shown = name.escape_ascii();
                assert_eq!(check_name(&name, true), Err(Name::Windows), "{shown}");
                assert_eq!(check_name(&name, false), Ok(()), "{shown}");
            }
            assert_eq!(check_name(b"a\\b", true), Err(Name::Separator));
            assert_eq!(check_name(b"a\\b", false), Ok(()));
            assert_eq!(check_name(b"a b", true), Ok(()));
        }

        /// CHECKOUT-4. On Windows the reader takes `core.autocrlf` to be set where the config says
        /// nothing, since Git for Windows sets it in a system file the reader does not open, so the
        /// checkout is refused; a config that turns it off is accepted and a `text` attribute then
        /// has git write CRLF unless `core.eol` is `lf`. Elsewhere nothing converts. The settings
        /// are read for either host from any host. Rejects a reader that asks the host it runs on
        /// and not the one it was told.
        #[test]
        fn the_settings_git_for_windows_applies_are_read_for_either_host_from_any_host() {
            let repo = Repo::new("checkout-settings-windows");
            let read = |config: &str, windows: bool| {
                repo.put("config", config);
                Settings::read_for(&repo.git, windows)
            };
            let says_nothing = "[core]\n\trepositoryformatversion = 0\n";
            let autocrlf = Some(Refused::Converts(Conversion::AutoCrlf));

            assert_eq!(read(says_nothing, true).err(), autocrlf);
            assert_eq!(read("", true).err(), autocrlf);
            let off = read("[core]\n\tautocrlf = false\n", true).expect("autocrlf off");
            assert!(off.text_converts());
            let input = read("[core]\n\tautocrlf = input\n", true).expect("autocrlf input");
            assert!(input.text_converts());
            let lf = read("[core]\n\tautocrlf = false\n\teol = lf\n", true).expect("eol lf");
            assert!(!lf.text_converts());
            assert_eq!(
                read("[core]\n\tautocrlf = false\n\teol = crlf\n", true).err(),
                Some(Refused::Converts(Conversion::CoreEol))
            );

            let nothing = read(says_nothing, false).expect("nothing converts elsewhere");
            assert!(!nothing.text_converts());
            let off = read("[core]\n\tautocrlf = false\n", false).expect("autocrlf off");
            assert!(!off.text_converts());
            assert_eq!(read("[core]\n\tautocrlf = true\n", false).err(), autocrlf);
        }

        /// CHECKOUT-4. A `text` or `crlf` attribute is a conversion where git writes text with
        /// CRLF, which is on Windows, and not elsewhere; `crlf=input` is not one on either. The
        /// attributes that convert on every host do so on both. Rejects a reader that refuses a
        /// `text` attribute where git writes the file as stored, or accepts one where it does not.
        #[test]
        fn a_text_attribute_is_a_conversion_only_where_git_writes_text_with_crlf() {
            let on_windows = [
                ("*.txt text\n", Some(Conversion::Text)),
                ("*.txt text=auto\n", Some(Conversion::Text)),
                ("*.txt crlf\n", Some(Conversion::Text)),
                ("*.txt crlf=input\n", None),
                ("*.txt -text\n", None),
                ("*.png binary\n", None),
                ("*.txt filter=x\n", Some(Conversion::Filter)),
            ];
            for (attributes, converts) in on_windows {
                let bytes = attributes.as_bytes();
                assert_eq!(
                    conversion(bytes, true),
                    converts,
                    "{attributes:?} on Windows"
                );
                let elsewhere = converts.filter(|found| *found != Conversion::Text);
                assert_eq!(
                    conversion(bytes, false),
                    elsewhere,
                    "{attributes:?} elsewhere"
                );
            }
        }

        /// CHECKOUT-4, the plumbing between the answer and the two places attributes are read. On
        /// a Windows host a `text` attribute in a `.gitattributes` blob of HEAD or in
        /// `info/attributes` refuses the checkout unless `core.eol` is `lf`, and on another host
        /// it refuses neither. Rejects `make` or `plan` passing a constant to `conversion` (so a
        /// `text` line is accepted on Windows or refused elsewhere), and an `lf` exemption applied
        /// to one of the two places only.
        #[test]
        #[expect(clippy::expect_used, reason = "a test fails by panicking")]
        fn the_hosts_text_conversion_reaches_both_places_attributes_are_read() {
            use crate::git::checkout::make_for;
            let text = "*.txt text\n";
            let off = "[core]\n\tautocrlf = false\n";
            let off_lf = "[core]\n\tautocrlf = false\n\teol = lf\n";
            // (where the attribute is, config, windows host, expected)
            let cases = [
                ("tree", off, true, Some(Conversion::Text)),
                ("tree", off_lf, true, None),
                ("tree", off, false, None),
                ("info", off, true, Some(Conversion::Text)),
                ("info", off_lf, true, None),
                ("info", off, false, None),
            ];
            for (place, config, windows, expected) in cases {
                let repo = Repo::new("checkout-host-text");
                let readme = repo.blob("hello\n");
                let mut entries = vec![("100644", "README", readme)];
                if place == "tree" {
                    entries.push(("100644", ".gitattributes", repo.blob(text)));
                }
                committed(&repo, &entries);
                if place == "info" {
                    repo.put("info/attributes", text);
                }
                repo.put("config", config);
                survey(&repo.git, Query::Status, later()).expect("surveyed");
                let result = make_for(
                    &repo.git,
                    &target(&repo),
                    "c1",
                    &|_| false,
                    &|_| true,
                    Bound::FIXED,
                    windows,
                );
                let what = format!("{place} attribute, windows={windows}, config {config:?}");
                match expected {
                    Some(found) => {
                        let refused = result.expect_err(&what);
                        assert_eq!(refused, Refused::Converts(found), "{what}");
                        nothing_written(&repo, &refused);
                    }
                    None => {
                        result.expect(&what);
                    }
                }
            }
        }

        /// CHECKOUT-4, the plumbing between the host and the walk of HEAD's tree. A tree entry whose
        /// name Windows cannot hold (a device name, a reserved character, a trailing dot) refuses the
        /// checkout for a Windows host with the Windows name refusal and writes nothing, and the same
        /// tree is made for another host, whichever host the test runs on. Rejects a walk that asks
        /// the host it runs on and not the one it was told (`check_name(name, cfg!(windows))`), which
        /// accepts the entry for a Windows host on this one, and one that always asks for Windows.
        #[test]
        #[expect(clippy::expect_used, reason = "a test fails by panicking")]
        fn a_name_windows_cannot_hold_in_the_tree_refuses_a_checkout_for_a_windows_host_alone() {
            use crate::git::checkout::make_for;
            for name in ["CON", "a:b", "foo.", "a?b", "nul.txt"] {
                for windows in [true, false] {
                    let repo = Repo::new("checkout-host-names");
                    let blob = repo.blob("hello\n");
                    committed(&repo, &[("100644", "README", blob), ("100644", name, blob)]);
                    // A Windows host takes `core.autocrlf` to be set where the config is silent.
                    repo.put("config", "[core]\n\tautocrlf = false\n");
                    survey(&repo.git, Query::Status, later()).expect("surveyed");
                    let result = make_for(
                        &repo.git,
                        &target(&repo),
                        "c1",
                        &|_| false,
                        &|_| true,
                        Bound::FIXED,
                        windows,
                    );
                    let what = format!("{name:?} for windows={windows}");
                    if windows {
                        let refused = result.expect_err(&what);
                        assert_eq!(refused, Refused::Name(Name::Windows), "{what}");
                        nothing_written(&repo, &refused);
                    } else {
                        result.expect(&what);
                    }
                }
            }
        }

        /// A tree that names one entry twice refuses the checkout, even where a deny rule covers
        /// the entry and so neither is written.
        #[test]
        fn a_tree_naming_an_entry_twice_refuses_the_checkout() {
            let repo = Repo::new("checkout-twice");
            let readme = repo.blob("hello\n");
            let secret = repo.blob("token\n");
            let mut bytes = Vec::new();
            for _ in 0..2 {
                bytes.extend_from_slice(b"100644 secret\0");
                bytes.extend_from_slice(secret.as_bytes());
            }
            let sub = repo.object(Kind::Tree, &bytes);
            committed(
                &repo,
                &[("100644", "README", readme), ("40000", "sub", sub)],
            );
            let refused = made_with(&repo, &|path| path == "sub/secret", Bound::FIXED)
                .expect_err("named twice");
            assert_eq!(refused, Refused::Name(Name::Folded));
            nothing_written(&repo, &refused);
        }

        /// Two paths the file system takes for one refuse the checkout and leave nothing
        /// behind, where the file system folds them; where it does not, both are written.
        #[test]
        fn two_paths_the_file_system_takes_for_one_refuse_the_checkout() {
            let repo = Repo::new("checkout-folded");
            std::fs::write(repo.root.join("probe"), "").expect("probe");
            let folds = repo.root.join("PROBE").exists();
            let upper = repo.blob("upper\n");
            let lower = repo.blob("lower\n");
            committed(
                &repo,
                &[("100644", "README", upper), ("100644", "readme", lower)],
            );
            let made = made(&repo);
            if folds {
                let refused = made.expect_err("folded");
                assert_eq!(refused, Refused::Name(Name::Folded));
                nothing_written(&repo, &refused);
            } else {
                made.expect("made where names are case-sensitive");
                let out = target(&repo);
                assert_eq!(
                    std::fs::read_to_string(out.join("readme")).expect("readme"),
                    "lower\n"
                );
            }
        }

        /// A tree past the bound refuses the checkout from the object headers, before anything
        /// is written.
        #[test]
        fn a_tree_past_the_bound_refuses_the_checkout() {
            let repo = Repo::new("checkout-bound");
            let a = repo.blob("hello\n");
            let b = repo.blob("world\n");
            committed(&repo, &[("100644", "a", a), ("100644", "b", b)]);
            let cases = [
                (
                    Bound {
                        files: 1,
                        bytes: 1 << 20,
                    },
                    Refused::TooManyFiles,
                ),
                (
                    Bound {
                        files: 10,
                        bytes: 11,
                    },
                    Refused::TooManyBytes,
                ),
            ];
            for (bound, expected) in cases {
                let refused = made_with(&repo, &|_| false, bound).expect_err("bounded");
                assert_eq!(refused, expected, "{bound:?}");
                nothing_written(&repo, &refused);
            }
            made_with(
                &repo,
                &|_| false,
                Bound {
                    files: 2,
                    bytes: 12,
                },
            )
            .expect("a tree at the bound is made");
        }

        /// Directories count against the file bound, since a tree may name one subtree many
        /// times and each name is walked.
        #[test]
        fn directories_count_against_the_file_bound() {
            let repo = Repo::new("checkout-bound-dirs");
            let a = repo.blob("hello\n");
            let empty = repo.tree(&[]);
            committed(
                &repo,
                &[
                    ("100644", "a", a),
                    ("40000", "d1", empty),
                    ("40000", "d2", empty),
                    ("40000", "d3", empty),
                ],
            );
            let bound = Bound {
                files: 2,
                bytes: 1 << 20,
            };
            let refused = made_with(&repo, &|_| false, bound).expect_err("bounded");
            assert_eq!(refused, Refused::TooManyDirectories);
            nothing_written(&repo, &refused);
        }

        /// The bounds are applied to the whole tree before an attributes file is read, so a tree
        /// over a bound is refused for that bound, not for what an attributes file listed ahead
        /// of the entries that pass it sets.
        #[test]
        fn a_tree_past_a_bound_is_refused_for_it_before_an_attributes_file_is_read() {
            let repo = Repo::new("checkout-bound-before-attributes");
            let rules = repo.blob("* filter=x\n");
            let a = repo.blob("hello\n");
            let empty = repo.tree(&[]);
            committed(
                &repo,
                &[
                    ("100644", ".gitattributes", rules),
                    ("100644", "a", a),
                    ("40000", "d1", empty),
                    ("40000", "d2", empty),
                ],
            );
            let cases = [
                (
                    Bound {
                        files: 1,
                        bytes: 1 << 20,
                    },
                    Refused::TooManyFiles,
                ),
                (
                    Bound {
                        files: 10,
                        bytes: 12,
                    },
                    Refused::TooManyBytes,
                ),
            ];
            for (bound, expected) in cases {
                let refused = made_with(&repo, &|_| false, bound).expect_err("bounded");
                assert_eq!(refused, expected, "{bound:?}");
                nothing_written(&repo, &refused);
            }
            let within = Bound {
                files: 10,
                bytes: 1 << 20,
            };
            let refused = made_with(&repo, &|_| false, within).expect_err("read");
            assert_eq!(refused, Refused::Converts(Conversion::Filter));

            let repo = Repo::new("checkout-bound-dirs-before-attributes");
            let rules = repo.blob("* filter=x\n");
            let empty = repo.tree(&[]);
            committed(
                &repo,
                &[
                    ("100644", ".gitattributes", rules),
                    ("40000", "d1", empty),
                    ("40000", "d2", empty),
                    ("40000", "d3", empty),
                ],
            );
            let bound = Bound {
                files: 2,
                bytes: 1 << 20,
            };
            let refused = made_with(&repo, &|_| false, bound).expect_err("bounded");
            assert_eq!(refused, Refused::TooManyDirectories);
            nothing_written(&repo, &refused);
        }

        /// An attributes file past the byte bound refuses the checkout without being read.
        #[test]
        fn an_attributes_file_past_the_byte_bound_is_not_read() {
            let repo = Repo::new("checkout-bound-attributes");
            let rules = repo.blob("* filter=x\n");
            committed(&repo, &[("100644", ".gitattributes", rules)]);
            let bound = Bound {
                files: 10,
                bytes: 5,
            };
            let refused = made_with(&repo, &|_| false, bound).expect_err("bounded");
            assert_eq!(refused, Refused::TooManyBytes);
            nothing_written(&repo, &refused);
        }

        /// An attributes file named in another case is taken for one, as a file system that
        /// ignores case opens it, and refuses unread where the map does not trust it.
        #[test]
        fn an_attributes_file_named_in_another_case_is_taken_for_one() {
            let repo = Repo::new("checkout-attributes-case");
            let readme = repo.blob("hello\n");
            let rules = repo.blob("* filter=x\n");
            committed(
                &repo,
                &[
                    ("100644", "README", readme),
                    ("100644", ".GitAttributes", rules),
                ],
            );
            let refused = made(&repo).expect_err("read");
            assert_eq!(refused, Refused::Converts(Conversion::Filter));
            nothing_written(&repo, &refused);
            let untrusted = |path: &str| path != ".GitAttributes";
            let refused =
                made_by(&repo, &|_| false, &untrusted, Bound::FIXED).expect_err("untrusted");
            assert_eq!(refused, Refused::Distrusted);
            nothing_written(&repo, &refused);
        }

        /// What the map does not trust in the tests below: `incoming` and all beneath it.
        fn outside_incoming(path: &str) -> bool {
            path != "incoming" && !path.starts_with("incoming/")
        }

        /// A checkout over `entries` with `incoming` the one path the map does not trust, and the
        /// same checkout with every path trusted.
        fn refused_both_ways(
            repo: &Repo,
            bound: Bound,
        ) -> (Result<Made, Refused>, Result<Made, Refused>) {
            let distrusted = made_by(repo, &|_| false, &outside_incoming, bound);
            if distrusted.is_err() {
                nothing_written(repo, distrusted.as_ref().expect_err("refused"));
            }
            let _ = std::fs::remove_dir_all(target(repo));
            let _ = std::fs::remove_dir_all(admin(repo));
            let trusted = made_by(repo, &|_| false, &|_| true, bound);
            (distrusted, trusted)
        }

        /// CHECKOUT-4. A tree an entry under a path the map does not trust refuses is refused with
        /// one fixed refusal, whichever check the entry failed: the entry's name, a name held
        /// twice, and the count of files, of directories and of bytes. The same tree under a path
        /// the map trusts keeps the refusal that names the check.
        #[test]
        fn a_refusal_caused_by_an_entry_under_a_distrusted_path_does_not_say_which_check_failed() {
            let names: [(&[u8], Name); 4] = [
                (b"..", Name::Dot),
                (b".GIT", Name::DotGit),
                (b"a/b", Name::Separator),
                (b"caf\xe9", Name::NotUtf8),
            ];
            for (name, expected) in names {
                let repo = Repo::new("checkout-distrusted-name");
                let readme = repo.blob("hello\n");
                let mut bytes = b"100644 ".to_vec();
                bytes.extend_from_slice(name);
                bytes.push(0);
                bytes.extend_from_slice(readme.as_bytes());
                let inner = repo.object(Kind::Tree, &bytes);
                committed(
                    &repo,
                    &[("100644", "README", readme), ("40000", "incoming", inner)],
                );
                let (distrusted, trusted) = refused_both_ways(&repo, Bound::FIXED);
                let shown = name.escape_ascii().to_string();
                assert_eq!(
                    distrusted.expect_err(&shown),
                    Refused::Distrusted,
                    "{shown}"
                );
                assert_eq!(
                    trusted.expect_err(&shown),
                    Refused::Name(expected),
                    "{shown}"
                );
            }

            // The same name directly in the root tree is keyed by the root's own path.
            let repo = Repo::new("checkout-distrusted-twice");
            let secret = repo.blob("token\n");
            let mut bytes = Vec::new();
            for _ in 0..2 {
                bytes.extend_from_slice(b"100644 secret\0");
                bytes.extend_from_slice(secret.as_bytes());
            }
            let inner = repo.object(Kind::Tree, &bytes);
            committed(&repo, &[("40000", "incoming", inner)]);
            let (distrusted, trusted) = refused_both_ways(&repo, Bound::FIXED);
            assert_eq!(distrusted.expect_err("twice"), Refused::Distrusted);
            assert_eq!(trusted.expect_err("twice"), Refused::Name(Name::Folded));

            let repo = Repo::new("checkout-distrusted-files");
            let a = repo.blob("hello\n");
            let b = repo.blob("world\n");
            let inner = repo.tree(&[("100644", "a", a), ("100644", "b", b)]);
            committed(&repo, &[("40000", "incoming", inner)]);
            let files = Bound {
                files: 1,
                bytes: 1 << 20,
            };
            let (distrusted, trusted) = refused_both_ways(&repo, files);
            assert_eq!(distrusted.expect_err("files"), Refused::Distrusted);
            assert_eq!(trusted.expect_err("files"), Refused::TooManyFiles);
            let bytes = Bound {
                files: 10,
                bytes: 11,
            };
            let (distrusted, trusted) = refused_both_ways(&repo, bytes);
            assert_eq!(distrusted.expect_err("bytes"), Refused::Distrusted);
            assert_eq!(trusted.expect_err("bytes"), Refused::TooManyBytes);

            let repo = Repo::new("checkout-distrusted-directories");
            let empty = repo.tree(&[]);
            let inner = repo.tree(&[
                ("40000", "d1", empty),
                ("40000", "d2", empty),
                ("40000", "d3", empty),
            ]);
            committed(&repo, &[("40000", "incoming", inner)]);
            let dirs = Bound {
                files: 2,
                bytes: 1 << 20,
            };
            let (distrusted, trusted) = refused_both_ways(&repo, dirs);
            assert_eq!(distrusted.expect_err("dirs"), Refused::Distrusted);
            assert_eq!(trusted.expect_err("dirs"), Refused::TooManyDirectories);
        }

        /// CHECKOUT-4. A bound passed by a tree that holds trusted and distrusted entries together
        /// is refused with the fixed refusal, since the trusted entries alone may not pass it, and a
        /// bound the trusted entries pass by themselves keeps its own refusal even where a
        /// distrusted entry comes later.
        #[test]
        fn a_bound_passed_over_trusted_and_distrusted_entries_together_is_the_fixed_refusal() {
            let repo = Repo::new("checkout-distrusted-mixed");
            let a = repo.blob("hello\n");
            let b = repo.blob("world\n");
            let inner = repo.tree(&[("100644", "b", b)]);
            committed(
                &repo,
                &[
                    ("100644", "README", a),
                    ("100644", "TOP", a),
                    ("40000", "incoming", inner),
                ],
            );
            let bound = Bound {
                files: 2,
                bytes: 1 << 20,
            };
            let (together, _) = refused_both_ways(&repo, bound);
            assert_eq!(together.expect_err("together"), Refused::Distrusted);

            // The directory that passes the bound is a trusted one (`z`), listed after the
            // distrusted `incoming` was counted.
            let repo = Repo::new("checkout-distrusted-then-trusted");
            let a = repo.blob("hello\n");
            let one = repo.tree(&[("100644", "f", a)]);
            committed(
                &repo,
                &[
                    ("40000", "a", one),
                    ("40000", "incoming", one),
                    ("40000", "z", one),
                ],
            );
            let (together, _) = refused_both_ways(&repo, bound);
            assert_eq!(together.expect_err("later"), Refused::Distrusted);

            let repo = Repo::new("checkout-trusted-alone");
            let a = repo.blob("hello\n");
            let inner = repo.tree(&[("100644", "b", a)]);
            committed(
                &repo,
                &[
                    ("100644", "README", a),
                    ("100644", "TOP", a),
                    ("100644", "ZED", a),
                    ("40000", "incoming", inner),
                ],
            );
            let alone = made_by(&repo, &|_| false, &outside_incoming, bound)
                .expect_err("the trusted files pass the bound alone");
            assert_eq!(alone, Refused::TooManyFiles);
        }

        /// A tree of one file named `name`, written as tree bytes since `tree` would not take
        /// every name the tests below use.
        fn tree_named(repo: &Repo, name: &[u8], id: ObjectId) -> ObjectId {
            let mut bytes = b"100644 ".to_vec();
            bytes.extend_from_slice(name);
            bytes.push(0);
            bytes.extend_from_slice(id.as_bytes());
            repo.object(Kind::Tree, &bytes)
        }

        /// A checkout whose only distrusted path is `path`, itself and nothing beneath it, so the
        /// path a refusal asks the map about is the one that decides.
        fn refused_except(repo: &Repo, path: &str) -> Refused {
            made_by(repo, &|_| false, &|asked| asked != path, Bound::FIXED).expect_err(path)
        }

        /// CHECKOUT-4. The map is asked about the entry's own path where its name can be keyed, and
        /// about the path of the tree that holds it where it cannot (empty, `.`, `..`, one holding
        /// a separator, one that is not UTF-8), for a tree below the root and for the root.
        #[test]
        fn a_refused_name_is_asked_about_under_its_own_path_or_its_trees() {
            let unkeyed: [(&[u8], Name); 5] = [
                (b"..", Name::Dot),
                (b".", Name::Dot),
                (b"", Name::Dot),
                (b"a/b", Name::Separator),
                (b"caf\xe9", Name::NotUtf8),
            ];
            for (name, expected) in unkeyed {
                let shown = name.escape_ascii().to_string();
                let lossy = String::from_utf8_lossy(name);

                let repo = Repo::new("checkout-keyed-unkeyed");
                let blob = repo.blob("hello\n");
                let inner = tree_named(&repo, name, blob);
                committed(&repo, &[("40000", "incoming", inner)]);
                assert_eq!(
                    refused_except(&repo, "incoming"),
                    Refused::Distrusted,
                    "{shown}"
                );
                assert_eq!(
                    refused_except(&repo, &format!("incoming/{lossy}")),
                    Refused::Name(expected),
                    "{shown}"
                );

                // The root is asked about as `.`.
                let repo = Repo::new("checkout-keyed-unkeyed-root");
                let blob = repo.blob("hello\n");
                let root = tree_named(&repo, name, blob);
                let commit = repo.commit(root, &[], T1, "first");
                repo.point("refs/heads/main", commit);
                assert_eq!(refused_except(&repo, "."), Refused::Distrusted, "{shown}");
                // A distrusted path spelled out of the name itself does not decide, except that
                // the name `.` spells the root's own.
                if lossy != "." {
                    assert_eq!(
                        refused_except(&repo, &lossy),
                        Refused::Name(expected),
                        "{shown}"
                    );
                }
            }

            let repo = Repo::new("checkout-keyed-keyable");
            let blob = repo.blob("hello\n");
            let inner = tree_named(&repo, b".GIT", blob);
            committed(&repo, &[("40000", "incoming", inner)]);
            assert_eq!(refused_except(&repo, "incoming/.GIT"), Refused::Distrusted);
            assert_eq!(
                refused_except(&repo, "incoming"),
                Refused::Name(Name::DotGit)
            );

            let repo = Repo::new("checkout-keyed-keyable-root");
            let blob = repo.blob("hello\n");
            let root = tree_named(&repo, b".GIT", blob);
            let commit = repo.commit(root, &[], T1, "first");
            repo.point("refs/heads/main", commit);
            assert_eq!(refused_except(&repo, ".GIT"), Refused::Distrusted);
            assert_eq!(refused_except(&repo, "."), Refused::Name(Name::DotGit));
        }

        /// CHECKOUT-4. A tree nested deeper than the walk goes is refused as one that cannot be
        /// read, and as the fixed refusal where the tree at that depth is under a path the map
        /// does not trust.
        #[test]
        fn a_tree_nested_past_the_depth_bound_is_the_fixed_refusal_under_a_distrusted_path() {
            let repo = Repo::new("checkout-distrusted-deep");
            let mut inner = repo.tree(&[]);
            for _ in 0..crate::git::TREE_DEPTH + 4 {
                inner = repo.tree(&[("40000", "d", inner)]);
            }
            committed(&repo, &[("40000", "d", inner)]);
            let distrusted = made_by(
                &repo,
                &|_| false,
                &|path| path != "d" && !path.starts_with("d/"),
                Bound::FIXED,
            );
            assert_eq!(distrusted.expect_err("deep"), Refused::Distrusted);
            let trusted = made(&repo);
            assert_eq!(
                trusted.expect_err("deep"),
                Refused::Declined(Declined::Unreadable)
            );
        }

        /// CHECKOUT-4. An object under a path the map does not trust that cannot be read is the
        /// fixed refusal as well, and says which it was where the path is trusted.
        #[test]
        fn an_unreadable_object_under_a_distrusted_path_is_the_fixed_refusal() {
            let repo = Repo::new("checkout-distrusted-unreadable");
            let missing =
                ObjectId::from_hex(b"2222222222222222222222222222222222222222").expect("hex");
            let readme = repo.blob("hello\n");
            let inner = repo.tree(&[("100644", "gone", missing)]);
            committed(
                &repo,
                &[("100644", "README", readme), ("40000", "incoming", inner)],
            );
            let (distrusted, trusted) = refused_both_ways(&repo, Bound::FIXED);
            assert_eq!(distrusted.expect_err("missing"), Refused::Distrusted);
            assert_eq!(
                trusted.expect_err("missing"),
                Refused::Declined(Declined::Unreadable)
            );

            let repo = Repo::new("checkout-distrusted-unparsable");
            let readme = repo.blob("hello\n");
            let inner = repo.object(Kind::Tree, b"not a tree");
            committed(
                &repo,
                &[("100644", "README", readme), ("40000", "incoming", inner)],
            );
            let (distrusted, trusted) = refused_both_ways(&repo, Bound::FIXED);
            assert_eq!(distrusted.expect_err("unparsable"), Refused::Distrusted);
            assert_eq!(
                trusted.expect_err("unparsable"),
                Refused::Declined(Declined::Unreadable)
            );
        }

        /// CHECKOUT-4. A file name the file system will not hold, and two names it takes for one,
        /// found while writing a file under a path the map does not trust, are the fixed refusal
        /// and leave nothing behind. Where the same files are trusted each keeps its own refusal.
        #[test]
        fn a_refusal_while_writing_under_a_distrusted_path_is_the_fixed_refusal() {
            let repo = Repo::new("checkout-distrusted-long");
            let readme = repo.blob("hello\n");
            let long = "a".repeat(300);
            let inner = repo.tree(&[("100644", &long, readme)]);
            committed(
                &repo,
                &[("100644", "README", readme), ("40000", "incoming", inner)],
            );
            let (distrusted, trusted) = refused_both_ways(&repo, Bound::FIXED);
            assert_eq!(distrusted.expect_err("too long"), Refused::Distrusted);
            assert_eq!(trusted.expect_err("too long"), Refused::Unwritable);

            let repo = Repo::new("checkout-distrusted-folded");
            std::fs::write(repo.root.join("probe"), "").expect("probe");
            if !repo.root.join("PROBE").exists() {
                eprintln!(
                    "names here are case-sensitive, so no folded pair is found while writing"
                );
                return;
            }
            let upper = repo.blob("upper\n");
            let lower = repo.blob("lower\n");
            let inner = repo.tree(&[("100644", "A", upper), ("100644", "a", lower)]);
            committed(
                &repo,
                &[("100644", "README", upper), ("40000", "incoming", inner)],
            );
            let (distrusted, trusted) = refused_both_ways(&repo, Bound::FIXED);
            assert_eq!(distrusted.expect_err("folded"), Refused::Distrusted);
            assert_eq!(trusted.expect_err("folded"), Refused::Name(Name::Folded));
        }

        /// CHECKOUT-4. The fixed refusal reads the same for every cause and names no check.
        #[test]
        fn the_fixed_refusal_names_no_check_and_differs_from_the_ones_that_do() {
            let fixed = Refused::Distrusted.describe("the working directory");
            for word in [
                "bound",
                "UTF-8",
                "git",
                "files",
                "bytes",
                "directories",
                "name",
            ] {
                assert!(!fixed.contains(word), "{word}: {fixed}");
            }
            assert!(fixed.starts_with("No checkout was made"), "{fixed}");
            for other in [
                Refused::TooManyFiles,
                Refused::TooManyDirectories,
                Refused::TooManyBytes,
                Refused::Name(Name::DotGit),
                Refused::Unwritable,
                Refused::Declined(Declined::Unreadable),
            ] {
                assert_ne!(other.describe("the working directory"), fixed, "{other:?}");
            }
        }

        /// `config.worktree` is the main worktree's, so a conversion it sets does not refuse a
        /// linked worktree's checkout.
        #[test]
        fn a_setting_in_config_worktree_does_not_refuse_the_checkout() {
            let repo = Repo::new("checkout-config-worktree");
            let readme = repo.blob("hello\n");
            committed(&repo, &[("100644", "README", readme)]);
            repo.put(
                "config",
                "[core]\n\trepositoryformatversion = 1\n\tautocrlf = false\n\
                 [extensions]\n\tworktreeConfig = true\n",
            );
            repo.put("config.worktree", "[core]\n\tautocrlf = true\n");
            made(&repo).expect("made");
        }

        /// A `worktrees` directory that is a link declines the checkout before anything is
        /// written, as the admin files would be written wherever it points.
        #[cfg(unix)]
        #[test]
        fn a_worktrees_link_declines_the_checkout() {
            let repo = Repo::new("checkout-worktrees-link");
            let readme = repo.blob("hello\n");
            committed(&repo, &[("100644", "README", readme)]);
            let elsewhere = repo.root.join("elsewhere");
            std::fs::create_dir(&elsewhere).expect("elsewhere");
            std::os::unix::fs::symlink(&elsewhere, repo.git.join("worktrees")).expect("link");
            let refused = made(&repo).expect_err("linked");
            assert_eq!(refused, Refused::Declined(Declined::Linked));
            assert!(!target(&repo).exists(), "the declined checkout was made");
            let written = std::fs::read_dir(&elsewhere).expect("elsewhere").count();
            assert_eq!(written, 0, "admin files were written through the link");
        }

        /// A link whose target holds a NUL, which no link can, is written with `_` in its place.
        #[cfg(unix)]
        #[test]
        fn a_link_target_holding_a_nul_is_written_with_an_underscore() {
            let repo = Repo::new("checkout-link-nul");
            let link = repo.object(Kind::Blob, b"a\0b");
            committed(&repo, &[("120000", "link", link)]);
            made(&repo).expect("made");
            let written = std::fs::read_link(target(&repo).join("link")).expect("a link");
            assert_eq!(written, Path::new("a_b"));
        }

        /// A checkout with `README`, `src/lib.rs` and `docs/page.md` made, for the tests of what is
        /// put into one and taken out of one.
        fn made_with_files(tag: &str) -> Repo {
            let repo = Repo::new(tag);
            let readme = repo.blob("hello\n");
            let lib = repo.blob("pub fn f() {}\n");
            let src = repo.tree(&[("100644", "lib.rs", lib)]);
            let page = repo.blob("page\n");
            let docs = repo.tree(&[("100644", "page.md", page)]);
            committed(
                &repo,
                &[
                    ("100644", "README", readme),
                    ("40000", "docs", docs),
                    ("40000", "src", src),
                ],
            );
            made(&repo).expect("made");
            repo
        }

        /// CHECKOUT-23. A carried file replaces the one the checkout has and a new one is made, with
        /// the directories above it, readable by its owner alone and runnable by it only where asked.
        #[test]
        fn a_carried_file_replaces_the_checkouts_and_is_owner_only() {
            use crate::git::checkout::carry;
            let repo = made_with_files("carry-writes");
            let out = target(&repo);
            carry(&out, "README", &mut "changed\n".as_bytes(), false, 100).expect("replaced");
            carry(
                &out,
                "deep/er/run.sh",
                &mut "#!/bin/sh\n".as_bytes(),
                true,
                100,
            )
            .expect("created");
            carry(&out, "src/lib.rs", &mut "".as_bytes(), false, 100).expect("emptied");

            let read = |path: &str| std::fs::read_to_string(out.join(path)).expect(path);
            assert_eq!(read("README"), "changed\n");
            assert_eq!(read("deep/er/run.sh"), "#!/bin/sh\n");
            assert_eq!(read("src/lib.rs"), "");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = |path: &str| {
                    std::fs::metadata(out.join(path))
                        .expect(path)
                        .permissions()
                        .mode()
                        & 0o777
                };
                assert_eq!(mode("README"), 0o600);
                assert_eq!(mode("deep/er/run.sh"), 0o700);
                assert_eq!(mode("deep"), 0o700);
                assert_eq!(mode("deep/er"), 0o700);
            }
        }

        /// CHECKOUT-23. Nothing is followed or replaced on the way: a link, a file where a
        /// directory has to be, and a directory where the file goes each refuse the path and leave
        /// what stands there, and a name a checkout does not hold is refused before anything is made.
        #[test]
        fn a_carried_file_is_refused_where_something_else_stands_in_its_way() {
            use crate::git::checkout::{Carry, carry};
            let repo = made_with_files("carry-in-the-way");
            let out = target(&repo);
            let elsewhere = repo.root.join("elsewhere");
            std::fs::create_dir(&elsewhere).expect("elsewhere");
            #[cfg(unix)]
            {
                std::os::unix::fs::symlink(&elsewhere, out.join("via")).expect("link");
                assert_eq!(
                    carry(&out, "via/x.txt", &mut "x".as_bytes(), false, 100),
                    Err(Carry::InTheWay)
                );
                assert_eq!(
                    std::fs::read_dir(&elsewhere).expect("elsewhere").count(),
                    0,
                    "a file was written through a link"
                );
            }
            assert_eq!(
                carry(&out, "README/inside.txt", &mut "x".as_bytes(), false, 100),
                Err(Carry::InTheWay)
            );
            assert_eq!(
                std::fs::read_to_string(out.join("README")).expect("README"),
                "hello\n",
                "a file where a directory had to be was replaced"
            );
            assert_eq!(
                carry(&out, "docs", &mut "x".as_bytes(), false, 100),
                Err(Carry::InTheWay)
            );
            assert!(
                out.join("docs/page.md").exists(),
                "a directory was replaced"
            );

            for name in [".git/hooks/pre-commit", ".GIT/config", "src/../escape.txt"] {
                let refused = carry(&out, name, &mut "x".as_bytes(), false, 100);
                assert!(
                    matches!(refused, Err(Carry::Name(_))),
                    "{name} was not refused as a name: {refused:?}"
                );
            }
            assert!(!out.join("escape.txt").exists());
            assert!(
                std::fs::read_to_string(out.join(".git"))
                    .expect(".git")
                    .starts_with("gitdir: "),
                "the checkout's .git was written into"
            );
        }

        /// CHECKOUT-23. A file that cannot be copied to the end leaves what the checkout had at its
        /// place, and nothing half written beside it. A source that holds more than the limit is
        /// refused the same way.
        #[test]
        fn a_carried_file_that_fails_part_way_leaves_what_the_checkout_had() {
            use crate::git::checkout::{Carry, carry};
            struct Fails;
            impl std::io::Read for Fails {
                fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                    Err(std::io::Error::other("the source went away"))
                }
            }
            let repo = made_with_files("carry-fails");
            let out = target(&repo);
            assert_eq!(
                carry(&out, "new.txt", &mut Fails, false, 100),
                Err(Carry::Unwritable)
            );
            assert!(!out.join("new.txt").exists(), "a partial file was left");
            assert_eq!(
                carry(&out, "deep/er/new.txt", &mut Fails, false, 100),
                Err(Carry::Unwritable)
            );
            assert!(
                !out.join("deep").exists(),
                "directories a failed copy made were left"
            );
            assert_eq!(
                carry(
                    &out,
                    "deep/er/new.txt",
                    &mut "0123456789".as_bytes(),
                    false,
                    5
                ),
                Err(Carry::TooMuch)
            );
            assert!(
                !out.join("deep").exists(),
                "directories a refused copy made were left"
            );
            assert_eq!(
                carry(&out, "README", &mut Fails, false, 100),
                Err(Carry::Unwritable)
            );
            assert_eq!(
                carry(&out, "README", &mut "0123456789".as_bytes(), false, 5),
                Err(Carry::TooMuch)
            );
            assert_eq!(
                std::fs::read_to_string(out.join("README")).expect("README"),
                "hello\n",
                "a file the checkout had was lost to a copy that failed"
            );
            assert_eq!(
                carry(&out, "src/lib.rs", &mut "12345".as_bytes(), false, 5),
                Ok(5),
                "a source of exactly the limit was refused"
            );
            for directory in [out.clone(), out.join("src")] {
                let beside: Vec<_> = std::fs::read_dir(&directory)
                    .expect("a directory")
                    .flatten()
                    .filter(|entry| entry.file_name().to_string_lossy().contains("carrying"))
                    .collect();
                assert!(
                    beside.is_empty(),
                    "a file written beside the place was left in {}",
                    directory.display()
                );
            }
        }

        /// CHECKOUT-23. Taking a file out removes it and the directories that leaves empty, goes no
        /// further than the checkout, follows no link, and is not an error where it is not there.
        #[test]
        fn an_uncarried_file_goes_with_the_directories_only_it_held() {
            use crate::git::checkout::{Carry, carry, uncarry};
            let repo = made_with_files("uncarry");
            let out = target(&repo);
            carry(&out, "docs/deep/er.md", &mut "x".as_bytes(), false, 100).expect("created");
            assert_eq!(uncarry(&out, "docs/deep/er.md"), Ok(true));
            assert!(
                !out.join("docs/deep").exists(),
                "an empty directory was left"
            );
            assert!(
                out.join("docs/page.md").exists(),
                "a directory holding a file went"
            );
            assert_eq!(uncarry(&out, "docs/page.md"), Ok(true));
            assert!(!out.join("docs").exists(), "an empty directory was left");
            assert!(out.exists(), "the checkout itself was removed");
            assert_eq!(uncarry(&out, "docs/page.md"), Ok(false));
            assert_eq!(uncarry(&out, "never/there.md"), Ok(false));
            assert_eq!(uncarry(&out, "src"), Err(Carry::InTheWay));
            assert!(out.join("src/lib.rs").exists());
            #[cfg(unix)]
            {
                let elsewhere = repo.root.join("elsewhere");
                std::fs::create_dir(&elsewhere).expect("elsewhere");
                std::fs::write(elsewhere.join("keep.txt"), "kept").expect("kept");
                std::os::unix::fs::symlink(&elsewhere, out.join("via")).expect("link");
                assert_eq!(uncarry(&out, "via/keep.txt"), Err(Carry::InTheWay));
                assert!(
                    elsewhere.join("keep.txt").exists(),
                    "a file was removed through a link"
                );
            }
        }

        /// A directory that exists, or a `worktrees/` entry another worktree holds, refuses the
        /// checkout and is left as it was.
        #[test]
        fn a_checkout_where_one_exists_is_refused_and_leaves_it_alone() {
            let repo = Repo::new("checkout-taken");
            let readme = repo.blob("hello\n");
            committed(&repo, &[("100644", "README", readme)]);

            std::fs::create_dir(target(&repo)).expect("existing checkout");
            std::fs::write(target(&repo).join("kept"), "mine\n").expect("kept");
            assert_eq!(made(&repo).expect_err("taken"), Refused::Taken);
            assert_eq!(
                std::fs::read_to_string(target(&repo).join("kept")).expect("kept"),
                "mine\n"
            );
            assert!(!target(&repo).join("README").exists());
            assert!(!admin(&repo).exists());
            std::fs::remove_dir_all(target(&repo)).expect("removed");

            repo.put("worktrees/c1/gitdir", "/elsewhere/.git\n");
            assert_eq!(made(&repo).expect_err("taken"), Refused::Taken);
            assert!(!target(&repo).exists(), "the refused checkout was left");
            assert_eq!(
                std::fs::read_to_string(admin(&repo).join("gitdir")).expect("kept"),
                "/elsewhere/.git\n"
            );
        }

        /// A refusal found while writing removes the checkout and its own `worktrees/` entry,
        /// and an entry another worktree holds under the same name is refused before writing,
        /// so it is never removed.
        #[test]
        fn a_refusal_while_writing_removes_only_what_the_checkout_made() {
            let repo = Repo::new("checkout-unwound-long");
            let readme = repo.blob("hello\n");
            let long = "a".repeat(300);
            committed(
                &repo,
                &[("100644", "README", readme), ("100644", &long, readme)],
            );
            repo.put("worktrees/other/gitdir", "/elsewhere/.git\n");
            assert_eq!(made(&repo).expect_err("too long"), Refused::Unwritable);
            assert!(!target(&repo).exists());
            assert!(!admin(&repo).exists());
            assert!(repo.git.join("worktrees/other/gitdir").exists());

            let repo = Repo::new("checkout-unwound");
            std::fs::write(repo.root.join("probe"), "").expect("probe");
            if !repo.root.join("PROBE").exists() {
                eprintln!(
                    "names here are case-sensitive, so no folded pair is found while writing"
                );
                return;
            }
            let upper = repo.blob("upper\n");
            let lower = repo.blob("lower\n");
            committed(
                &repo,
                &[("100644", "README", upper), ("100644", "readme", lower)],
            );
            repo.put("worktrees/other/gitdir", "/elsewhere/.git\n");
            assert_eq!(
                made(&repo).expect_err("folded"),
                Refused::Name(Name::Folded)
            );
            assert!(!target(&repo).exists());
            assert!(!admin(&repo).exists());
            assert!(repo.git.join("worktrees/other/gitdir").exists());

            repo.put("worktrees/c1/gitdir", "/elsewhere/.git\n");
            assert_eq!(made(&repo).expect_err("taken"), Refused::Taken);
            assert!(!target(&repo).exists());
            assert_eq!(
                std::fs::read_to_string(admin(&repo).join("gitdir")).expect("kept"),
                "/elsewhere/.git\n"
            );
        }

        /// CHECKOUT-23. A directory of a new checkout replaced with a link to a directory outside
        /// after the checkout made it and before the file under it is created is not written
        /// through: the checkout is refused and nothing is created outside. The regression it
        /// rejects: an entry created by its joined path, which follows the link.
        #[cfg(unix)]
        #[test]
        #[expect(clippy::expect_used, reason = "a test fails by panicking")]
        fn a_directory_swapped_for_a_link_while_a_checkout_is_written_is_not_written_through() {
            use crate::git::checkout::make_with;
            let repo = Repo::new("checkout-put-swapped");
            let lib = repo.blob("pub fn f() {}\n");
            let src = repo.tree(&[("100644", "lib.rs", lib)]);
            committed(&repo, &[("40000", "src", src)]);
            let out = target(&repo);
            let elsewhere = repo.root.join("elsewhere");
            std::fs::create_dir(&elsewhere).expect("elsewhere");
            let src_dir = out.join("src");
            let mut swapped = false;
            survey(&repo.git, Query::Status, later()).expect("surveyed");
            let made = make_with(
                (&repo.git, &out, "c1"),
                (&|_| false, &|_| true),
                Bound::FIXED,
                false,
                &mut |at| {
                    if at == src_dir.join("lib.rs") && !swapped {
                        std::fs::remove_dir(&src_dir).expect("remove src");
                        std::os::unix::fs::symlink(&elsewhere, &src_dir).expect("link src");
                        swapped = true;
                    }
                },
            );
            assert!(swapped, "the checkout never came to src/lib.rs");
            assert!(made.is_err(), "the checkout was made through a link");
            let outside: Vec<_> = std::fs::read_dir(&elsewhere)
                .expect("listed")
                .flatten()
                .map(|entry| entry.file_name())
                .collect();
            assert!(outside.is_empty(), "written through a link: {outside:?}");
        }

        /// CHECKOUT-23. A directory of the checkout replaced by a link to a directory outside after
        /// a carry checked it and before it went in is not written through, and a file is not taken
        /// out through it. The regression it rejects: a carry or a removal made by path, which
        /// follows the link.
        #[cfg(unix)]
        #[test]
        #[expect(clippy::expect_used, reason = "a test fails by panicking")]
        fn a_directory_swapped_for_a_link_during_a_carry_is_not_written_or_removed_through() {
            use crate::git::checkout::{carry_with, uncarry_with};
            let repo = made_with_files("carry-swapped");
            let out = target(&repo);
            let elsewhere = repo.root.join("elsewhere");
            std::fs::create_dir(&elsewhere).expect("elsewhere");
            std::fs::write(elsewhere.join("page.md"), "kept").expect("kept");
            let docs = out.join("docs");
            let swap = |at: &std::path::Path| {
                if at == docs && !docs.is_symlink() {
                    std::fs::remove_dir_all(&docs).expect("remove docs");
                    std::os::unix::fs::symlink(&elsewhere, &docs).expect("link docs");
                }
            };
            let carried = carry_with(
                &out,
                "docs/new.md",
                &mut "x".as_bytes(),
                false,
                100,
                &mut |at| swap(at),
            );
            assert!(carried.is_err(), "the carry answered {carried:?}");
            let outside: Vec<_> = std::fs::read_dir(&elsewhere)
                .expect("listed")
                .flatten()
                .map(|entry| entry.file_name())
                .collect();
            assert_eq!(outside, ["page.md"], "a file was written through a link");

            std::fs::remove_file(&docs).expect("unlink");
            std::fs::create_dir(&docs).expect("docs again");
            std::fs::write(docs.join("page.md"), "page").expect("page again");
            let removed = uncarry_with(&out, "docs/page.md", &mut |at| swap(at));
            assert!(removed.is_err(), "the removal answered {removed:?}");
            assert_eq!(
                std::fs::read_to_string(elsewhere.join("page.md")).expect("outside file"),
                "kept",
                "a file was removed through a link"
            );
        }

        /// Removing a checkout takes its directory and its entry and no other entry, and goes
        /// through no link.
        #[test]
        fn removing_a_checkout_takes_its_directory_and_its_entry_alone() {
            use crate::git::checkout::remove;
            let repo = Repo::new("checkout-removed");
            let readme = repo.blob("hello\n");
            committed(&repo, &[("100644", "README", readme)]);
            repo.put("worktrees/other/gitdir", "/elsewhere/.git\n");
            made(&repo).expect("made");
            assert!(target(&repo).join("README").exists());

            remove(&repo.git, &target(&repo), "c1").expect("removed");
            assert!(!target(&repo).exists());
            assert!(!admin(&repo).exists());
            assert!(repo.git.join("worktrees/other/gitdir").exists());
            remove(&repo.git, &target(&repo), "c1").expect("already gone");

            made(&repo).expect("made again");
            for id in ["", "../c1", "c1/x", "c 1"] {
                assert!(
                    remove(&repo.git, &target(&repo), id).is_err(),
                    "removed with the id {id:?}"
                );
            }
            assert!(target(&repo).join("README").exists());
            assert!(admin(&repo).exists());
        }

        /// Make checkout `id` under `checkouts/`, as a session's delegate would.
        #[cfg(unix)]
        fn made_as(repo: &Repo, id: &str) -> Made {
            survey(&repo.git, Query::Status, later()).expect("surveyed");
            let at = repo.root.join("checkouts");
            std::fs::create_dir_all(&at).expect("directory");
            make(
                &repo.git,
                &at.join(id),
                id,
                &|_| false,
                &|_| false,
                Bound::FIXED,
            )
            .expect("made")
        }

        /// Sweep until `id` is taken. A program another test starts holds the descriptors open at
        /// the moment it forks, which keeps a dropped checkout's lock until it execs.
        #[cfg(unix)]
        fn sweep_taking(
            repo: &Repo,
            at: &Path,
            listed: &dyn Fn(&str) -> bool,
            id: &str,
        ) -> Vec<String> {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            let mut taken = Vec::new();
            while !taken.iter().any(|t| t == id) && std::time::Instant::now() < deadline {
                taken.extend(crate::git::checkout::sweep(&repo.git, at, listed));
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            taken
        }

        /// CHECKOUT-16: what no record lists and no running session holds is taken, with its
        /// entry; a listed one, one a session holds, and one that is not a plain checkout name are
        /// not, and neither is anything where `.git` is a link.
        #[cfg(unix)]
        #[test]
        #[expect(clippy::expect_used, reason = "a test fails by panicking")]
        fn the_sweep_takes_only_an_unlisted_checkout_nobody_holds() {
            use crate::git::checkout::sweep;
            let repo = Repo::new("checkout-swept");
            let readme = repo.blob("hello\n");
            committed(&repo, &[("100644", "README", readme)]);
            let at = repo.root.join("checkouts");
            let leftover = made_as(&repo, "c1");
            let listed = made_as(&repo, "c2");
            let held = made_as(&repo, "c3");
            drop((leftover, listed));
            std::fs::create_dir_all(at.join("scratch")).expect("other");
            std::fs::create_dir_all(at.join("c4")).expect("not made by a session");
            // Names that are not `c` and digits, at the mode a claimed checkout is left at, so
            // that only the name keeps the sweep from taking them.
            let names = ["notes", "c", "cx", "c1x", "c-3"];
            for name in names {
                let other = at.join(name);
                std::fs::create_dir_all(&other).expect("other name");
                std::fs::set_permissions(
                    &other,
                    std::os::unix::fs::PermissionsExt::from_mode(0o700),
                )
                .expect("mode");
            }
            let outside = repo.root.join("outside");
            std::fs::create_dir_all(&outside).expect("outside");
            std::os::unix::fs::symlink(&outside, at.join("c5")).expect("link");

            let taken = sweep_taking(&repo, &at, &|id| id == "c2", "c1");
            assert_eq!(taken, ["c1"]);
            assert!(!at.join("c1").exists());
            assert!(!repo.git.join("worktrees/c1").exists());
            assert!(at.join("c2/README").exists(), "a listed checkout was taken");
            assert!(repo.git.join("worktrees/c2").exists());
            assert!(at.join("c3/README").exists(), "a held checkout was taken");
            assert!(repo.git.join("worktrees/c3").exists());
            assert!(at.join("scratch").exists());
            for name in names {
                assert!(
                    at.join(name).exists(),
                    "a directory named {name}, which is not a checkout's name, was taken"
                );
            }
            assert!(
                at.join("c4").exists(),
                "a directory at another mode was taken"
            );
            assert!(outside.exists(), "a link was followed");
            assert!(std::fs::symlink_metadata(at.join("c5")).is_ok());

            drop(held);
            assert_eq!(sweep_taking(&repo, &at, &|id| id == "c2", "c3"), ["c3"]);

            let moved = repo.root.join("elsewhere.git");
            std::fs::rename(&repo.git, &moved).expect("moved");
            std::os::unix::fs::symlink(&moved, &repo.git).expect("link");
            assert!(sweep(&repo.git, &at, &|_| false).is_empty());
            assert!(at.join("c2/README").exists());
        }

        /// CHECKOUT-5: a number is read from a plain `c` and up to six digits and nothing else,
        /// whatever the entry is, over every directory given, and a directory that is a link or is
        /// not there holds none.
        #[test]
        #[expect(clippy::expect_used, reason = "a test fails by panicking")]
        fn the_highest_checkout_number_is_read_from_plain_names_only() {
            use crate::git::checkout::highest_number;
            let repo = Repo::new("checkout-highest");
            let first = repo.root.join("first");
            let second = repo.root.join("second");
            for name in [
                "c3", "c12", "c", "c9x", "c-5", "x99", "C77", "c1234567", "c+8", "c 8",
            ] {
                std::fs::create_dir_all(first.join(name)).expect("directory");
            }
            std::fs::create_dir_all(&second).expect("second");
            std::fs::write(second.join("c40"), "a file").expect("a file");
            let none = repo.root.join("none");

            assert_eq!(highest_number(&[&first]), Some(12));
            assert_eq!(highest_number(&[&first, &second, &none]), Some(40));
            assert_eq!(highest_number(&[&none]), None);
            assert_eq!(highest_number(&[]), None);
            #[cfg(unix)]
            {
                let big = repo.root.join("big");
                std::fs::create_dir_all(big.join("c99")).expect("directory");
                let link = repo.root.join("link");
                std::os::unix::fs::symlink(&big, &link).expect("link");
                assert_eq!(highest_number(&[&link]), None);
                assert_eq!(highest_number(&[&big]), Some(99));
            }
        }

        /// CHECKOUT-16: where nothing is removed, the checkouts to name are the plain numbered
        /// directories no record lists, by number and not by spelling, and nothing is removed.
        #[test]
        fn the_unlisted_checkouts_are_the_numbered_directories_no_record_lists() {
            use crate::git::checkout::unlisted;
            let repo = Repo::new("checkout-unlisted");
            let at = repo.root.join("checkouts");
            for name in ["c1", "c2", "c10", "c9", "scratch", "c", "cx", "c1x", "c-3"] {
                std::fs::create_dir_all(at.join(name)).expect("directory");
            }
            std::fs::write(at.join("c4"), "a file").expect("a file");
            #[cfg(unix)]
            {
                let outside = repo.root.join("outside");
                std::fs::create_dir_all(&outside).expect("outside");
                std::os::unix::fs::symlink(&outside, at.join("c5")).expect("link");
            }

            let named: Vec<String> = unlisted(&at, &|id| id == "c1")
                .into_iter()
                .map(|(id, path)| {
                    assert_eq!(path, at.join(&id), "the path is the directory's own");
                    id
                })
                .collect();
            assert_eq!(named, ["c2", "c9", "c10"]);
            assert!(at.join("c2").exists() && at.join("c10").exists());
            assert!(unlisted(&at.join("absent"), &|_| false).is_empty());
        }

        /// Removing only a checkout's entry takes `worktrees/<id>` and leaves the checkout's
        /// directory and every other entry, and refuses what [`remove`] refuses: an `id` that is not
        /// a plain name, and a `worktrees` that is a link.
        #[test]
        #[expect(clippy::expect_used, reason = "a test fails by panicking")]
        fn removing_only_an_entry_leaves_the_directory_and_the_other_entries() {
            use crate::git::checkout::remove_worktree_entry;
            let repo = Repo::new("checkout-entry-removed");
            let readme = repo.blob("hello\n");
            committed(&repo, &[("100644", "README", readme)]);
            repo.put("worktrees/other/gitdir", "/elsewhere/.git\n");
            made(&repo).expect("made");
            assert!(admin(&repo).exists());

            for id in ["", "../c1", "c1/x", "c 1"] {
                assert!(
                    remove_worktree_entry(&repo.git, id).is_err(),
                    "removed with the id {id:?}"
                );
            }
            assert!(admin(&repo).exists());

            remove_worktree_entry(&repo.git, "c1").expect("removed");
            assert!(!admin(&repo).exists());
            assert!(target(&repo).join("README").exists());
            assert!(repo.git.join("worktrees/other/gitdir").exists());
            remove_worktree_entry(&repo.git, "c1").expect("already gone");
        }

        #[cfg(unix)]
        #[test]
        #[expect(clippy::expect_used, reason = "a test fails by panicking")]
        fn removing_only_an_entry_goes_through_no_link() {
            use crate::git::checkout::remove_worktree_entry;
            let repo = Repo::new("checkout-entry-linked");
            let readme = repo.blob("hello\n");
            committed(&repo, &[("100644", "README", readme)]);
            made(&repo).expect("made");
            let elsewhere = repo.root.join("elsewhere");
            std::fs::rename(repo.git.join("worktrees"), &elsewhere).expect("moved");
            std::os::unix::fs::symlink(&elsewhere, repo.git.join("worktrees")).expect("link");

            assert_eq!(
                remove_worktree_entry(&repo.git, "c1").expect_err("linked"),
                Refused::Declined(Declined::Linked)
            );
            assert!(elsewhere.join("c1").exists());
        }

        #[cfg(unix)]
        #[test]
        fn removing_a_checkout_leaves_everything_where_worktrees_is_a_link() {
            use crate::git::checkout::remove;
            let repo = Repo::new("checkout-removed-linked");
            let readme = repo.blob("hello\n");
            committed(&repo, &[("100644", "README", readme)]);
            made(&repo).expect("made");
            let elsewhere = repo.root.join("elsewhere");
            std::fs::rename(repo.git.join("worktrees"), &elsewhere).expect("moved");
            std::os::unix::fs::symlink(&elsewhere, repo.git.join("worktrees")).expect("link");

            assert_eq!(
                remove(&repo.git, &target(&repo), "c1").expect_err("linked"),
                Refused::Declined(Declined::Linked)
            );
            assert!(target(&repo).join("README").exists());
            assert!(elsewhere.join("c1").exists());
        }

        /// Making a checkout starts no program the repository names: no hook and no
        /// fsmonitor runs, as they would under `git worktree add`.
        #[cfg(unix)]
        #[test]
        fn a_checkout_starts_no_program_the_repository_names() {
            use std::os::unix::fs::PermissionsExt;
            let repo = Repo::new("checkout-programs");
            let readme = repo.blob("hello\n");
            committed(&repo, &[("100644", "README", readme)]);
            let marker = repo.root.join("ran");
            let script = format!("#!/bin/sh\ntouch '{}'\n", marker.display());
            for hook in ["post-checkout", "reference-transaction"] {
                repo.put(&format!("hooks/{hook}"), &script);
                let path = repo.git.join("hooks").join(hook);
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .expect("runnable");
            }
            repo.put(
                "config",
                &format!(
                    "[core]\n\trepositoryformatversion = 0\n\tfsmonitor = {}\n",
                    repo.git.join("hooks/post-checkout").display()
                ),
            );
            made(&repo).expect("made");
            assert!(!marker.exists(), "a program the repository names was run");
        }

        #[cfg(unix)]
        fn git(dir: &Path, args: &[&str]) -> Option<std::process::Output> {
            std::process::Command::new("git")
                .args(args)
                .current_dir(dir)
                .env_remove("GIT_DIR")
                .env_remove("GIT_WORK_TREE")
                .env_remove("GIT_INDEX_FILE")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .output()
                .ok()
        }

        #[cfg(unix)]
        fn git_text(dir: &Path, args: &[&str]) -> String {
            let out = git(dir, args).expect("git ran");
            assert!(
                out.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8(out.stdout).expect("UTF-8")
        }

        /// git itself reads the checkout as a clean linked worktree, detached on HEAD's commit,
        /// with a withheld path absent but not deleted. Skipped, saying so, where git is not
        /// installed.
        #[cfg(unix)]
        #[test]
        fn git_reads_the_checkout_as_a_clean_detached_worktree() {
            let repo = Repo::new("checkout-git");
            if git(&repo.root, &["--version"]).is_none_or(|out| !out.status.success()) {
                eprintln!("git is not installed, so the checkout is not compared with git's own");
                return;
            }
            let readme = repo.blob("hello\n");
            let script = repo.blob("#!/bin/sh\necho hi\n");
            let link = repo.blob("README");
            let secret = repo.blob("token\n");
            let lib = repo.blob("pub fn f() {}\n");
            let src = repo.tree(&[("100644", "lib.rs", lib)]);
            let commit = committed(
                &repo,
                &[
                    ("100644", "README", readme),
                    ("100755", "run.sh", script),
                    ("120000", "link", link),
                    ("100644", "secret.txt", secret),
                    ("40000", "src", src),
                ],
            );
            made_with(&repo, &|path| path == "secret.txt", Bound::FIXED).expect("made");
            let out = target(&repo);

            let unrefreshed = git(&out, &["diff-files", "--quiet"]).expect("git ran");
            assert!(
                unrefreshed.status.success(),
                "git reads a file as changed before refreshing the index: {}",
                git_text(&out, &["diff-files", "--name-status"])
            );
            assert_eq!(git_text(&out, &["status", "--porcelain=v1", "-uall"]), "");
            assert_eq!(
                git_text(&out, &["ls-files", "-v", "secret.txt"]),
                "S secret.txt\n"
            );
            assert_eq!(
                git_text(&out, &["rev-parse", "HEAD"]),
                format!("{}\n", commit.to_hex())
            );
            let listed = git_text(&repo.root, &["worktree", "list", "--porcelain"]);
            let expected = format!(
                "worktree {}\nHEAD {}\ndetached\n",
                out.display(),
                commit.to_hex()
            );
            assert!(listed.contains(&expected), "{listed}");
            assert_eq!(
                git_text(&repo.root, &["worktree", "prune", "--dry-run", "--verbose"]),
                ""
            );
        }

        const MEGABYTE: u64 = 1 << 20;

        fn measured(dir: &Path) -> crate::git::checkout::Size {
            crate::git::checkout::size(dir, later())
        }

        /// Bytes no file system that compresses what it stores can make smaller.
        #[cfg(unix)]
        fn incompressible(len: u64) -> Vec<u8> {
            let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
            (0..len)
                .map(|_| {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    (state >> 24) as u8
                })
                .collect()
        }

        /// CHECKOUT-15. A checkout's size counts what is beneath it however deep, counts a file
        /// with two names once, and does not count what a link names, nor anything where a link
        /// stands in place of the checkout.
        #[cfg(unix)]
        #[test]
        fn a_checkout_is_measured_with_each_file_once_and_no_link_followed() {
            let repo = Repo::new("measured");
            let checkout = target(&repo);
            let deep = checkout.join("target/debug/deps");
            std::fs::create_dir_all(&deep).expect("deep");
            std::fs::write(deep.join("built"), incompressible(MEGABYTE)).expect("built");
            let once = measured(&checkout);
            assert!(once.whole, "{once:?}");
            assert!((MEGABYTE..2 * MEGABYTE).contains(&once.bytes), "{once:?}");

            std::fs::hard_link(deep.join("built"), checkout.join("target/debug/built"))
                .expect("linked");
            let outside = repo.root.join("outside");
            std::fs::create_dir_all(&outside).expect("outside");
            std::fs::write(outside.join("big"), incompressible(4 * MEGABYTE)).expect("big");
            std::os::unix::fs::symlink(outside.join("big"), checkout.join("big")).expect("link");
            std::os::unix::fs::symlink(&outside, checkout.join("dir")).expect("link");
            let linked = measured(&checkout);
            assert!(linked.whole, "{linked:?}");
            assert!(
                (MEGABYTE..2 * MEGABYTE).contains(&linked.bytes),
                "{linked:?}"
            );

            let in_place = repo.root.join("in-place");
            std::os::unix::fs::symlink(&outside, &in_place).expect("link");
            assert_eq!(
                measured(&in_place),
                crate::git::checkout::Size {
                    bytes: 0,
                    whole: false
                }
            );
        }

        /// CHECKOUT-15. Measuring that stops at its deadline, or a directory that cannot be read,
        /// gives a lower bound and says it is one.
        #[test]
        fn a_size_measuring_did_not_finish_is_a_lower_bound() {
            let repo = Repo::new("measuring-stopped");
            let checkout = target(&repo);
            std::fs::create_dir_all(&checkout).expect("checkout");
            std::fs::write(checkout.join("file"), "x").expect("file");
            assert!(measured(&checkout).whole);
            let stopped = crate::git::checkout::size(&checkout, Instant::now());
            assert!(!stopped.whole, "{stopped:?}");
            let missing = measured(&repo.root.join("gone"));
            assert_eq!(
                missing,
                crate::git::checkout::Size {
                    bytes: 0,
                    whole: false
                }
            );
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                let shut = checkout.join("shut");
                std::fs::create_dir(&shut).expect("shut");
                let mode = |mode| {
                    std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(mode))
                        .expect("mode");
                };
                mode(0o000);
                // A superuser reads it anyway, which leaves nothing to observe.
                let unreadable = std::fs::read_dir(&shut).is_err();
                let partial = measured(&checkout);
                mode(0o755);
                if unreadable {
                    assert!(!partial.whole, "{partial:?}");
                } else {
                    eprintln!(
                        "running as a superuser, so a directory that cannot be read is not tried"
                    );
                }
            }
        }

        /// CHECKOUT-15. A directory in a checkout that the walk listed as a directory, replaced
        /// with a link to a large directory outside before the walk lists it, is not measured, and
        /// the size says it is a lower bound. Rejects a listing of the joined path by name, which
        /// follows the link and counts the four megabytes outside as whole.
        #[cfg(unix)]
        #[test]
        #[expect(clippy::expect_used, reason = "a test fails by panicking")]
        fn a_directory_in_a_checkout_swapped_for_a_link_before_it_is_measured_is_not_counted() {
            let repo = Repo::new("measured-swap");
            let checkout = target(&repo);
            std::fs::create_dir_all(checkout.join("dir")).expect("dir");
            std::fs::write(checkout.join("dir/small"), "x").expect("small");
            let outside = repo.root.join("outside");
            std::fs::create_dir_all(&outside).expect("outside");
            std::fs::write(outside.join("big"), incompressible(4 * MEGABYTE)).expect("big");

            let at = checkout.clone();
            let target = outside.clone();
            let swapped = std::cell::Cell::new(false);
            let _held = crate::git::status::hold_listings(move |dir| {
                if dir == "dir" && !swapped.replace(true) {
                    std::fs::rename(at.join("dir"), at.join("dir.moved")).expect("moved");
                    std::os::unix::fs::symlink(&target, at.join("dir")).expect("link");
                }
            });
            let swapped = measured(&checkout);
            assert!(swapped.bytes < MEGABYTE, "{swapped:?}");
            assert!(!swapped.whole, "{swapped:?}");
        }

        /// CHECKOUT-18. A size is spelled in kilobytes, rounded up, under a megabyte, megabytes
        /// under a gigabyte and gigabytes from there, the unit chosen after rounding. A lower bound
        /// is spelled as the whole size is, since the words that mark one belong to the sentence.
        #[test]
        fn a_size_is_spelled_in_kilobytes_megabytes_or_gigabytes() {
            use crate::git::checkout::Size;
            let spelled = |bytes, whole| Size { bytes, whole }.said();
            assert_eq!(spelled(0, true), "0 KB");
            assert_eq!(spelled(4097, true), "5 KB");
            assert_eq!(spelled(MEGABYTE - 1024, true), "1023 KB");
            assert_eq!(spelled(MEGABYTE - 1, false), "1.0 MB");
            assert_eq!(spelled(MEGABYTE, true), "1.0 MB");
            assert_eq!(spelled(5 * MEGABYTE + 300 * 1024, true), "5.3 MB");
            assert_eq!(spelled(1023 * MEGABYTE, true), "1023.0 MB");
            assert_eq!(spelled(1023 * MEGABYTE + 900 * 1024, true), "1023.9 MB");
            assert_eq!(spelled(1024 * MEGABYTE - 50 * 1024, true), "1.0 GB");
            assert_eq!(spelled(1024 * MEGABYTE, true), "1.0 GB");
            assert_eq!(
                spelled(7 * 1024 * MEGABYTE + 512 * MEGABYTE, false),
                "7.5 GB"
            );
            assert_eq!(spelled(u64::MAX, true), "17179869184.0 GB");
        }

        /// CHECKOUT-15. Two sizes together are whole only where both are.
        #[test]
        fn two_sizes_together_are_whole_only_where_both_are() {
            use crate::git::checkout::Size;
            let size = |bytes, whole| Size { bytes, whole };
            assert_eq!(size(1, true).and(size(2, true)), size(3, true));
            assert_eq!(size(1, true).and(size(2, false)), size(3, false));
            assert_eq!(size(1, false).and(size(2, true)), size(3, false));
            assert_eq!(
                size(u64::MAX, true).and(size(2, true)),
                size(u64::MAX, true)
            );
        }
    }

    /// GIT-16: local branches, then remote-tracking ones, each with its commit, and the one HEAD
    /// names marked. A symbolic remote ref is shown as the branch it stands for. The faults it
    /// rejects are the mark on the wrong branch, remote branches left out or listed before local
    /// ones, and a symbolic ref shown as a commit.
    #[test]
    fn branches_lists_local_then_remote_branches_with_the_current_one_marked() {
        let h = history("branches");
        h.repo.point("refs/heads/feature", h.second);
        h.repo.point("refs/remotes/origin/main", h.first);
        h.repo.put(
            "refs/remotes/origin/HEAD",
            "ref: refs/remotes/origin/main\n",
        );
        let text = h.repo.ask(Query::Branches, None, None).unwrap().text;
        let lines: Vec<&str> = text.lines().collect();
        let short = |id: ObjectId| id.to_hex_with_len(SHORT).to_string();
        assert_eq!(lines.len(), 4, "{text}");
        assert!(
            lines[0].starts_with(&format!("  feature {}", short(h.second))),
            "{text}"
        );
        assert!(
            lines[1].starts_with(&format!("* main {}", short(h.third))),
            "{text}"
        );
        assert_eq!(lines[2], "  remotes/origin/HEAD -> origin/main", "{text}");
        assert!(
            lines[3].starts_with(&format!("  remotes/origin/main {}", short(h.first))),
            "{text}"
        );
        assert!(lines[1].ends_with("third"), "{text}");
    }

    /// GIT-16: a detached HEAD is shown first with its commit, and a branch with no commits yet is
    /// listed under the name HEAD gives it.
    #[test]
    fn branches_marks_a_detached_head_and_an_unborn_branch() {
        let h = history("branches-detached");
        h.repo.point("HEAD", h.second);
        let text = h.repo.ask(Query::Branches, None, None).unwrap().text;
        let first = text.lines().next().unwrap();
        assert!(
            first.starts_with(&format!(
                "* (HEAD detached at {})",
                h.second.to_hex_with_len(SHORT)
            )),
            "{text}"
        );
        assert!(text.contains("  main "), "{text}");

        let h = history("branches-unborn");
        h.repo.put("HEAD", "ref: refs/heads/fresh\n");
        let text = h.repo.ask(Query::Branches, None, None).unwrap().text;
        assert_eq!(text.lines().next(), Some("* fresh"), "{text}");
    }

    /// GIT-16: branches page by count and skip, and name the skip for the next page.
    #[test]
    fn branches_pages_by_count_and_skip() {
        let h = history("branches-pages");
        for n in 0..5 {
            h.repo.point(&format!("refs/heads/b{n}"), h.first);
        }
        let repository = h.repo.opened().unwrap();
        let mut asked = request(Query::Branches, None, None);
        asked.count = 2;
        let first = repository.answer(&asked, &|_| false).unwrap();
        assert_eq!(first.text.lines().count(), 2);
        assert_eq!(first.next, Some(2));
        asked.skip = 4;
        let last = repository.answer(&asked, &|_| false).unwrap();
        assert_eq!(last.text.lines().count(), 2, "{}", last.text);
        assert_eq!(last.next, None);
    }

    /// GIT-17: the full id, the kind, and for a commit its line; a tag names the tag object and its
    /// commit's line.
    #[test]
    fn resolve_names_the_id_kind_and_commit_a_revision_is() {
        let h = history("resolve");
        let text = h.repo.text(Query::Resolve, "main~1");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], format!("{} commit", h.second.to_hex()), "{text}");
        assert!(lines[1].ends_with("second"), "{text}");
        let text = h.repo.text(Query::Resolve, &h.readme.to_hex().to_string());
        assert_eq!(text.trim(), format!("{} blob", h.readme.to_hex()), "{text}");
    }

    /// GIT-17: HEAD says which branch it is on, or that it is detached, before its commit.
    #[test]
    fn resolve_of_head_names_the_branch_or_says_it_is_detached() {
        let h = history("resolve-head");
        let text = h.repo.text(Query::Resolve, "HEAD");
        assert_eq!(text.lines().next(), Some("HEAD is on main"), "{text}");
        assert_eq!(
            text.lines().nth(1),
            Some(format!("{} commit", h.third.to_hex()).as_str())
        );
        h.repo.point("HEAD", h.first);
        let text = h.repo.text(Query::Resolve, "HEAD");
        assert_eq!(text.lines().next(), Some("HEAD is detached"), "{text}");
    }

    /// GIT-17, GIT-5: resolve takes one revision and no path, and needs one.
    #[test]
    fn resolve_refuses_a_range_a_pair_and_a_path() {
        let h = history("resolve-refused");
        assert_eq!(
            h.repo.ask(Query::Resolve, Some("HEAD~1..HEAD"), None).err(),
            Some(Declined::TakesOne(
                Query::Resolve,
                "HEAD~1..HEAD".to_owned()
            ))
        );
        assert!(matches!(
            h.repo.ask(Query::Resolve, Some("HEAD main"), None),
            Err(Declined::PairIsForDiff(_))
        ));
        assert_eq!(
            h.repo.ask(Query::Resolve, Some("HEAD:README"), None).err(),
            Some(Declined::ResolveTakesNoPath)
        );
        assert_eq!(
            h.repo.ask(Query::Resolve, None, None).err(),
            Some(Declined::ResolveNeedsRevision)
        );
        assert_eq!(
            h.repo
                .ask(Query::Resolve, Some("HEAD"), Some("README"))
                .err(),
            Some(Declined::ListTakesNoPath(Query::Resolve))
        );
        for query in [Query::Branches, Query::Stashes] {
            assert_eq!(
                h.repo.ask(query, Some("HEAD"), None).err(),
                Some(Declined::ListTakesNoRevision(query))
            );
        }
    }

    /// A stash reflog of `entries`, each `(commit, message)`, oldest first as git writes it.
    fn stash(repo: &Repo, entries: &[(ObjectId, &str)]) {
        let zero = "0".repeat(40);
        let mut text = String::new();
        let mut old = zero.clone();
        for (commit, message) in entries {
            let new = commit.to_hex().to_string();
            text.push_str(&format!("{old} {new} t <t@t> {T1} +0000\t{message}\n"));
            old = new;
        }
        repo.put("logs/refs/stash", &text);
        if let Some((last, _)) = entries.last() {
            repo.point("refs/stash", *last);
        }
    }

    fn stashes_of(repo: &Repo) -> String {
        survey(&repo.git, Query::Stashes, later()).unwrap();
        Repository::open(&repo.git)
            .unwrap()
            .answer(&request(Query::Stashes, None, None), &|_| false)
            .unwrap()
            .text
    }

    /// GIT-18: entries newest first, each `stash@{n}`, its commit's line and its message.
    #[test]
    fn stashes_lists_the_entries_newest_first_as_git_stash_list_does() {
        let h = history("stashes");
        stash(
            &h.repo,
            &[
                (h.first, "On main: wip one"),
                (h.second, "WIP on main: two"),
            ],
        );
        let text = stashes_of(&h.repo);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2, "{text}");
        assert!(
            lines[0].starts_with(&format!("stash@{{0}} {}", h.second.to_hex_with_len(SHORT))),
            "{text}"
        );
        assert!(lines[0].ends_with("WIP on main: two"), "{text}");
        assert!(lines[1].starts_with("stash@{1} "), "{text}");
        assert!(lines[1].ends_with("On main: wip one"), "{text}");
    }

    /// GIT-18: a repository with no stash says so.
    #[test]
    fn a_repository_with_no_stash_says_so() {
        let h = history("stashes-none");
        assert_eq!(stashes_of(&h.repo).trim(), "(no stash)");
    }

    /// GIT-18: a line that is not an entry is counted and not listed.
    #[test]
    fn a_stash_line_of_another_shape_is_counted_and_not_listed() {
        let h = history("stashes-odd");
        stash(&h.repo, &[(h.first, "On main: kept")]);
        let path = h.repo.git.join("logs/refs/stash");
        let mut text = std::fs::read_to_string(&path).unwrap();
        text.push_str("not an entry\n");
        std::fs::write(&path, text).unwrap();
        let answer = stashes_of(&h.repo);
        assert_eq!(
            answer.lines().filter(|l| l.starts_with("stash@")).count(),
            1
        );
        assert!(answer.contains("1 line of the stash's reflog"), "{answer}");
    }

    /// GIT-18, GIT-2: the survey lists `logs/refs/stash` for stashes and for no other query, and a
    /// link at any part of its path refuses the repository. The faults it rejects are the reflog
    /// opened by another query, the file read without being on the list the trust map is held
    /// against, and a link followed to another file.
    #[test]
    fn survey_lists_the_stash_reflog_for_stashes_and_for_no_other_query() {
        let h = history("stashes-survey");
        stash(&h.repo, &[(h.first, "On main: one")]);
        let listed = |query| relative(&h.repo.git, &survey(&h.repo.git, query, later()).unwrap());
        assert!(listed(Query::Stashes).contains(&"logs/refs/stash".to_owned()));
        for query in [
            Query::Log,
            Query::Show,
            Query::Diff,
            Query::Tags,
            Query::Search,
            Query::Branches,
            Query::Resolve,
        ] {
            assert!(
                !listed(query).iter().any(|name| name.starts_with("logs/")),
                "{query:?} listed a reflog"
            );
        }
        #[cfg(unix)]
        {
            let h = history("stashes-linked");
            h.repo.put("elsewhere/stash", "x\n");
            std::fs::create_dir_all(h.repo.git.join("logs")).unwrap();
            std::os::unix::fs::symlink(h.repo.git.join("elsewhere"), h.repo.git.join("logs/refs"))
                .unwrap();
            assert_eq!(
                survey(&h.repo.git, Query::Stashes, later()).err(),
                Some(Declined::Linked)
            );
        }
    }
}
