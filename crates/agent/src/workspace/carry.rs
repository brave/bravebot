//! Carrying the session's uncommitted changes into a checkout made for a delegate
//! ([CHECKOUT-23](../../../../docs/specs/checkouts.md#CHECKOUT-23)).
//!
//! The paths are the names the driver recorded for the writes the session made in the working
//! directory and the paths a status over it lists, which is read only where the map trusts all of
//! it. Each file goes from the working directory to the checkout as bytes the driver never holds,
//! and nothing here compares one file with another: whether a file differs from HEAD is the
//! status's to say, and the status is git's own algorithm over a tree the map vouches for.

use super::{CHECKOUT_FILE_CEILING, Workspace, locked};
use crate::beneath::Refused;
use crate::git::checkout::{Carry, carry, uncarry};
use bravebot_core::event::Sink;
use bravebot_core::policy::Policy;
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use std::time::Instant;

/// How much of the working directory's changes one checkout is given.
#[derive(Debug, Clone, Copy)]
pub struct CarryBound {
    /// The most files put into it and taken out of it together.
    pub files: usize,
    pub bytes: u64,
}

impl CarryBound {
    /// The bound every checkout is held to. A person's uncommitted changes are a few files, and a
    /// tree that has more is one whose status lists a build directory nobody ignored.
    pub const FIXED: CarryBound = CarryBound {
        files: 1_000,
        bytes: 64 * 1024 * 1024,
    };
}

/// Why a path the session changed was not carried into a checkout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotCarried {
    /// A deny rule covers reading it.
    Withheld,
    /// A link stands in its place or on the way to it in the working directory.
    Linked,
    /// It is not a file in the working directory, because it is gone or is a directory or a pipe.
    NotAFile,
    /// It is there and could not be opened or read.
    Unreadable,
    /// It was not the file the driver looked at when it opened it: something replaced it meanwhile.
    Replaced,
    /// It is over the ceiling on one file's size.
    TooLarge,
    /// Carrying it would give the checkout more files or bytes than its [`CarryBound`] allows.
    OverTheBound,
    /// A name on the way is one a checkout does not hold, which includes `.git`.
    Refused,
    /// A link, or a file or directory of another kind, stands in its place in the checkout.
    InTheWay,
    /// The checkout could not take it.
    Unwritable,
}

impl NotCarried {
    /// The driver's own sentence fragment, which names no byte of any file.
    pub fn describe(self) -> &'static str {
        match self {
            Self::Withheld => "a deny rule covers it",
            Self::Linked => "a link stands in its place or on the way to it",
            Self::NotAFile => "it is not a file in the working directory",
            Self::Unreadable => "it could not be read",
            Self::Replaced => "it was replaced while the checkout was being made",
            Self::TooLarge => "it is too large to carry",
            Self::OverTheBound => "carrying it would give the checkout more than one is allowed",
            Self::Refused => "its name is one a checkout does not hold",
            Self::InTheWay => "something of another kind stands in its place in the checkout",
            Self::Unwritable => "the checkout could not take it",
        }
    }
}

/// How the status over the working directory answered, which decides whether the paths it lists
/// were part of what was carried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusRead {
    /// It listed what it could, and left nothing out that it knows of.
    Complete,
    /// It left something out: a path a rule withholds, a file it did not compare, a conflict, a
    /// directory it did not open, or it was cut or ran out of time.
    Partial,
    /// It was not answered: a path in the tree is not trusted, a deny rule covers a file it reads,
    /// or the repository is one the driver does not read. Only the writes the driver recorded were
    /// carried.
    Declined,
}

/// What carrying the working directory's changes into a checkout did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Carried {
    /// The files put into the checkout, by the name the working directory has them under.
    pub written: Vec<String>,
    /// The files taken out of the checkout, because the status lists them as deleted.
    pub removed: Vec<String>,
    /// The paths named as changed and left as the checkout had them, each with why.
    pub left: Vec<(String, NotCarried)>,
    /// How many more paths were left because the checkout had been given as many files or bytes as
    /// its [`CarryBound`] allows, counted and not listed.
    pub past_the_bound: usize,
    pub status: StatusRead,
}

impl Carried {
    fn new(status: StatusRead) -> Self {
        Self {
            written: Vec::new(),
            removed: Vec::new(),
            left: Vec::new(),
            past_the_bound: 0,
            status,
        }
    }

    /// Whether anything in the checkout differs from HEAD's tree because of this.
    pub fn changed_anything(&self) -> bool {
        !self.written.is_empty() || !self.removed.is_empty()
    }
}

/// The paths a checkout is to be given and the status they came from, read once for a call that
/// starts several delegates.
#[derive(Debug, Clone)]
pub struct CarryPlan {
    /// The paths the driver recorded writes to, which are put first so a bound that is reached
    /// leaves out what only a status listed, in name order.
    recorded: Vec<String>,
    /// The paths only the status lists as changed, in name order.
    listed: Vec<String>,
    /// The paths the status lists as deleted that the working directory no longer holds.
    remove: BTreeSet<String>,
    status: StatusRead,
}

impl Workspace {
    /// The paths the session's uncommitted changes consist of: the names the driver recorded for
    /// writes to the working directory, and where a status over it is answered, the paths it lists
    /// (CHECKOUT-23).
    ///
    /// The status is answered on the terms of `read_git`'s (GIT-11): the map has to trust the whole
    /// working tree and `.git`, and no deny rule may cover a file it reads.
    pub fn plan_carry<S: Sink>(&self, policy: &mut Policy<'_, S>) -> CarryPlan {
        let mut open = opener(&self.root);
        let mut recorded: BTreeSet<String> = locked(&self.kept.working_writes)
            .last
            .keys()
            .cloned()
            .collect();
        let mut listed = BTreeSet::new();
        let mut remove = BTreeSet::new();
        let status = match self.working_status(policy) {
            Ok(listing) => {
                listed.extend(listing.changed);
                // A file written and then deleted is not there to carry, and is taken out of a
                // checkout that holds it from HEAD. A path the index lost and the working
                // directory still holds, which `git rm --cached` leaves, is listed as changed as
                // well and is carried, not taken out.
                for path in listing.removed {
                    match deleted(&open(Path::new(&path))) {
                        Deleted::Gone => {
                            recorded.remove(&path);
                            listed.remove(&path);
                            remove.insert(path);
                        }
                        Deleted::There => {
                            listed.insert(path);
                        }
                        Deleted::Unseen => {}
                    }
                }
                match listing.complete {
                    true => StatusRead::Complete,
                    false => StatusRead::Partial,
                }
            }
            Err(_) => StatusRead::Declined,
        };
        listed.retain(|path| !recorded.contains(path));
        CarryPlan {
            recorded: recorded.into_iter().collect(),
            listed: listed.into_iter().collect(),
            remove,
            status,
        }
    }

    /// Put the files of `plan` into `into`, the workspace of a checkout this one made, and take
    /// out of it the ones the status listed as deleted (CHECKOUT-23).
    ///
    /// The rules that label the checkout's paths are copied from the working directory's again, in
    /// the capture the bytes are copied in, so a file and the label its path has in the checkout
    /// belong to one state of the map: a file another run wrote in the working directory after the
    /// checkout was made is carried with the rule that write left, as an untrusted one is. The
    /// delegate has not started, so nothing in the checkout has been read or written. Deletions
    /// are made first, so a path that was a file and is now a directory, or the other way, is
    /// carried.
    ///
    /// A path is carried only where no deny rule covers reading it, nothing stands in its way, the
    /// file is a plain file under the ceiling on one file, and the checkout has not been given
    /// [`CarryBound`]'s files or bytes. Every other path is named in the answer with the reason,
    /// and the checkout keeps what HEAD has there. Nothing is asked of the person: every byte comes
    /// from a file the session may already read, goes to a checkout the driver made, and writes
    /// nothing into the working directory.
    pub fn carry_into<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
        plan: &CarryPlan,
        into: &Workspace,
        bound: CarryBound,
    ) -> Carried {
        let Some(info) = into.checkout() else {
            return Carried::new(plan.status);
        };
        // Shared with other readers and held against every effect, which is all the bytes and their
        // labels need to belong to one state of the map.
        let carried = policy.capture_files_shared(|policy| {
            policy.file_authority().copy_beneath("", info.key());
            let mut carried = Carried::new(plan.status);
            let mut open = opener(&self.root);
            let mut files = 0usize;
            let mut bytes = 0u64;
            for path in &plan.remove {
                if files >= bound.files {
                    carried.past_the_bound += 1;
                    continue;
                }
                match uncarry(info.path(), path) {
                    Ok(true) => {
                        files += 1;
                        carried.removed.push(path.clone());
                    }
                    Ok(false) => {}
                    Err(refused) => carried.left.push((path.clone(), why_not(refused))),
                }
            }
            for path in plan.recorded.iter().chain(&plan.listed) {
                if files >= bound.files || bytes >= bound.bytes {
                    carried.past_the_bound += 1;
                    continue;
                }
                match self.carry_one(policy, &mut open, info.path(), path, bound.bytes - bytes) {
                    Ok(size) => {
                        files += 1;
                        bytes += size;
                        carried.written.push(path.clone());
                    }
                    Err(why) => carried.left.push((path.clone(), why)),
                }
            }
            carried
        });
        info.set_carried(carried.clone());
        if carried.changed_anything() {
            super::record_checkout(policy.sink(), super::Happened::Carried, info.path());
        }
        carried
    }

    /// Copy the working directory's file at `relative`, opened with `open`, to the same place in
    /// the checkout at `target`, and answer how many bytes that was. `room` is how many more the
    /// checkout may be given.
    ///
    /// The kind, size and mode are the `fstat` of the descriptor the open answers, so the file
    /// judged is the file copied.
    fn carry_one<S: Sink>(
        &self,
        policy: &Policy<'_, S>,
        open: &mut dyn FnMut(&Path) -> Opened,
        target: &Path,
        relative: &str,
        room: u64,
    ) -> Result<u64, NotCarried> {
        let (mut file, seen) = open(Path::new(relative)).map_err(|refused| match refused {
            Refused::NotNormal => NotCarried::Refused,
            Refused::Missing => NotCarried::NotAFile,
            Refused::Unreadable(_) => NotCarried::Unreadable,
            Refused::Linked => NotCarried::Linked,
        })?;
        if !seen.is_file() {
            return Err(NotCarried::NotAFile);
        }
        if self.denies_in_repository(policy, ".", relative) {
            return Err(NotCarried::Withheld);
        }
        if seen.len() > CHECKOUT_FILE_CEILING {
            return Err(NotCarried::TooLarge);
        }
        if seen.len() > room {
            return Err(NotCarried::OverTheBound);
        }
        // Held to what was checked, in case the file has grown since it was looked at.
        let limit = room.min(CHECKOUT_FILE_CEILING);
        carry(target, relative, &mut file, runnable(&seen), limit).map_err(
            |refused| match refused {
                Carry::TooMuch if room < CHECKOUT_FILE_CEILING => NotCarried::OverTheBound,
                Carry::TooMuch => NotCarried::TooLarge,
                other => why_not(other),
            },
        )
    }

    /// The paths a status over the working directory lists, read on the terms `read_git` reads one
    /// (GIT-11) and labelled as one is: an answer that is not trusted is not given.
    fn working_status<S: Sink>(
        &self,
        policy: &mut Policy<'_, S>,
    ) -> Result<crate::git::Listing, crate::git::Declined> {
        use crate::git::Declined;
        // Exclusive: `observe_repository` emits the observation and a trail line inside this
        // closure, and a shared capture must emit nothing while it is held.
        policy.capture_files(|policy, _capture| {
            let deadline = Instant::now() + self.search_time;
            let query = crate::git::Query::Status;
            let (opened, read) = self.open_for_git(policy, ".", &self.root, query, deadline)?;
            let request = crate::git::Request {
                query,
                revision: None,
                path: None,
                count: crate::git::DEFAULT_COUNT,
                skip: 0,
                messages: false,
                offset: None,
                limit: None,
                pattern: None,
                since: None,
                until: None,
                every_untracked: true,
                beside: crate::tools::Beside::every(),
                deadline,
            };
            let withheld = |inside: &str| self.denies_in_repository(policy, ".", inside);
            let answer = opened.answer(&request, &withheld)?;
            let label = self
                .observe_git_answer(policy, ".", &read, &answer.shown, &[])
                .map_err(|_| Declined::Untrusted)?;
            if label.integrity != bravebot_core::Integrity::Trusted {
                return Err(Declined::UntrustedTree);
            }
            Ok(answer.listing.unwrap_or_default())
        })
    }
}

/// A file opened beneath the working directory and its `fstat`, or why it was not opened.
type Opened = Result<(std::fs::File, std::fs::Metadata), Refused>;

/// What stands at a path the status listed as deleted, as one open beneath the working directory
/// found it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Deleted {
    /// Nothing is there, or a directory stands where the file was: it is taken out of the checkout.
    Gone,
    /// A link stands in its place or on the way to it, or something that is there and is not a
    /// directory: it is carried, which names why it was not and leaves what HEAD has there.
    There,
    /// It could not be looked at, and is left alone.
    Unseen,
}

/// [`Deleted`] for what the open of a deleted path answered. The answer about whether it is gone is
/// the same walk's that would have read it, so a link swapped in on the way is not taken for an
/// absent file.
fn deleted(found: &Opened) -> Deleted {
    match found {
        Ok((_, found)) if found.is_dir() => Deleted::Gone,
        Err(Refused::Missing | Refused::NotNormal) => Deleted::Gone,
        Err(Refused::Unreadable(_)) => Deleted::Unseen,
        Ok(_) | Err(Refused::Linked) => Deleted::There,
    }
}

/// How a carry opens each path beneath `root`: beneath a descriptor held on `root` once, following
/// no link on the way or at the name. Where `root` cannot be held, no path is readable.
#[cfg(unix)]
fn opener(root: &Path) -> impl FnMut(&Path) -> Opened {
    let held = crate::beneath::hold(root).map_err(|error| error.kind());
    move |relative| match &held {
        Ok(held) => crate::beneath::open_in(held, relative),
        Err(kind) => Err(Refused::Unreadable(*kind)),
    }
}

/// On a platform other than Unix each name is checked by path and the file is opened by path, so a
/// link swapped in after the check is followed (CHECKOUT-23, Known costs "The open race is closed on
/// Unix alone").
#[cfg(not(unix))]
fn opener(root: &Path) -> impl FnMut(&Path) -> Opened + '_ {
    move |relative| crate::beneath::open(root, relative)
}

/// Why a path could not be walked to a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Walked {
    /// It holds a component that is not a plain name: `..`, a root or a prefix.
    NotNormal,
    /// Something on the way, or the path itself, is not there.
    Missing,
    /// Something on the way could not be looked at.
    Unreadable,
    /// A link stands on the way or at the end.
    Linked,
}

/// Walk `relative` down from `root` one name at a time, following no link, and answer the path and
/// what the last name is, as a `symlink_metadata` of it says.
///
/// Each name is checked by path, so a directory on the way that a program swaps for a link after
/// its check is followed by the next one. A carry opens through [`crate::beneath`] instead, and only
/// `read_checkout_file` still walks this way (#5494).
pub(super) fn walk_plain(
    root: &Path,
    relative: &str,
) -> Result<(PathBuf, std::fs::Metadata), Walked> {
    let mut at = root.to_path_buf();
    let mut last = None;
    for component in Path::new(relative).components() {
        let Component::Normal(part) = component else {
            return Err(Walked::NotNormal);
        };
        at.push(part);
        let found = std::fs::symlink_metadata(&at).map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory => Walked::Missing,
            _ => Walked::Unreadable,
        })?;
        if found.file_type().is_symlink() {
            return Err(Walked::Linked);
        }
        last = Some(found);
    }
    last.map(|found| (at, found)).ok_or(Walked::NotNormal)
}

fn why_not(refused: Carry) -> NotCarried {
    match refused {
        Carry::Name(_) => NotCarried::Refused,
        Carry::InTheWay => NotCarried::InTheWay,
        Carry::TooMuch => NotCarried::OverTheBound,
        Carry::Unwritable => NotCarried::Unwritable,
    }
}

/// Whether the owner may run the file, which is the bit git compares.
#[cfg(unix)]
fn runnable(found: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    found.permissions().mode() & 0o100 != 0
}

#[cfg(not(unix))]
fn runnable(_found: &std::fs::Metadata) -> bool {
    false
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    use bravebot_core::capability::{Capability, CapabilitySet};
    use bravebot_core::event::RecordingSink;
    use bravebot_core::policy::{ReleasePlan, Routing};

    /// A working directory holding `race/pivot/secret.txt` ("inside"), a directory beside it
    /// holding `secret.txt` ("outside"), which no carry may read, and an empty checkout.
    struct Trees {
        root: PathBuf,
        outside: PathBuf,
        checkout: PathBuf,
    }

    impl Trees {
        fn new(name: &str) -> Self {
            let made = Trees {
                root: crate::testutil::scratch_dir(&format!("carry-{name}")),
                outside: crate::testutil::scratch_dir(&format!("carry-{name}-outside")),
                checkout: crate::testutil::scratch_dir(&format!("carry-{name}-checkout")),
            };
            for directory in [&made.root, &made.outside, &made.checkout] {
                std::fs::remove_dir_all(directory).ok();
                std::fs::create_dir_all(directory).expect("scratch");
            }
            std::fs::create_dir_all(made.root.join("race/pivot")).expect("pivot");
            std::fs::write(made.root.join("race/pivot/secret.txt"), "inside").expect("inside");
            std::fs::write(made.outside.join("secret.txt"), "outside").expect("outside");
            made
        }

        /// Every file in the checkout, by its path there, with its text.
        fn checkout_files(&self) -> Vec<(PathBuf, String)> {
            fn walk(directory: &Path, found: &mut Vec<(PathBuf, String)>) {
                for entry in std::fs::read_dir(directory).expect("list") {
                    let path = entry.expect("entry").path();
                    let kind = std::fs::symlink_metadata(&path).expect("kind").file_type();
                    if kind.is_dir() {
                        walk(&path, found);
                    } else {
                        let text = std::fs::read_to_string(&path).unwrap_or_default();
                        found.push((path, text));
                    }
                }
            }
            let mut found = Vec::new();
            walk(&self.checkout, &mut found);
            found
        }
    }

    impl Drop for Trees {
        fn drop(&mut self) {
            for directory in [&self.root, &self.outside, &self.checkout] {
                std::fs::remove_dir_all(directory).ok();
            }
        }
    }

    /// Put a link to `target` where `place` is, moving what was there aside, as a program writing
    /// in the working directory could while a carry walks it.
    fn swap_for_link(place: &Path, target: &Path) {
        let mut aside = place.as_os_str().to_os_string();
        aside.push(".moved");
        std::fs::rename(place, &aside).expect("moved aside");
        std::os::unix::fs::symlink(target, place).expect("link");
    }

    /// A policy under which no deny rule covers anything, so the deny check is never what refuses.
    fn policy(sink: &mut RecordingSink) -> Policy<'_, RecordingSink> {
        let mut routing = Routing::new();
        routing.insert_trusted("task", "carry changes into a checkout");
        Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
            sink,
        )
        .expect("policy")
    }

    /// `carry_one` of `relative` from `trees.root` into `trees.checkout`, opening through beneath's
    /// walk with `swap` called before each name is opened, as the carry's own open does it.
    fn carry_swapping(
        trees: &Trees,
        relative: &str,
        swap: &mut dyn FnMut(&Path),
    ) -> Result<u64, NotCarried> {
        let workspace = Workspace::new(&trees.root).expect("workspace");
        let held = crate::beneath::hold(&trees.root).expect("held");
        let mut open = |relative: &Path| crate::beneath::walk_with(&held, relative, &mut *swap);
        let mut sink = RecordingSink::new();
        let policy = policy(&mut sink);
        workspace.carry_one(
            &policy,
            &mut open,
            &trees.checkout,
            relative,
            CHECKOUT_FILE_CEILING,
        )
    }

    /// CHECKOUT-23. The file a carry opens is the one its walk examined: a link put at the last name
    /// after the directory holding it was opened is refused as a link, and nothing reaches the
    /// checkout. A socket in the place is not taken for a file, and nothing there is not a file.
    ///
    /// Fails where the last name is opened without `O_NOFOLLOW`: the link is followed and "outside"
    /// is carried.
    #[test]
    fn a_file_put_in_the_place_since_the_walk_is_not_read() {
        let trees = Trees::new("last-swap");
        let file = trees.root.join("race/pivot/secret.txt");
        let answer = carry_swapping(&trees, "race/pivot/secret.txt", &mut |next| {
            if next == Path::new("race/pivot/secret.txt") {
                swap_for_link(&file, &trees.outside.join("secret.txt"));
            }
        });
        assert_eq!(answer, Err(NotCarried::Linked));
        assert_eq!(
            trees.checkout_files(),
            Vec::new(),
            "a file reached the checkout"
        );

        std::fs::remove_file(&file).expect("removed");
        let _socket = crate::testutil::socket_standing_at(&file);
        assert_eq!(
            carry_swapping(&trees, "race/pivot/secret.txt", &mut |_| {}),
            Err(NotCarried::Unreadable),
            "something that is not a file was taken for one"
        );
        std::fs::remove_file(&file).expect("removed");
        assert_eq!(
            carry_swapping(&trees, "race/pivot/secret.txt", &mut |_| {}),
            Err(NotCarried::NotAFile)
        );
        assert_eq!(trees.checkout_files(), Vec::new());

        // Untouched, the file is carried with the bytes the open answered.
        std::fs::write(&file, "inside").expect("again");
        assert_eq!(
            carry_swapping(&trees, "race/pivot/secret.txt", &mut |_| {}),
            Ok(6)
        );
        assert_eq!(
            trees.checkout_files(),
            vec![(
                trees.checkout.join("race/pivot/secret.txt"),
                "inside".into()
            )]
        );
    }

    /// CHECKOUT-23. A directory on the way that a program swaps for a link to a directory outside
    /// the working directory, after the walk opened the one above it and before it opens this one,
    /// is not followed: the path is not carried, it is named as reached through a link, and no byte
    /// from outside reaches the checkout, under any name.
    ///
    /// Fails where a directory on the way is opened without `O_NOFOLLOW`, as `walk_plain` and
    /// `open_seen` did by checking each name by path and then opening the whole path: the link is
    /// followed and "outside" is carried as `race/pivot/secret.txt`.
    #[test]
    fn a_directory_swapped_for_a_link_during_the_walk_carries_nothing_from_outside() {
        for (place, nested) in [("race", true), ("race/pivot", false)] {
            let trees = Trees::new("ancestor-swap");
            if nested {
                // `race` is swapped for a link to a directory that holds `pivot/secret.txt`.
                std::fs::create_dir(trees.outside.join("pivot")).expect("pivot");
                std::fs::write(trees.outside.join("pivot/secret.txt"), "outside").expect("file");
            }
            let answer = carry_swapping(&trees, "race/pivot/secret.txt", &mut |next| {
                if next == Path::new(place) {
                    swap_for_link(&trees.root.join(place), &trees.outside);
                }
            });
            assert_eq!(answer, Err(NotCarried::Linked), "{place}");
            let carried = trees.checkout_files();
            assert!(
                carried.iter().all(|(_, text)| !text.contains("outside")),
                "{place}: bytes from outside reached the checkout: {carried:?}"
            );
            assert_eq!(carried, Vec::new(), "{place}");
        }
    }

    /// CHECKOUT-23. A path the status lists as deleted is taken out of the checkout only where the
    /// walk that would have read it finds nothing there or a directory. Where the directory above it
    /// is swapped for a link to a directory without the file, during that walk, the path is not taken
    /// for gone: it is carried, which names it as reached through a link, and what HEAD has there is
    /// left in the checkout.
    ///
    /// Fails where a directory on the way is opened without `O_NOFOLLOW`, as `walk_plain` did by
    /// checking each name by path: the walk follows the link, finds no file, and answers gone.
    #[test]
    fn a_present_path_whose_directory_is_swapped_for_a_link_is_not_taken_for_gone() {
        let trees = Trees::new("plan-swap");
        let held = crate::beneath::hold(&trees.root).expect("held");
        let relative = Path::new("race/pivot/gone.txt");
        std::fs::write(trees.root.join(relative), "there").expect("there");
        let found = crate::beneath::walk_with(&held, relative, &mut |next| {
            if next == Path::new("race/pivot") {
                swap_for_link(&trees.root.join("race/pivot"), &trees.outside);
            }
        });
        assert_eq!(deleted(&found), Deleted::There);

        // Without a swap, the same walk tells a removed file from a present one.
        let trees = Trees::new("plan-plain");
        let held = crate::beneath::hold(&trees.root).expect("held");
        let open =
            |relative: &str| crate::beneath::walk_with(&held, Path::new(relative), &mut |_| {});
        assert_eq!(deleted(&open("race/pivot/gone.txt")), Deleted::Gone);
        assert_eq!(deleted(&open("race/pivot")), Deleted::Gone);
        assert_eq!(deleted(&open("race/pivot/secret.txt/under")), Deleted::Gone);
        assert_eq!(deleted(&open("race/pivot/secret.txt")), Deleted::There);
        std::os::unix::fs::symlink(&trees.outside, trees.root.join("race/link")).expect("link");
        assert_eq!(deleted(&open("race/link/missing.txt")), Deleted::There);
        assert_eq!(deleted(&open("race/link")), Deleted::There);
    }

    /// CHECKOUT-23. A walk follows no link, on the way or at the end, and takes only plain names.
    #[test]
    fn a_walk_refuses_a_link_wherever_it_stands() {
        use std::os::unix::fs::symlink;
        let root = crate::testutil::scratch_dir("carry-walk");
        let elsewhere = crate::testutil::scratch_dir("carry-walk-elsewhere");
        for directory in [&root, &elsewhere] {
            let _ = std::fs::remove_dir_all(directory);
            std::fs::create_dir_all(directory).expect("scratch");
        }
        std::fs::write(elsewhere.join("secret.txt"), "secret").expect("secret");
        std::fs::create_dir(root.join("real")).expect("real");
        std::fs::write(root.join("real/file.txt"), "file").expect("file");
        symlink(&elsewhere, root.join("via")).expect("link to a directory");
        symlink(elsewhere.join("secret.txt"), root.join("end.txt")).expect("link to a file");

        assert!(walk_plain(&root, "real/file.txt").is_ok());
        assert_eq!(
            walk_plain(&root, "via/secret.txt").unwrap_err(),
            Walked::Linked
        );
        assert_eq!(walk_plain(&root, "end.txt").unwrap_err(), Walked::Linked);
        assert_eq!(
            walk_plain(&root, "real/none.txt").unwrap_err(),
            Walked::Missing
        );
        assert_eq!(
            walk_plain(&root, "real/../real/file.txt").unwrap_err(),
            Walked::NotNormal
        );
        assert_eq!(walk_plain(&root, "").unwrap_err(), Walked::NotNormal);
        let _ = std::fs::remove_dir_all(root);
        let _ = std::fs::remove_dir_all(elsewhere);
    }
}
