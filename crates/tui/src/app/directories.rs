//! The directories a session works in: opening, closing and changing them, the checkouts it keeps,
//! and the ones a settings file names.

use super::*;

/// The trail of `/checkouts remove`: one event where `named`, the checkout asked for as the list
/// had it, is no longer in `now`, and nothing where it was kept or never listed (CHECKOUT-19).
pub(super) fn removal_trail(
    named: Option<&bravebot_agent::workspace::SessionCheckout>,
    now: &[bravebot_agent::workspace::SessionCheckout],
) -> Trail {
    let mut trail = Trail::new();
    if let Some(gone) = named.filter(|gone| !now.iter().any(|listed| listed.id == gone.id)) {
        bravebot_agent::workspace::record_checkout(
            &mut trail,
            bravebot_agent::workspace::Happened::Removed,
            &gone.path,
        );
    }
    trail
}

/// Remove checkout `id` of those the session keeps, asking first where the record shows something
/// was done in it (CHECKOUT-15). `ask` puts the question to the person and `remove` removes it.
///
/// Asked on the record alone. A checkout's status is not read, so a program that changed a file in
/// it is known only as a program having run there, and that is enough to ask.
pub(super) fn remove_checkout(
    session: &mut Session,
    kept: Vec<bravebot_agent::workspace::SessionCheckout>,
    id: &str,
    ask: impl FnOnce(&bravebot_agent::workspace::SessionCheckout) -> crate::confirm::Answer,
    remove: impl FnOnce(&str) -> Result<(), bravebot_agent::workspace::Unremoved>,
) {
    use bravebot_agent::workspace::Unremoved;
    let Some(listed) = kept.into_iter().find(|listed| listed.id == id) else {
        session.note_refused(t!(checkouts_no_such, id = id));
        return;
    };
    let path = listed.path.display().to_string();
    if listed.is_session_worktree() {
        session.note_refused(t!(checkouts_worked_from, id = id, path = &path));
        return;
    }
    if listed.worked_in && ask(&listed) != crate::confirm::Answer::Approve {
        session.note_refused(t!(checkouts_kept, id = id));
        return;
    }
    match remove(id) {
        Ok(()) => session.note_done(t!(checkouts_removed, id = id, path = &path)),
        Err(Unremoved::NoSuch) => session.note_refused(t!(checkouts_no_such, id = id)),
        Err(Unremoved::WorkedFrom) => {
            session.note_refused(t!(checkouts_worked_from, id = id, path = &path))
        }
        Err(Unremoved::Stuck) => {
            session.note_refused(t!(checkouts_not_removed, id = id, path = &path))
        }
    }
}

/// Open another directory and vouch for it, for the rest of this session.
///
/// Two things happen together, and both are needed. The workspace makes the directory reachable at
/// all, since an absolute path is refused otherwise. The trust map records that the user vouched
/// for it, which is what the write gates consult. Doing only the first would leave every write
/// there asking; doing only the second would leave a rule about files nothing can open.
///
/// The path recorded is the canonical one, not the name typed: `~/notes/../notes` and a symlink
/// both name a directory whose rules should be about where it actually is.
///
/// Session-scoped on purpose. `docs/specs/trust-map.md` is explicit that trust is not sticky per directory,
/// so a later session starts without this and is asked again. It does survive `--resume`, since
/// that restores the map its own user gave.
pub(super) fn add_directory(
    session: &mut Session,
    workspace: &mut Workspace,
    trust: &mut TrustStore,
    directory: &str,
) {
    if directory.is_empty() {
        session.note_refused(t!(session_add_dir_needs_a_path));
        return;
    }

    // The workspace refuses a name that is not absolute, and what `~` and a relative name mean is
    // the session's to say, so the name is made absolute here.
    let outcome = named_directory(
        workspace.root(),
        directory,
        bravebot_agent::home::profile().as_deref(),
    )
    .and_then(|named| workspace.add_directory(&named));
    session.adopt_workspace(workspace);
    match outcome {
        Ok(added) => {
            bravebot_config::add_writable_directory(added.clone());
            trust.trust(&bravebot_agent::workspace::key_of(&added));
            session.note_done(t!(
                session_directory_added,
                directory = added.display().to_string()
            ));
            if workspace.ends_checkouts(&added) {
                session.note(t!(
                    session_directory_ends_checkouts,
                    directory = added.display().to_string()
                ));
            }
        }
        Err(error) => session.note_refused(t!(
            session_directory_not_added,
            directory = directory,
            problem = error
        )),
    }
}

/// Close one directory `/add-dir` opened, and withdraw the trust it was opened with (TRUST-9).
///
/// Both halves go, because the person closing it is withdrawing the answer that allowed both: a
/// rule left behind would go on vouching for every file there that reaches a turn some other way,
/// and the session record would carry it into a resume. Says whether a directory closed, since
/// the record then has to be written again.
pub(super) fn close_directory(
    session: &mut Session,
    workspace: &mut Workspace,
    trust: &mut TrustStore,
    directory: &str,
) -> bool {
    if directory.is_empty() {
        session.note_refused(t!(session_close_dir_needs_a_path));
        return false;
    }
    let outcome = named_directory(
        workspace.root(),
        directory,
        bravebot_agent::home::profile().as_deref(),
    )
    .and_then(|named| workspace.close_added_directory(&named));
    session.adopt_workspace(workspace);
    match outcome {
        Ok(closed) => {
            bravebot_config::close_writable_directory(&closed);
            let directory = closed.display().to_string();
            // Where no trusted rule went, the directory answers as it did before the close, so
            // saying trust was withdrawn would tell the person something that did not happen.
            if trust.withdraw_trust(&bravebot_agent::workspace::key_of(&closed)) {
                session.note_done(t!(session_directory_withdrawn, directory = directory));
            } else {
                session.note_done(t!(session_directory_closed, directory = directory));
            }
            true
        }
        Err(error) => {
            session.note_refused(t!(
                session_directory_not_closed,
                directory = directory,
                problem = error
            ));
            false
        }
    }
}

/// Work somewhere else from now on, and vouch for it, for the rest of this session.
///
/// The primary root is what a relative path means, where commands run, and where `AGENTS.md` and
/// the project's skills are looked for, so moving it moves the whole of what the session is about.
/// Says whether it moved, since the session record has to move with it.
///
/// Three things happen together, and the order matters. The workspace moves, closing whatever
/// overlapped the new root. The trust map is re-spelled against the new root, so every rule the
/// session already held goes on saying what it said about the same files: a no given inside the
/// new directory is still a no, and a yes given for the old one does not become a yes for this
/// one. Only then is the new directory vouched for, which is the one thing this grants, and it is
/// granted for the same reason `/add-dir` grants it: a person typed the path themselves, and a
/// later decision replaces an earlier one.
///
/// Session-scoped like everything else the map holds. A later session in the directory the user
/// started in is asked the opening question there, exactly as it would have been.
///
/// The permission rules are read again for the new root, PERM-15: a rule granted for the old
/// checkout's file is not a rule anybody granted here, and this checkout's own `deny` rules are in
/// force from the first turn. What it proposes is put to the person through `ask`.
///
/// The answers to the credential question are dropped, TRUST-13: one about a file inside the old
/// root is remembered under its name from there, and from the new one that name is another file.
pub(super) fn change_directory(
    session: &mut Session,
    workspace: &mut Workspace,
    answers: &mut Answers,
    id: &str,
    directory: &str,
    ask: impl FnOnce(&[bravebot_agent::granted::Proposed], &mut String) -> Option<bool>,
) -> Changed {
    if directory.is_empty() {
        session.note_refused(t!(session_cd_needs_a_path));
        return Changed::Stayed;
    }

    // Against where the session is now, which is what changing directory means everywhere else: a
    // command that only took an absolute path would refuse `/cd crates/tui` and `/cd ..`, which are
    // the two ways anybody would think to say it.
    let moved = match named_directory(
        workspace.root(),
        directory,
        bravebot_agent::home::profile().as_deref(),
    )
    .and_then(|named| workspace.change_root(&named))
    {
        Ok(moved) => moved,
        Err(problem) => {
            session.note_refused(t!(
                session_directory_not_changed,
                directory = directory,
                problem = problem
            ));
            return Changed::Stayed;
        }
    };

    let Answers {
        trust,
        // Kept: an entry names the canonical directory it was vouched in, which the move does not
        // change, so it covers that tree and no other from anywhere.
        programs: _,
        servers,
        // Kept: it grants nothing.
        asked_about: _,
        exposed,
        rules,
    } = answers;
    *exposed = bravebot_core::credentials::Exposed::new();
    *trust = trust.rebased(
        std::path::Path::new(&bravebot_agent::workspace::key_of(&moved.root)),
        bravebot_agent::workspace::volume_case(&moved.root),
    );
    trust.trust(".");
    // The servers go, and LSP-5 is why: what a person approved was a server reading *that* tree,
    // and a set indexes the root it was built with. Kept across the move it would answer questions
    // about the new directory out of the old one's index, and resolve the paths it opens against a
    // root the session has left. Dropping it shuts the processes down, and the first question asked
    // here starts one for this directory with the person asked again.
    *servers = None;
    session.now_in_workspace(&moved.root);
    session.adopt_repository(crate::issue_link::Repository::of(&moved.root));
    session.adopt_workspace(workspace);
    // The project's own prompt directory is not named here: the loop settles it from this root and
    // this map on its next pass, before the next key reaches the box (CMD-17).
    // An MCP server is not a tree's, so it stays; answer 2 is about a project, so it moves.
    if let Some(mcp) = &session.servers.session {
        mcp.now_in_workspace(&moved.root);
    }
    session.note_done(t!(
        session_directory_changed,
        directory = moved.root.display().to_string()
    ));
    // Said one directory at a time, because each one is something the session could read a moment
    // ago and now cannot. A person is entitled to know which, and to open it again by name.
    for closed in &moved.closed {
        session.note(t!(
            session_directory_closed,
            directory = closed.display().to_string()
        ));
    }
    // And the watches armed in the directory left behind, for the reason the servers go: what a
    // person agreed to was a standing report about a file in *that* tree. Ended here rather than
    // left to the next look, which is up to five seconds away and would let a watch that has
    // already seen a change fire about a path this directory resolves elsewhere.
    session.end_watches_left_behind(&moved.root);
    // Asked, since the person who typed the path is here to answer, unless the mode in force answers
    // every question. Never resumed: no record holds an answer for a directory the session was not in.
    let whence = Whence::after_a_move(session.permission_mode());
    if rules.read_for(session, &moved.root, whence, id, ask) {
        Changed::Moved
    } else {
        Changed::Left
    }
}

/// What `/cd` did.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Changed {
    /// Nothing, because the path named nowhere the session could go.
    Stayed,
    /// Moved, under the new directory's rules.
    Moved,
    /// Moved, and the person asked to leave at the new directory's rules question.
    Left,
}

/// [`bravebot_agent::workspace::named_directory`], with a leading `~` expanded against `home`
/// first (TRUST-9): read first, so `~/notes` is the home directory's `notes`, and where no home
/// directory is known it is a name under the working directory, exactly as a name with no leading
/// `~` is, since the caller reads nothing else into it either. `home` is a parameter, rather than
/// read from [`bravebot_agent::home::profile`] here, so a test can hold it fixed; every real
/// caller passes that function's answer, so that a `~` somebody types and a `~` the planner writes
/// in a command line name the same file (CMDLINE-4). Two readings of the environment are two
/// answers waiting to differ.
///
/// `--add-dir`, a settings file's names, and `/cd`, `/add-dir` and `/add-dir close` here all take a
/// name against the working directory the same way, through the one implementation in
/// `bravebot-agent` (CLI-11, SHARE-001).
pub(super) fn named_directory(
    root: &std::path::Path,
    typed: &str,
    home: Option<&std::path::Path>,
) -> Result<String, bravebot_agent::WorkspaceError> {
    bravebot_agent::opening::named_directory(root, typed, home)
}

/// What becomes of the directories a settings file named, for a session that opened this way
/// ([`bravebot_agent::opening::named_directories`]).
pub(super) use bravebot_agent::opening::{Named, named_directories};

/// The directories the names in a settings file would open, in the order they were named.
///
/// Resolved before anything is asked, because what a person is shown has to be what they would be
/// granting: a name is canonicalized when it is opened, so `shared` pointing somewhere else opens
/// the tree at the other end of it, and a box showing the spelling would collect an answer to a
/// different question. A name that cannot be opened at all is said so rather than asked about, and
/// a path two layers both named is one request rather than the same question twice.
pub(super) fn named_to_open(
    session: &mut Session,
    workspace: &Workspace,
    named: &[String],
) -> Vec<String> {
    let resolved = bravebot_agent::opening::named_to_open(
        workspace,
        named,
        bravebot_agent::home::profile().as_deref(),
    );
    for (directory, problem) in resolved.refused {
        session.note_refused(t!(
            session_directory_not_added,
            directory = directory,
            problem = problem
        ));
    }
    resolved.paths
}

/// Open and vouch for each directory that was accepted, and nothing else.
///
/// Separated so the other half can be tested where it bites: a name nobody accepted leaves its
/// path as unreachable and as unvouched for as any other outside the workspace.
pub(super) fn open_named(
    session: &mut Session,
    workspace: &mut Workspace,
    trust: &mut TrustStore,
    accepted: &[String],
) {
    for directory in accepted {
        add_directory(session, workspace, trust, directory);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::path::PathBuf;

    /// WORKTREE-9: `/checkouts remove` refuses a session's own worktree (`w1`) immediately
    /// without invoking `ask` or `remove`, even when `worked_in` is true, and records the
    /// `checkouts_worked_from` refusal note in the transcript.
    #[test]
    fn remove_checkout_refuses_session_worktree_without_asking_or_removing() {
        let mut session = Session::new("none");
        let wt_path = PathBuf::from("/state/checkouts/key/w1");
        let kept = vec![bravebot_agent::workspace::SessionCheckout {
            id: "w1".into(),
            path: wt_path.clone(),
            commit: "0123456789abcdef0123456789abcdef01234567".into(),
            delegate: None,
            name: Some("topic".into()),
            worked_in: true,
            candidates: Default::default(),
            repository: PathBuf::from("/repo/.git"),
            size: None,
            applied: false,
            left_out: Vec::new(),
            identity: None,
        }];
        let asked = Cell::new(false);
        let removed = Cell::new(false);

        remove_checkout(
            &mut session,
            kept,
            "w1",
            |_| {
                asked.set(true);
                crate::confirm::Answer::Approve
            },
            |_| {
                removed.set(true);
                Ok(())
            },
        );

        assert!(!asked.get(), "remove_checkout must not ask for a worktree");
        assert!(!removed.get(), "remove_checkout must not remove a worktree");
        let expected = t!(
            checkouts_worked_from,
            id = "w1",
            path = &wt_path.display().to_string()
        );
        let said: Vec<String> = session
            .transcript
            .iter()
            .filter(|entry| {
                entry.speaker == crate::state::Speaker::System
                    && entry.tone == crate::state::Tone::Refused
            })
            .map(|entry| entry.text.clone())
            .collect();
        assert!(
            said.iter().any(|text| text == &expected),
            "expected checkouts_worked_from note ({expected:?}), got {said:?}"
        );
    }
}
