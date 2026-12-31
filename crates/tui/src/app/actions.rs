//! What each [`Action`](super::Action) does once `event_loop` holds the session, the conversation
//! and the record: one method of [`Held`] for every arm that is more than a call.

use std::io;

use bravebot_agent::conversation::Conversation;
use bravebot_agent::lsp::LanguageServers;
use bravebot_agent::turn::{self, Task};
use bravebot_agent::{SessionScratch, Workspace};
use bravebot_config::{Config, Settings};
use bravebot_core::credentials::Exposed;
use bravebot_core::programs::{AskedAbout, TrustedPrograms};
use bravebot_core::trust::TrustStore;
use bravebot_i18n::t;
use bravebot_net::Egress;
use bravebot_session::audit::{Stamped, Trail};
use bravebot_session::sessions::Handle;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

use super::directories::{
    Changed, add_directory, change_directory, close_directory, removal_trail, remove_checkout,
};
use super::opening::{Answers, Beginning, clear_session, opening_trust, switch_session};
use super::records::{
    carry_out_hunks, list_rewind_points, open_the_record, rewind, rewind_point, save_compacted,
    with_standing,
};
use super::side_requests::{
    compact_animated, goal_check_animated, handoff_answered, handoff_refusal,
};
use super::turns::{Continued, Wrote, next_after_a_turn, run_turn_animated, whose_line};
use super::{
    BACKGROUND_LOSES, Ended, LayoutChange, RunSettings, Suggesting, Switch, branch_session,
    handed_to_the_background, left_behind, opened_scratch, record_to_resume, run_command,
    status_report, suggest_next,
};
use crate::state::{Attached, AttachedImage, Servers, Session};

type Tty = Terminal<CrosstermBackend<io::Stdout>>;

/// The locals `event_loop` keeps from its startup, borrowed for one pass of its loop.
///
/// Borrowed rather than owned, so the locals stay bound in `Begun`'s field order and drop in the
/// reverse of it. A struct holding them would drop them in its declaration order, which is the
/// order `event_loop` creates them in.
///
/// A method that moves the conversation or an answer into a call that can fail leaves an empty
/// one behind when it does. That is safe because `event_loop` returns the error and the session
/// is never read again.
pub(super) struct Held<'a> {
    pub(super) session: &'a mut Session,
    pub(super) conversation: &'a mut Conversation,
    pub(super) stored: &'a mut Handle,
    pub(super) answers: &'a mut Answers,
    pub(super) workspace: &'a mut Workspace,
    pub(super) scratch: &'a mut Option<SessionScratch>,
    pub(super) settings: &'a Settings,
    pub(super) run_settings: &'a RunSettings,
}

/// What a turn is lent for its length: the conversation and every answer it can change.
pub(super) struct Lent {
    pub(super) conversation: Conversation,
    pub(super) trust: TrustStore,
    pub(super) programs: TrustedPrograms,
    pub(super) servers: Option<LanguageServers>,
    pub(super) asked_about: AskedAbout,
    pub(super) exposed: Exposed,
}

impl Held<'_> {
    /// Move the conversation and the answers a turn changes out of the session. Empty ones stand
    /// in until [`Held::take_back`] puts back what the turn returns.
    pub(super) fn lend(&mut self) -> Lent {
        Lent {
            conversation: std::mem::take(self.conversation),
            trust: std::mem::replace(
                &mut self.answers.trust,
                TrustStore::new(self.workspace.root()),
            ),
            programs: std::mem::take(&mut self.answers.programs),
            servers: self.answers.servers.take(),
            asked_about: std::mem::take(&mut self.answers.asked_about),
            exposed: std::mem::take(&mut self.answers.exposed),
        }
    }

    /// Carry out a click on a file path: show the lines of the file under a call, or say that the
    /// name is not one the session reads (MOUSE-42).
    pub(super) fn preview_file(&mut self, path: &crate::text_links::PathRef) {
        let trail = crate::file_preview::show(
            self.session,
            self.workspace,
            &self.answers.trust,
            &self.answers.rules.permissions,
            path,
        );
        if !trail.events().is_empty() {
            self.stored.append_audit(self.session.turns, trail.events());
        }
    }

    /// Carry out a click with ctrl held on a file path: open the file in the person's editor at the
    /// line the path gave, or say that the name is not a file the session reads (MOUSE-43).
    ///
    /// Resolved as a preview is, so a name that climbs out or leads out is refused, and not by the
    /// person's `deny` rules: bravebot reads nothing here, and the editor is the person's own.
    pub(super) fn edit_file(
        &mut self,
        terminal: &mut Tty,
        path: &crate::text_links::PathRef,
    ) -> io::Result<()> {
        let Some(file) = self.file_to_edit(path) else {
            return Ok(());
        };
        super::terminal::open_file_in_editor(terminal, self.session, &file, path.line, path.column)
    }

    /// The file a click with ctrl held on `path` opens, as the absolute path the file tools reach it
    /// at, or `None` after saying that the name is not a file the session reads, without repeating
    /// it. No `deny` rule is asked: the editor is the person's own program.
    pub(super) fn file_to_edit(
        &mut self,
        path: &crate::text_links::PathRef,
    ) -> Option<std::path::PathBuf> {
        let file = self.workspace.file_named(&path.path);
        if file.is_none() {
            self.session.note(t!(session_path_not_a_file));
        }
        file
    }

    /// Put back what a turn returned, and hand on the events it recorded.
    pub(super) fn take_back(&mut self, continued: Continued) -> Vec<Stamped> {
        // Taken apart with no `..`, so an answer a turn learns to remember does not build until it
        // has a place in `answers`, where `/cd`, `/clear`, `/branch`, `/undo` and `/rewind` decide
        // it.
        let Continued {
            conversation,
            trust,
            programs,
            servers,
            asked_about,
            exposed,
            events,
        } = continued;
        *self.conversation = conversation;
        self.answers.trust = trust;
        self.answers.programs = programs;
        self.answers.servers = servers;
        self.answers.asked_about = asked_about;
        self.answers.exposed = exposed;
        events
    }

    /// Save after each turn so the session can resume even if the terminal closes unexpectedly.
    pub(super) fn save_turn(&mut self, prompt: &str, history_start: usize, events: &[Stamped]) {
        self.session.record_turn(history_start, self.conversation);
        self.session
            .rewind
            .keep_backups(self.workspace.take_backups());
        // Each completed request counts even if the turn later failed or stopped (SESSION-42).
        self.stored.set_served(self.session.attributed().to_vec());
        self.save(prompt);
        self.stored.append_audit(self.session.turns, events);
    }

    /// Write the session's record under `title`, with everything the record holds.
    pub(super) fn save(&mut self, title: &str) {
        with_standing(
            self.session,
            self.conversation,
            &self.answers.trust,
            &self.answers.programs,
            self.workspace,
            |standing| self.stored.save(title, standing),
        );
    }

    /// Run `ask` with the confirmer a restore puts its question to: the terminal, under the mode in
    /// force now, as a write is (PERM-9). A restore that lands on a protected name is asked of the
    /// person at the keyboard, who is there because they typed the command.
    pub(super) fn asking_about_a_restore<R>(
        &mut self,
        terminal: &mut Tty,
        ask: impl FnOnce(&mut Self, &mut dyn bravebot_agent::confirm::Confirmer) -> R,
    ) -> R {
        let permission_mode = self.session.live_permission_mode();
        let auto_vetting = self.session.auto_vetting();
        let mut asking =
            crate::confirm::TerminalConfirmer::new(terminal, self.session.wheel_rows());
        let mut confirmer =
            bravebot_agent::Confining::new(&mut asking, permission_mode, auto_vetting);
        ask(self, &mut confirmer)
    }

    /// Put the session back to where it stood `steps` turns ago, for `/undo` and `/rewind`.
    pub(super) fn rewind_steps(
        &mut self,
        confirmer: &mut dyn bravebot_agent::confirm::Confirmer,
        steps: usize,
    ) {
        let (trust, programs, language_servers) = self.answers.what_a_rewind_takes_back();
        rewind(
            self.session,
            self.conversation,
            trust,
            programs,
            self.stored,
            self.workspace,
            language_servers,
            confirmer,
            steps,
        );
    }

    pub(super) fn rewind_command(
        &mut self,
        confirmer: &mut dyn bravebot_agent::confirm::Confirmer,
        turns: &str,
    ) {
        if turns.is_empty() {
            list_rewind_points(self.session);
        } else {
            match turns.parse::<usize>() {
                Ok(steps) if steps > 0 => self.rewind_steps(confirmer, steps),
                // A run of digits too large for `usize` is a number past what any session
                // remembers, not a non-number: `rewind_steps` only ever compares `steps`
                // against how many points the stack holds, so the furthest-back value takes
                // the same "no further" path `/rewind 4` over three turns does.
                Err(e) if *e.kind() == std::num::IntErrorKind::PosOverflow => {
                    self.rewind_steps(confirmer, usize::MAX)
                }
                _ => self.session.note(t!(session_rewind_needs_a_number)),
            }
        }
    }

    /// Carry out `/hunks`: list the hunks of the last turn, or put one back, and keep the audit and
    /// the record.
    ///
    /// A write that failed leaves its path distrusted, and a record that kept the map as the last
    /// turn ended would trust a half-written file again on a resume, so the record is written again
    /// when the map changed. Nothing is appended to the audit when no gate was passed, and nothing
    /// is saved where there is no record to keep, as with closing a directory.
    pub(super) fn hunks_command(
        &mut self,
        confirmer: &mut dyn bravebot_agent::confirm::Confirmer,
        argument: &str,
    ) {
        let (trust, programs, language_servers) = self.answers.what_a_rewind_takes_back();
        carry_out_hunks(
            self.session,
            self.conversation,
            self.stored,
            self.workspace,
            trust,
            programs,
            language_servers,
            confirmer,
            argument,
        );
    }

    pub(super) fn add_directory_command(&mut self, directory: &str) {
        // The snapshot holds a trust map without this directory's rule in it, while the
        // directory itself would stay open.
        self.session.rewind.close();
        add_directory(
            self.session,
            self.workspace,
            &mut self.answers.trust,
            directory,
        );
    }

    pub(super) fn close_directory_command(&mut self, directory: &str) {
        if close_directory(
            self.session,
            self.workspace,
            &mut self.answers.trust,
            directory,
        ) {
            // The snapshot holds a trust map with this directory's rule in it, while the
            // directory itself would stay closed.
            self.session.rewind.close();
            // Written now rather than at the end of the next turn: a session that closed
            // a directory and then quit would otherwise resume with it open and trusted.
            // Wherever a record is on disk, which a rewind to before the first turn can
            // leave, and not only once a turn has been had.
            if self.session.turns > 0 || self.stored.resumable().is_some() {
                let title = self.stored.title().to_string();
                self.save(&title);
            }
        }
    }

    /// The session left behind, where the person asked to leave at the new directory's rules question.
    pub(super) fn change_directory_command(
        &mut self,
        config: &mut Config,
        directory: &str,
        ask: impl FnOnce(&[bravebot_agent::granted::Proposed], &mut String) -> Option<bool>,
    ) -> Option<Ended> {
        // The record moves with the working directory, so the snapshot describes a
        // session that is no longer written where it was.
        self.session.rewind.close();
        let changed = change_directory(
            self.session,
            self.workspace,
            self.answers,
            self.stored.id(),
            directory,
            ask,
        );
        if changed == Changed::Moved {
            self.session
                .note_confirmed_directory(self.workspace.root().to_path_buf());
        }
        if changed != Changed::Stayed {
            // The project's saved model and level are read again for the new directory, by the rules
            // the session's start applied to the first one. A model that changes with them brings
            // its own window and level support, so the roster is asked about it.
            let model_before =
                super::models::model_in_force(self.session.model(), config).to_string();
            self.session.reload_project_overrides(self.settings, config);
            if super::models::model_in_force(self.session.model(), config) != model_before {
                super::models::ask_again_about_the_model_in_force(self.session, config);
            }
            with_standing(
                self.session,
                self.conversation,
                &self.answers.trust,
                &self.answers.programs,
                self.workspace,
                |standing| self.stored.move_to(self.workspace.root(), standing),
            );
        }
        // After the move, so the session picked up again is picked up where it went.
        (changed == Changed::Left).then(|| {
            super::voice::end_voice_into(self.session, self.stored);
            left_behind(self.stored)
        })
    }

    /// How the session ends, where `/bg` handed it to a background process.
    pub(super) fn background(&mut self) -> Option<Ended> {
        match handed_to_the_background(
            self.session,
            self.stored.to_resume(),
            BACKGROUND_LOSES.get().map(String::as_str),
            bravebot_config::sandbox::in_force().mode,
            bravebot_core::incognito::engaged(),
        ) {
            Ok(ended) => {
                super::voice::end_voice_into(self.session, self.stored);
                Some(ended)
            }
            Err(refused) => {
                self.session.note(refused);
                None
            }
        }
    }

    pub(super) fn branch(&mut self, name: &str) {
        // And a directory of its own, as a session carrying on from another is given one
        // (TRUST-15): the old one goes with the session that wrote in it.
        if branch_session(
            self.session,
            self.stored,
            self.conversation,
            self.answers,
            self.workspace,
            &self.workspace.session_checkouts(),
            name,
        ) {
            *self.scratch = opened_scratch(self.session, self.workspace);
        }
    }

    /// The session it leaves behind, where `/resume` chose a record to switch to.
    pub(super) fn resume(
        &mut self,
        servers: &mut Servers,
        switch: &mut Option<Switch>,
        typed: &str,
    ) -> Option<Ended> {
        let record =
            record_to_resume(self.session, self.workspace.root(), self.stored.id(), typed)?;
        super::voice::end_voice_into(self.session, self.stored);
        *switch = Some(switch_session(
            self.session,
            self.workspace,
            servers,
            record,
        ));
        Some(left_behind(self.stored))
    }

    pub(super) fn leave_for_layout(
        &mut self,
        servers: &mut Servers,
        layout: crate::layout::Layout,
    ) -> (LayoutChange, Ended) {
        super::voice::end_voice_into(self.session, self.stored);
        super::hand_the_session_back(self.session, self.workspace, servers);
        let change = LayoutChange {
            layout,
            workspace: self.session.workspace_to_leave_with(self.workspace.clone()),
            sandbox: self.session.sandbox().clone(),
        };
        (change, left_behind(self.stored))
    }

    pub(super) fn status(&mut self, config: &Config) {
        let report = status_report(
            self.session,
            self.stored,
            self.workspace,
            self.scratch.as_ref().map(SessionScratch::path),
            config,
            Some((&self.answers.trust, &self.answers.programs)),
        );
        self.session.report(report);
    }

    pub(super) fn forget_trust_command(&mut self) {
        // This session's map is left as it is: the answer it began with was given, and
        // what is withdrawn is the next session's. /clear begins one now, and it asks.
        self.session.note(super::forget_trust(
            bravebot_agent::home::directory().as_deref(),
            self.workspace.root(),
        ));
    }

    /// Arm a standing watch on the path a person typed after `/watch`.
    ///
    /// The first look is taken through the same gate as every later look in the event loop, so a
    /// path is judged at arming as it is at every pass: reached inside the workspace, and outside
    /// it only under bypass in a trusted project (FSWATCH-7, FSWATCH-12). A typed path is the
    /// person's own choice of file, so no read is promoted for it.
    pub(super) fn arm_watch_command(&mut self, path: &str) {
        // A `~` spelled out, so a later look from a moved working directory reads the same path.
        let path = self.workspace.expanded(path);
        // A path already watched under any spelling arms nothing new, and takes no second look.
        if let Some(number) = self.session.watch_on(self.workspace, &path) {
            self.session
                .note(t!(watch_already, number = number, path = path.as_str()));
            return;
        }
        if self.workspace.names_something_else(&path) {
            self.session
                .note(t!(watch_refused_directory, path = path.as_str()));
            return;
        }
        let looked = bravebot_agent::tools::look_at_a_watch(
            self.workspace,
            &self.session.live_permission_mode(),
            &self.answers.trust,
            &path,
            self.workspace.root(),
        );
        self.session
            .arm_watch_by_person(&path, self.workspace.root(), looked);
    }

    pub(super) fn reach(&mut self, argument: &str) {
        let home = bravebot_agent::home::directory();
        let profile = bravebot_agent::home::profile();
        let paths = bravebot_agent::reach::requested_paths_command(self.workspace, argument);
        self.session.note(match home.as_deref() {
            _ if paths.is_some() => paths.unwrap_or_default(),
            Some(home) => bravebot_agent::reach::command(
                &bravebot_agent::reach::Typed {
                    home,
                    profile: profile.as_deref(),
                    session: self.stored.id(),
                    directory: self.workspace.root(),
                    today: &bravebot_agent::reach::today(),
                },
                argument,
            ),
            None => t!(reach_refused_no_home).to_string(),
        });
    }

    pub(super) fn mcp(&mut self, terminal: &mut Tty, argument: &str, skip_permissions: bool) {
        let wheel_rows = self.session.wheel_rows();
        crate::mcp_command::run(
            self.session,
            self.settings,
            self.workspace.root(),
            argument,
            match skip_permissions {
                true => bravebot_agent::servers::Asking::Bypass,
                false => bravebot_agent::servers::Asking::Person,
            },
            &mut crate::mcp_command::TerminalAsker {
                terminal,
                wheel_rows,
            },
        );
    }

    /// `/plugin`, then what the interface read from the plugins before it ran is brought up to date
    /// in `watching` and the session's answers ([`super::plugin_command`]).
    pub(super) fn plugin(
        &mut self,
        terminal: &mut Tty,
        opened_in: &std::path::Path,
        argument: &str,
        watching: &mut Option<bravebot_agent::hooks::Watching>,
    ) {
        let home = bravebot_agent::home::directory();
        // What a session finds today, so the prompt marks a name a higher-ranked source takes.
        let catalogue = bravebot_agent::skills::resolved(
            self.workspace,
            home.as_deref(),
            self.recorded_trust(),
            self.answers.rules.permissions.clone(),
            &mut Trail::new(),
        );
        let definitions = bravebot_agent::agents::resolved(
            self.workspace,
            home.as_deref(),
            self.recorded_trust(),
            self.answers.rules.permissions.clone(),
            &mut Trail::new(),
        );
        let wheel_rows = self.session.wheel_rows();
        super::plugin_command(
            self.session,
            home.as_deref(),
            self.workspace.root(),
            opened_in,
            argument,
            &mut crate::plugin_command::TerminalAsker {
                terminal,
                wheel_rows,
                catalogue: &catalogue,
                definitions: &definitions,
            },
            watching,
        );
    }

    pub(super) fn list_checkouts(&mut self) {
        let mut branches = std::collections::BTreeMap::new();
        self.session
            .report_checkouts(&self.workspace.session_checkouts(), |checkout| {
                branches
                    .entry(checkout.repository.clone())
                    .or_insert_with(|| {
                        crate::checkouts_command::Branches::read(&checkout.repository)
                    })
                    .pushed(&checkout.id)
            });
        self.session
            .report_unlisted_checkouts(&bravebot_session::sessions::unlisted_checkouts(
                self.workspace,
            ));
    }

    pub(super) fn list_memories(&mut self) {
        self.list_memories_in(bravebot_agent::home::directory().as_deref());
    }

    /// `/memory withdraw <name>` and `/memory restore <name>` (MEMORY-15): record the change in
    /// the state directory and say so. The typed command is the person's answer, and the other
    /// command takes the change back.
    pub(super) fn withdraw_memory_command(&mut self, name: &str, withdrawing: bool) {
        let home = bravebot_agent::home::directory();
        let writable = bravebot_agent::home::writable();
        self.withdraw_memory_in(home.as_deref(), writable.as_deref(), name, withdrawing);
    }

    /// The body of [`Self::withdraw_memory_command`] for a state directory `home` that is read and
    /// a `writable` one that is written.
    ///
    /// The name is checked against what the listing shows before anything is recorded, so only a
    /// memory this session's definitions keep can be recorded.
    pub(super) fn withdraw_memory_in(
        &mut self,
        home: Option<&std::path::Path>,
        writable: Option<&std::path::Path>,
        name: &str,
        withdrawing: bool,
    ) {
        if self.listed_memory(home, name).is_none() {
            return;
        }
        let Some(writable) = writable else {
            self.session.note(match home {
                Some(_) => t!(memory_withdraw_incognito),
                None => t!(memory_withdraw_no_home),
            });
            return;
        };
        let withdrawn = bravebot_agent::memory::is_withdrawn(self.workspace, Some(writable), name);
        if !withdrawing && !withdrawn {
            self.session
                .note(t!(memory_restore_not_withdrawn, name = name));
            return;
        }
        let recorded = match withdrawing {
            true => bravebot_agent::memory::withdraw(self.workspace, writable, name),
            false => bravebot_agent::memory::restore(self.workspace, writable, name),
        };
        self.session.note(match (recorded.is_ok(), withdrawing) {
            (false, _) => t!(memory_withdraw_failed, name = name),
            (true, true) => t!(memory_withdraw_done, name = name),
            (true, false) => t!(memory_restore_done, name = name),
        });
    }

    /// `/memory show <name>` (MEMORY-17): the records of that memory holding on `as_of`, today
    /// where none is given, written to the transcript for the person.
    pub(super) fn show_memory_command(&mut self, name: &str, as_of: Option<&str>) {
        self.show_memory_in(bravebot_agent::home::directory().as_deref(), name, as_of);
    }

    /// The body of [`Self::show_memory_command`] for a state directory `home`.
    pub(super) fn show_memory_in(
        &mut self,
        home: Option<&std::path::Path>,
        name: &str,
        as_of: Option<&str>,
    ) {
        let Some(listed) = self.listed_memory(home, name) else {
            return;
        };
        let person = bravebot_agent::memory::records::Person {
            workspace: self.workspace,
            home,
            permissions: self.answers.rules.permissions.clone(),
        };
        match person.show(&self.answers.trust, &listed) {
            Ok(parsed) => {
                let date =
                    as_of.map_or_else(bravebot_agent::memory::records::today, str::to_string);
                self.session.report_memory_records(name, &date, &parsed);
            }
            Err(refusal) => self.session.report_memory_refusal(&listed, None, refusal),
        }
    }

    /// `/memory delete <name> <number>` (MEMORY-17): show the record, ask, and mark it deleted.
    pub(super) fn delete_memory_record_command(
        &mut self,
        terminal: &mut Tty,
        name: &str,
        id: usize,
    ) {
        let home = bravebot_agent::home::directory();
        let wheel_rows = self.session.wheel_rows();
        self.delete_memory_record_in(home.as_deref(), name, id, |chosen| {
            crate::confirm::ask_delete_record(terminal, wheel_rows, name, &chosen.record)
        });
    }

    /// The body of [`Self::delete_memory_record_command`] for a state directory `home`, with the
    /// question put by `ask`. The typed command names the record and only a yes to it writes.
    pub(super) fn delete_memory_record_in(
        &mut self,
        home: Option<&std::path::Path>,
        name: &str,
        id: usize,
        ask: impl FnOnce(&bravebot_agent::memory::records::Chosen) -> crate::confirm::Answer,
    ) {
        let Some(listed) = self.listed_memory(home, name) else {
            return;
        };
        let person = bravebot_agent::memory::records::Person {
            workspace: self.workspace,
            home,
            permissions: self.answers.rules.permissions.clone(),
        };
        let chosen = match person.choose(&self.answers.trust, &listed, id) {
            Ok(chosen) => chosen,
            Err(refusal) => {
                self.session
                    .report_memory_refusal(&listed, Some(id), refusal);
                return;
            }
        };
        if ask(&chosen) != crate::confirm::Answer::Approve {
            self.session
                .note_refused(t!(memory_delete_kept, id = id.to_string(), name = name));
            return;
        }
        let mut trail = Trail::new();
        match person.delete(&self.answers.trust, &listed, &chosen, &mut trail) {
            Ok(trust) => {
                self.answers.trust = trust;
                // A point taken before this holds the file without the line, so rewinding to
                // it would undo the deletion.
                self.session.rewind.close();
                // Written now, for the record holds the points too and a resumed session
                // would be handed them back.
                if self.session.turns > 0 || self.stored.resumable().is_some() {
                    let title = self.stored.title().to_string();
                    self.save(&title);
                }
                let path = bravebot_agent::confirm::shown_path(&listed.path);
                self.session.note_done(t!(
                    memory_delete_done,
                    id = id.to_string(),
                    name = name,
                    path = path
                ));
            }
            Err(refusal) => self
                .session
                .report_memory_refusal(&listed, Some(id), refusal),
        }
        // The write is the person's own. Left in the workspace, the next turn would take the
        // backup as its own and `/undo` of that turn would revert the deletion.
        let _ = self.workspace.take_backups();
        self.stored.append_audit(self.session.turns, trail.events());
    }

    /// The memory `name` as the listing shows it, saying so where no definition loaded here keeps
    /// one of that name.
    fn listed_memory(
        &mut self,
        home: Option<&std::path::Path>,
        name: &str,
    ) -> Option<bravebot_agent::memory::Listed> {
        let (memories, _) = bravebot_agent::agents::memories_with_left(
            self.workspace,
            home,
            &self.answers.trust,
            self.answers.rules.permissions.clone(),
            &mut Trail::new(),
        );
        let listed = memories.into_iter().find(|listed| listed.name == name);
        if listed.is_none() {
            self.session.note(t!(memory_withdraw_unknown, name = name));
        }
        listed
    }

    /// `/memory` for a state directory `home`: each memory, the definitions left without one in
    /// the home directory, and the rule files, from one reading of the definitions (MEMORY-12).
    pub(super) fn list_memories_in(&mut self, home: Option<&std::path::Path>) {
        let (memories, left) = bravebot_agent::agents::memories_with_left(
            self.workspace,
            home,
            &self.answers.trust,
            self.answers.rules.permissions.clone(),
            &mut Trail::new(),
        );
        self.session.report_memories(&memories);
        self.session.report_memories_left(&left);
        let own = bravebot_agent::agents::project_rules_file(
            self.workspace,
            self.recorded_trust(),
            self.answers.rules.permissions.clone(),
        );
        let overview = home.map(|home| {
            bravebot_agent::recall::overview::overview(
                home,
                self.workspace,
                self.workspace_trusted(),
                own.as_deref(),
            )
        });
        self.session.report_recall(&overview.unwrap_or_default());
    }

    /// Whether the working directory is trusted as a turn decides it: by the session's map with
    /// the record of untrusted memories applied, asked the way `Policy::trusts_path` asks it. That
    /// asks the map for `trust_key(".")` unrooted, which is what this does, so the project a
    /// listing names is the project a turn would.
    fn workspace_trusted(&self) -> bool {
        self.workspace.is_trusted_in(&self.recorded_trust())
    }

    /// `/procedures`: what it says goes on the person's screen and into no turn (PROCMEM-5).
    pub(super) fn procedures_command(&mut self, config: &Config, argument: &str) {
        let trusted = self.workspace_trusted();
        for line in crate::procedures_command::run(
            config.procedure_memory,
            bravebot_agent::home::directory().as_deref(),
            bravebot_agent::home::writable().is_some(),
            self.workspace,
            trusted,
            argument,
        ) {
            self.session.note(line);
        }
    }

    /// The session's map with the record of untrusted memories applied, as a turn starts from it.
    fn recorded_trust(&self) -> TrustStore {
        bravebot_agent::memory::with_recorded(
            &self.answers.trust,
            self.workspace,
            bravebot_agent::home::directory().as_deref(),
        )
    }

    pub(super) fn remove_checkout_command(&mut self, terminal: &mut Tty, id: &str) {
        let kept = self.workspace.session_checkouts();
        let named = kept.iter().find(|listed| listed.id == id).cloned();
        let wheel_rows = self.session.wheel_rows();
        remove_checkout(
            self.session,
            kept,
            id,
            |listed| crate::confirm::ask_remove_checkout(terminal, wheel_rows, listed),
            |id| {
                self.workspace
                    .remove_session_checkout(id, &mut self.answers.trust)
            },
        );
        let removal = removal_trail(named.as_ref(), &self.workspace.session_checkouts());
        self.stored
            .append_audit(self.session.turns, removal.events());
    }

    pub(super) fn apply_checkout(
        &mut self,
        terminal: &mut Tty,
        config: &Config,
        id: &str,
        paths: &[String],
    ) {
        // The person's own typing is the request, so no turn is run: each file goes
        // through the write gate and is put to them, whatever the map would have said
        // (CHECKOUT-14).
        let permission_mode = self.session.live_permission_mode();
        let task = Task::new(format!("/checkouts apply {id}"))
            .with_home(bravebot_agent::home::directory())
            .with_profile(bravebot_agent::home::profile())
            .with_cache(bravebot_agent::home::cache())
            // No request is made here, and a task is in the session of the person that typed it all
            // the same, so one that came to make a request would not be a session of its own.
            .in_account_session(self.session.account_session().clone())
            .remembering(Some(self.stored.id().to_string()))
            .with_permissions(self.answers.rules.permissions.clone())
            .with_permission_mode(permission_mode.clone())
            .with_auto_vetting(self.session.auto_vetting())
            .with_quarantine_off(self.session.quarantine_off())
            .with_deadlines(bravebot_agent::exec::Deadlines::from_settings(
                self.settings,
            ));
        let mut trail = Trail::new();
        // Ctrl-C at one of the questions leaves the files not yet asked about where they are.
        let cancel = bravebot_core::cancel::Cancel::new();
        let mut asking =
            crate::confirm::TerminalConfirmer::new(terminal, self.session.wheel_rows())
                .stopping(cancel.clone());
        let mut confirmer =
            bravebot_agent::Confining::new(&mut asking, permission_mode, task.auto_vetting);
        // A turn discards these before it opens its point, and the journal keeps only the first
        // copy of a path, so anything left over would stand in for what this apply replaces.
        let _ = self.workspace.take_backups();
        let mut written = false;
        match turn::apply_checkout_asked_for(
            config,
            &Egress::new(),
            self.workspace,
            &task,
            id,
            paths,
            &mut confirmer,
            &mut trail,
            self.answers.trust.clone(),
            &cancel,
        ) {
            Ok(done) => {
                self.answers.trust = done.trust;
                let heading = match done.applied {
                    true => t!(checkouts_applied, id = id),
                    false => t!(checkouts_not_applied, id = id),
                };
                self.session.note(format!("{heading}\n{}", done.text));
                written = done.applied;
            }
            Err(_)
                if !self
                    .workspace
                    .session_checkouts()
                    .iter()
                    .any(|kept| kept.id == id) =>
            {
                self.session.note(t!(checkouts_no_such, id = id))
            }
            Err(refusal) => self.session.note(refusal),
        }
        // What was written joins the newest point, for `/undo` (CHECKOUT-17). A write that failed
        // took a copy too, so this does not turn on whether one is reported as written.
        let backups = self.workspace.take_backups();
        if !backups.is_empty() && !self.session.rewind.add_backups(backups) {
            self.session.note(t!(checkouts_applied_not_rewound));
        }
        self.stored.append_audit(self.session.turns, trail.events());
        // The record holds the point and the map, both of which the apply may have changed.
        if written && self.session.turns > 0 {
            let title = self.stored.title().to_string();
            self.save(&title);
        }
    }

    pub(super) fn compact(
        &mut self,
        terminal: &mut Tty,
        config: &Config,
        focus: &str,
    ) -> io::Result<()> {
        // The snapshot holds the conversation as it was before it was shortened.
        self.session.rewind.close();
        let (shortened, events) = compact_animated(
            terminal,
            self.session,
            config,
            std::mem::take(self.conversation),
            &self.answers.trust,
            focus,
            self.workspace,
        )?;
        *self.conversation = shortened;
        save_compacted(
            self.session,
            self.stored,
            self.conversation,
            &self.answers.trust,
            &self.answers.programs,
            self.workspace,
            &events,
        );
        Ok(())
    }

    pub(super) fn aside(
        &mut self,
        terminal: &mut Tty,
        config: &Config,
        question: &str,
        pasted: &[AttachedImage],
        attached: &[Attached],
    ) -> io::Result<()> {
        if question.is_empty() {
            self.session.note(t!(btw_needs_a_question));
            return Ok(());
        }
        self.ask_aside(terminal, config, question, false, pasted, attached)
    }

    pub(super) fn recap(&mut self, terminal: &mut Tty, config: &Config) -> io::Result<()> {
        self.session.away.recapped();
        self.ask_aside(terminal, config, "", true, &[], &[])
    }

    fn ask_aside(
        &mut self,
        terminal: &mut Tty,
        config: &Config,
        question: &str,
        recap: bool,
        pasted: &[AttachedImage],
        attached: &[Attached],
    ) -> io::Result<()> {
        // The snapshot holds the spend and the timing as they were before the turn,
        // and an aside is charged to that turn: rewinding to it would un-charge a
        // request that really went out. The same reason `/compact` closes it.
        self.session.rewind.close();
        let events = super::aside_animated(
            terminal,
            self.session,
            config,
            self.conversation,
            &mut self.answers.trust,
            question,
            recap,
            pasted,
            attached,
            self.workspace,
        )?;

        // Written now rather than at the end of the next turn, for the reason a
        // compaction is: the aside is the change, and a session that asked something
        // and then slept should resume with the answer still there.
        self.record_the_aside(&events);
        Ok(())
    }

    /// Write the record the aside changed, and the trail of the gates it passed, once the session
    /// has had a turn.
    ///
    /// Nothing yet where no turn has been had, as everywhere else that writes outside a turn: a
    /// session opened and abandoned should leave no record, and a question asked before the first
    /// prompt was asked over an empty exchange.
    pub(super) fn record_the_aside(&mut self, events: &[Stamped]) {
        if self.session.turns > 0 {
            let title = self.stored.title().to_string();
            self.save(&title);
            self.stored.append_audit(self.session.turns, events);
        }
    }

    /// Run a recipe, as `/workflow run <name> [name=value]` asks (RECIPE-14).
    pub(super) fn workflow(
        &mut self,
        terminal: &mut Tty,
        config: &Config,
        rest: &str,
    ) -> io::Result<()> {
        let home = bravebot_agent::home::directory();
        match workflow_request(rest, home.as_deref(), self.workspace) {
            Ok(request) => {
                let task = request.line();
                self.plan_run(terminal, config, &task, &[], &[], Some(request))
            }
            Err(refused) => {
                self.session.note(refused);
                Ok(())
            }
        }
    }

    pub(super) fn manifest(
        &mut self,
        terminal: &mut Tty,
        config: &Config,
        task: &str,
        pasted: &[AttachedImage],
        attached: &[Attached],
    ) -> io::Result<()> {
        if task.is_empty() {
            self.session.note(t!(manifest_needs_a_task));
            Ok(())
        } else {
            self.plan_run(terminal, config, task, pasted, attached, None)
        }
    }

    /// A manifest run started from this session: one a planner plans, or a recipe's.
    fn plan_run(
        &mut self,
        terminal: &mut Tty,
        config: &Config,
        task: &str,
        pasted: &[AttachedImage],
        attached: &[Attached],
        recipe: Option<bravebot_agent::recipe::Request>,
    ) -> io::Result<()> {
        {
            // The snapshot holds the spend and the timing as they were before the turn,
            // and this run is charged to that turn, exactly as an aside is: rewinding to
            // it would un-charge requests that really went out, and steps that really
            // wrote to the tree are not something the rewind window covers.
            self.session.rewind.close();
            let events = super::manifest_animated(
                terminal,
                self.session,
                config,
                self.workspace,
                task,
                recipe,
                pasted,
                attached,
                &mut self.answers.trust,
                &self.answers.rules.permissions,
                self.run_settings,
            )?;

            // Taken off the workspace rather than kept for anything: a run is not a turn of
            // this conversation, and `rewind.close` above already shut the window
            // that could have rewound to one, so nothing will put these back. What the
            // drain is for is the *next* turn, which takes whatever the workspace is
            // holding as its own. Left here, the run's writes would be attributed to that
            // turn and `/undo` on it would revert them.
            let _ = self.workspace.take_backups();

            // The session's own record, written for the reason an aside's is: the run is
            // the change, and a session that started one and then slept should resume
            // with the note saying where it went still in the transcript. The run's own
            // record is a separate file that `manifest_animated` already wrote.
            with_standing(
                self.session,
                self.conversation,
                &self.answers.trust,
                &self.answers.programs,
                self.workspace,
                |standing| crate::manifest_run::save_session(self.stored, standing, &events),
            );
        }
        Ok(())
    }

    /// `/clear`, or with a `brief` a handoff, which begins the new session with that first prompt.
    ///
    /// The session left behind, where one of the questions the new session opens with ended it.
    pub(super) fn clear(&mut self, terminal: &mut Tty, brief: Option<String>) -> Option<Ended> {
        // What a handoff adds to a clear is the link back to the session it came from and a
        // first prompt, and what it takes away is nothing: the file decisions, the
        // permissions and the quarantine are asked about again below, as after `/clear`.
        let source = match brief {
            Some(_) => self.stored.to_resume().map(|r| r.id),
            None => None,
        };
        // The call belongs to the session being left: its stop line and last words go to that
        // record, and the new session begins with no call running.
        super::voice::end_voice_into(self.session, self.stored);
        (*self.conversation, *self.stored) = clear_session(
            self.session,
            self.workspace,
            brief.as_ref().and(source.as_deref()),
        );
        // Where this map came from decides nothing further: a directory a settings file
        // named was opened by an answer the cleared session's user gave, and it closed
        // with that session rather than carrying into this one.
        let Some((fresh, whence)) = opening_trust(
            terminal,
            self.session,
            self.workspace.root(),
            Beginning::New,
            self.stored.id(),
        ) else {
            return Some(left_behind(self.stored));
        };
        self.answers.trust = fresh;
        // And the rules a new session opens with, for the root it is in: the grants the
        // cleared session installed were answered by its user, and the files may have
        // changed since. Where the person already granted a rule the record says so, and
        // nothing is asked twice.
        if !self.answers.rules.read_for(
            self.session,
            self.workspace.root(),
            whence,
            self.stored.id(),
            |asking, carried| crate::trust_prompt::ask_granted(terminal, asking, carried),
        ) {
            return Some(left_behind(self.stored));
        }
        // An answer that was not written ended with the cleared session, so it is asked again.
        if let Err(ended) = super::ask_about_shared_skills(
            self.session,
            self.workspace,
            whence,
            self.stored,
            |directory, record, carried| {
                crate::trust_prompt::ask_shared_skills(terminal, directory, record, carried)
            },
        ) {
            return Some(ended);
        }
        self.answers.forget_what_was_agreed();
        // And a new directory, since nothing in the old one outlives the session that
        // wrote it. The old one is removed either way: what the cleared context wrote is
        // not something the session after it should find lying there.
        *self.scratch = opened_scratch(self.session, self.workspace);
        // Last, once everything the new session is asked has been answered: the next pass
        // of the loop sends it as the person's own line.
        if let Some(brief) = brief {
            self.session.hand_over(brief);
        }
        None
    }

    pub(super) fn commit_message(
        &mut self,
        terminal: &mut Tty,
        config: &Config,
        asked: &crate::commit_message_command::Asked,
    ) -> io::Result<()> {
        // Closed for the reason an aside closes it: the request is charged to a turn the snapshot
        // predates.
        self.session.rewind.close();
        let (done, events) = super::commit_message_animated(
            terminal,
            self.session,
            config,
            &self.answers.trust,
            asked,
            self.workspace,
        )?;
        if self.session.turns > 0 {
            self.stored.append_audit(self.session.turns, &events);
        }
        super::commit_message_answered(self.session, done);
        Ok(())
    }

    pub(super) fn handoff(
        &mut self,
        terminal: &mut Tty,
        config: &Config,
        goal: &str,
    ) -> io::Result<()> {
        if let Some(refusal) =
            handoff_refusal(goal, self.session.turns, self.stored.to_resume().is_some())
        {
            self.session.note(refusal);
        } else {
            // Closed for the reason an aside closes it: the request is charged to a turn
            // the snapshot predates.
            self.session.rewind.close();
            // Owned values taken before the request, so what the goal says later in the request
            // does not change what crosses (GOAL-7). Nothing in the goal is changed.
            let snapshot = bravebot_agent::aside::GoalSnapshot::of(self.session.goal());
            let (done, events) = super::ask_animated(
                terminal,
                self.session,
                config,
                self.conversation,
                &mut self.answers.trust,
                "",
                false,
                Some(super::Writing::Brief(goal)),
                &[],
                &[],
                self.workspace,
            )?;
            self.stored.append_audit(self.session.turns, &events);
            handoff_answered(self.session, goal, snapshot.as_ref(), done);
        }
        Ok(())
    }

    /// Rewrite the line in the box to be more specific, and put the rewrite in the box (INPUT-48).
    ///
    /// Asked beside the work, as a brief is: the conversation is read and not written to, the cost
    /// is charged to the session and the request's trail is kept. Nothing is sent to the turn loop,
    /// since what comes back is a line the person reads and edits before Enter makes it a turn.
    pub(super) fn enhance(
        &mut self,
        terminal: &mut Tty,
        config: &Config,
        line: &str,
        draft: &str,
    ) -> io::Result<()> {
        // Closed for the reason an aside closes it: the request is charged to a turn the snapshot
        // predates.
        self.session.rewind.close();
        let (done, events) = super::ask_animated(
            terminal,
            self.session,
            config,
            self.conversation,
            &mut self.answers.trust,
            "",
            false,
            Some(super::Writing::Enhancement(draft)),
            &[],
            &[],
            self.workspace,
        )?;
        // Nothing yet where no turn has been had, as for a question beside the work: a session
        // opened and abandoned leaves no record.
        if self.session.turns > 0 {
            self.stored.append_audit(self.session.turns, &events);
        }
        super::enhance_answered(self.session, line, done);
        Ok(())
    }

    /// Send `prompt` and every turn that follows it before the person is next asked anything.
    ///
    /// Returns the request for a suggestion of what to send next, where one went out.
    pub(super) fn submit(
        &mut self,
        terminal: &mut Tty,
        config: &mut Config,
        prompt: String,
    ) -> io::Result<Option<Suggesting>> {
        let whose = whose_line(self.session);
        self.submit_with_author(terminal, config, prompt, whose)
    }

    /// Send `prompt` with an explicit author (`Wrote::TheDriver` for non-person sources such as
    /// voice-delegated tasks so `@path` in the model's words does not vouch for a file).
    pub(super) fn submit_with_author(
        &mut self,
        terminal: &mut Tty,
        config: &mut Config,
        prompt: String,
        whose: Wrote,
    ) -> io::Result<Option<Suggesting>> {
        // A prompt sent while this one was running goes when it ends, in the order it was
        // typed, and so does anything typed during that one. Looping here rather than
        // going back round the outer loop keeps a queued prompt from waiting on a key
        // press that nobody is there to make.
        // Whatever was offered is not the next prompt any more. An answer still on its way
        // is for a state that has passed, and is dropped when the chain's own request
        // replaces it below.
        self.session.dismiss_suggestion();
        let mut sending = Some((prompt, whose));
        while let Some((prompt, wrote)) = sending {
            if !self.address_the_bot_before_the_turn(config, &prompt, wrote) {
                break;
            }
            // The line the person typed goes to the voice model too, as their own words. The
            // condition is who wrote the line and whether a voice session is live, never text the
            // voice provider sent.
            super::voice::say_typed_to_voice(self.session, &prompt, wrote);
            // Here as well as at the top of the outer loop, which no turn in this chain
            // goes back round until the last one ends.
            self.session.keep_awake();
            let history_start = self.conversation.recounted().len();
            // With the record's rules, which the turn about to run will read: without them a
            // yes this turn gives to a recorded memory would outlive rewinding past it.
            let recorded = bravebot_agent::memory::with_recorded(
                &self.answers.trust,
                self.workspace,
                bravebot_agent::home::directory().as_deref(),
            );
            let point = rewind_point(
                self.session,
                self.conversation,
                &recorded,
                &self.answers.programs,
                self.stored,
            );
            let _ = self.workspace.take_backups();
            self.session.rewind.open(point, prompt.clone());
            self.session.rewind.bind_coverage(self.workspace);

            // After the rewind point took `was_wrote`, so rewinding past this turn still removes
            // the record.
            open_the_record(
                self.session,
                self.conversation,
                self.stored,
                &self.answers.trust,
                &self.answers.programs,
                self.workspace,
                &prompt,
            );

            // Everything the session holds is lent for the turn and taken back: a turn that
            // writes untrusted data into a trusted path records that, and the next turn must
            // honour it; a turn that has been had is a turn the next one can be asked about;
            // a server somebody approved answers the next question without asking again;
            // and a run prompt already read is what tells the next one to name a settings
            // file instead of a key.
            let Lent {
                conversation,
                trust,
                programs,
                servers,
                asked_about,
                exposed,
            } = self.lend();
            let continued = run_turn_animated(
                terminal,
                self.session,
                config,
                self.workspace,
                self.scratch.as_ref().map(SessionScratch::path),
                &prompt,
                wrote,
                conversation,
                trust,
                programs,
                servers,
                asked_about,
                exposed,
                &self.answers.rules.permissions,
                self.run_settings,
                self.settings,
                self.stored,
            )?;
            let events = self.take_back(continued);

            self.save_turn(&prompt, history_start, &events);
            self.record_a_finished_bot_turn(&prompt);

            sending = next_after_a_turn(self.session, |session| {
                let (carrying_on, checked) = goal_check_animated(
                    terminal,
                    session,
                    config,
                    self.conversation,
                    &self.answers.trust,
                )?;
                // The check is a request that really went out, and a refusal in one is
                // exactly what somebody reading the trail afterwards wants to find.
                self.stored.append_audit(session.turns, &checked);
                Ok(carrying_on)
            })?;
        }
        // After the last turn of the chain, which is the only one the person is about to
        // answer.
        Ok(suggest_next(
            self.session,
            config,
            self.conversation,
            &self.answers.trust,
        ))
    }

    pub(super) fn address_the_bot_before_the_turn(
        &mut self,
        config: &mut Config,
        prompt: &str,
        wrote: super::turns::Wrote,
    ) -> bool {
        match super::bot::gate_turn(self.session, self.workspace) {
            super::bot::TurnGate::NotABot => true,
            super::bot::TurnGate::Refused(why) => {
                self.refuse_the_bot_turn(prompt, wrote, why);
                false
            }
            super::bot::TurnGate::Ready(name) => {
                if let Err(why) = super::bot::address_the_row(
                    self.session,
                    config,
                    self.workspace,
                    &self.answers.trust,
                    &self.answers.rules.permissions,
                    &name,
                ) {
                    self.refuse_the_bot_turn(prompt, wrote, why);
                    false
                } else {
                    true
                }
            }
        }
    }

    /// A person's prompt goes back to the box. A prompt this program wrote was never their turn:
    /// the entry the choice pushed comes back out, the finished turn's count returns, and the
    /// queue and the box stay as they were. The note of the refusal stays.
    fn refuse_the_bot_turn(&mut self, prompt: &str, wrote: super::turns::Wrote, why: String) {
        if wrote != super::turns::Wrote::ThePerson {
            if self.session.a_turn_is_running() {
                self.session.drop_a_drivers_turn();
            }
            self.session.note(why);
            self.session.end_consolidation();
            return;
        }
        self.session.unwind_a_refused_bot_turn(prompt, why);
    }

    pub(super) fn record_a_finished_bot_turn(&mut self, prompt: &str) {
        let ended = self.session.end_consolidation();
        if ended {
            self.session.skip_carry_over();
        }
        let Some(id) = self.stored.resumable().map(str::to_string) else {
            return;
        };
        let failed = self
            .session
            .finished
            .is_some_and(|finished| finished.failed());
        let ordinal = super::bot::prompt_ordinal(self.conversation, prompt);
        super::bot::record_finished_turn(self.session, &id, self.workspace.root(), failed, ordinal);
        if ended || failed {
            return;
        }
        self.note_a_longer_archive();
    }

    fn note_a_longer_archive(&mut self) {
        if super::bot::note_archive(self.session, self.conversation.snapshot().archive.len()) {
            self.session.owe_consolidation();
        }
    }

    /// A `!` line, run as the person's own command. `private` keeps it out of the conversation the
    /// planner reads.
    pub(super) fn run_line(
        &mut self,
        terminal: &mut Tty,
        line: &str,
        private: bool,
    ) -> io::Result<()> {
        // Shell effects have no file-tool journal, but older edits can still be undone.
        self.session.rewind.bind_coverage(self.workspace);
        self.workspace
            .mark_rewind_gap(bravebot_agent::rewind::CoverageGap::Command);
        let events = run_command(
            terminal,
            self.session,
            self.workspace,
            line,
            self.conversation,
            private,
        )?;
        // Saved like a turn, and for the same reason: the command is in the conversation
        // now, so a session resumed without it would have the planner referring to output
        // it can no longer see.
        self.save(line);
        self.stored.append_audit(self.session.turns, &events);
        Ok(())
    }
}

/// The recipe run the words after `/workflow` ask for, or what to tell the person about them
/// (RECIPE-14). A line that names no recipe to run is answered with the usage and the names of the
/// recipes stored in the state directory `home`.
fn workflow_request(
    rest: &str,
    home: Option<&std::path::Path>,
    workspace: &bravebot_agent::Workspace,
) -> Result<bravebot_agent::recipe::Request, String> {
    let usage = || {
        bravebot_agent::recipe::with_names(
            t!(workflow_usage).to_string(),
            &bravebot_agent::recipe::names(home, workspace),
        )
    };
    let Some(("run", rest)) = rest.trim_start().split_once(char::is_whitespace) else {
        return Err(usage());
    };
    let rest = rest.trim_start();
    let (name, words) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    if name.is_empty() {
        return Err(usage());
    }
    bravebot_agent::recipe::Request::parse_line(name, words)
        .map(bravebot_agent::recipe::Request::asking_for_missing)
        .map_err(|refused| refused.to_string())
}

#[cfg(test)]
mod tests {
    use super::super::RunSettings;
    use super::super::opening::{RuleSources, Rules, Whence, rules_from};
    use super::*;
    use bravebot_agent::Workspace;
    use bravebot_agent::conversation::Conversation;
    use bravebot_config::Settings;
    use bravebot_core::programs::TrustedPrograms;
    use bravebot_core::trust::TrustStore;
    use bravebot_session::sessions::{Front, Handle};

    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn write_bots(entries: &serde_json::Value) {
        let home = bravebot_agent::home::directory().expect("the state directory");
        std::fs::create_dir_all(&home).expect("the state directory");
        std::fs::write(
            bravebot_agent::bots::bots_file(&home),
            serde_json::json!({ "bots": entries }).to_string(),
        )
        .expect("the bots file");
    }

    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn config() -> Config {
        Config::from_lookup(|name| match name {
            bravebot_config::env_var::SIGNING_KEY => Some("key".into()),
            bravebot_config::env_var::KEY_ID => Some("id".into()),
            bravebot_config::env_var::ENDPOINT => Some("https://example.invalid".into()),
            _ => None,
        })
        .expect("a config")
    }

    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn opening_answers(
        session: &mut Session,
        state: &std::path::Path,
        root: &std::path::Path,
    ) -> Answers {
        let sources = RuleSources {
            state: Some(state.to_path_buf()),
            named: None,
            managed: bravebot_config::Managed::default(),
        };
        let settings = sources.settings(root);
        let permissions = rules_from(
            session,
            &settings,
            root,
            sources.grants(root).as_ref(),
            Whence::Asked,
            "the-bot-session",
            |_, _| Some(true),
        )
        .expect("nobody left");
        let mut trust = TrustStore::new(root);
        trust.trust(".");
        Answers::opening(
            trust,
            TrustedPrograms::new(),
            Rules {
                sources,
                permissions,
            },
        )
    }

    /// What already occupies the box or the queue when the gate refuses the turn.
    enum Taken {
        Nothing,
        Draft(&'static str),
        Queue(&'static str),
    }

    /// A bot turn refused before anything is sent has to come back to the box. Leaving the session
    /// working makes the next Enter do nothing, and the line the person typed is gone.
    fn refused_before_the_turn(definition: Option<&str>, needle: &str) {
        refused(definition, needle, &Taken::Nothing);
    }

    fn take_the_box_or_the_queue(session: &mut Session, taken: &Taken) {
        match taken {
            Taken::Nothing => {}
            Taken::Draft(draft) => {
                for character in draft.chars() {
                    session.type_char(character);
                }
                assert_eq!(session.input(), *draft);
            }
            Taken::Queue(line) => {
                session.paste_text(line);
                assert!(session.queue(), "the line was not queued");
                assert!(session.input().trim().is_empty());
                assert_eq!(session.queued.len(), 1);
            }
        }
    }

    fn the_refusal_left_the_session_idle(
        session: &mut Session,
        prompt: &str,
        needle: &str,
        taken: &Taken,
    ) {
        assert!(
            !session.a_turn_is_running(),
            "a refused turn was left running"
        );
        assert_eq!(session.status, crate::state::Status::Idle);
        assert_eq!(
            session.turns,
            session.turn_start().turns,
            "the refused turn was still counted"
        );
        assert!(
            session
                .transcript
                .iter()
                .any(|entry| entry.text.to_lowercase().contains(needle)),
            "the refusal was not noted"
        );
        assert!(
            session
                .transcript
                .iter()
                .all(|entry| entry.speaker != crate::state::Speaker::Stopped),
            "a refused turn was recorded as stopped"
        );
        match taken {
            Taken::Nothing => {
                assert_eq!(
                    session.input(),
                    prompt,
                    "the refused prompt was not put back"
                );
                assert!(
                    session.submit().is_some(),
                    "the next enter did not send the prompt"
                );
            }
            Taken::Draft(draft) => {
                assert_eq!(session.input(), *draft, "the draft was replaced");
                assert!(
                    session.transcript.iter().any(|entry| {
                        entry.speaker == crate::state::Speaker::User && entry.text == prompt
                    }),
                    "the refused prompt left the transcript"
                );
            }
            Taken::Queue(line) => {
                assert_eq!(
                    session.input(),
                    prompt,
                    "the refused prompt was not put back"
                );
                assert_eq!(session.queued.len(), 1, "the queue changed");
                assert_eq!(session.queued[0].prompt, *line);
                assert!(
                    session
                        .transcript
                        .iter()
                        .all(|entry| entry.speaker != crate::state::Speaker::User),
                    "the refused prompt stayed in the transcript"
                );
                assert!(
                    session.sent_pasted().is_empty(),
                    "the picture stayed on the refused turn"
                );
                assert!(
                    session.submit().is_some(),
                    "the next enter did not send the prompt"
                );
                assert_eq!(
                    session.sent_pasted().len(),
                    1,
                    "the picture did not come back"
                );
                assert_eq!(session.sent_pasted()[0].bytes, b"pixels");
            }
        }
    }

    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn refused(definition: Option<&str>, needle: &str, taken: &Taken) {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let profile = bravebot_agent::home::profile().expect("a profile");
        let bot_home = profile.join("keeper-home");
        std::fs::create_dir_all(&bot_home).expect("the bot home");
        let mut workspace = Workspace::new(&bot_home).expect("a workspace");
        let home_text = workspace.root().to_str().expect("utf-8").to_string();
        let mut entry = serde_json::json!({
            "slug": "keeper",
            "name": "Keeper",
            "purpose": "Keeps notes.",
            "home": home_text,
        });
        if let Some(name) = definition {
            entry["definition"] = serde_json::Value::String(name.to_string());
        }
        write_bots(&serde_json::json!([entry]));
        let mut session = Session::new("none");
        session.as_bot("keeper".to_string());
        let state = profile.join("answers");
        std::fs::create_dir_all(&state).expect("answers");
        let mut answers = opening_answers(&mut session, &state, workspace.root());
        let mut conversation = Conversation::new();
        let mut stored = Handle::begin(workspace.root(), Front::Terminal, bravebot_stamp::BUILD);
        let mut scratch = None;
        let settings = Settings::default();
        let run_settings = RunSettings::from_settings(&settings);
        let mut config = config();

        let mut prompt = "remember this".to_string();
        session.paste_text(&prompt);
        if matches!(taken, Taken::Queue(_)) {
            session.attach(crate::clipboard::Image {
                media_type: "image/png",
                bytes: b"pixels".to_vec(),
            });
            prompt.push_str("[Image #1]");
        }
        let sent = session.submit().expect("the line was sent");
        assert_eq!(sent, prompt);
        assert_eq!(session.status, crate::state::Status::Working);
        take_the_box_or_the_queue(&mut session, taken);

        let mut held = Held {
            session: &mut session,
            conversation: &mut conversation,
            stored: &mut stored,
            answers: &mut answers,
            workspace: &mut workspace,
            scratch: &mut scratch,
            settings: &settings,
            run_settings: &run_settings,
        };
        assert!(
            !held.address_the_bot_before_the_turn(
                &mut config,
                &prompt,
                crate::app::turns::Wrote::ThePerson,
            ),
            "the turn was sent"
        );
        the_refusal_left_the_session_idle(held.session, &prompt, needle, taken);
    }

    #[test]
    fn a_missing_bot_definition_returns_the_prompt_and_leaves_the_session_idle() {
        refused_before_the_turn(None, "does not resolve");
    }

    #[test]
    fn a_bot_definition_that_does_not_resolve_returns_the_prompt_and_leaves_the_session_idle() {
        refused_before_the_turn(Some("no-such-keeper"), "there is no definition called");
    }

    /// Overwriting the draft would lose the line the person typed after sending the prompt.
    #[test]
    fn a_draft_in_the_box_is_kept_when_a_bot_turn_is_refused() {
        refused(None, "does not resolve", &Taken::Draft("keep this draft"));
    }

    /// Putting the refused prompt on the queue would send it again as soon as the session is idle.
    /// A picture left on the refused turn would leave its marker in the box naming nothing, and
    /// the next send would drop the picture.
    #[test]
    fn a_queued_line_is_kept_when_a_bot_turn_is_refused_and_the_prompt_returns() {
        refused(None, "does not resolve", &Taken::Queue("waiting line"));
    }

    /// A consolidation the gate refuses was never a turn. The finished turn stays, the queued
    /// line stays queued, and the box is not given the driver's sentence.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::too_many_lines, reason = "the refusal is one sequence")]
    fn a_refused_consolidation_leaves_the_finished_turn_the_queue_and_the_box() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let profile = bravebot_agent::home::profile().expect("a profile");
        let bot_home = profile.join("keeper-home");
        std::fs::create_dir_all(&bot_home).expect("the bot home");
        let mut workspace = Workspace::new(&bot_home).expect("a workspace");
        let home_text = "/tmp/not-the-workspace-this-turn-opened".to_string();
        write_bots(&serde_json::json!([{
            "slug": "keeper",
            "name": "Keeper",
            "purpose": "Keeps notes.",
            "home": home_text,
            "definition": "keeper",
        }]));
        let agents = bravebot_agent::home::directory()
            .expect("the state directory")
            .join("agents");
        std::fs::create_dir_all(&agents).expect("the definitions");
        std::fs::write(
            agents.join("keeper.md"),
            "---\nname: keeper\ndescription: Keeps notes.\nkind: reader\n---\n\nKeeps notes.\n",
        )
        .expect("the definition");
        let mut session = Session::new("none");
        session.as_bot("keeper".to_string());
        let sent = "remember this";
        session.set_input(sent);
        let begun = session.submit().expect("the line was sent");
        session.complete("ok", Vec::new(), 0);
        let turns = session.turns;
        let transcript: Vec<_> = session
            .transcript
            .iter()
            .map(|entry| (entry.speaker, entry.text.clone()))
            .collect();
        session.set_input("typed while it ran");
        session.status = crate::state::Status::Working;
        assert!(session.queue(), "the line was not queued");
        session.status = crate::state::Status::Idle;
        session.owe_consolidation();
        let state = profile.join("answers");
        std::fs::create_dir_all(&state).expect("answers");
        let mut answers = opening_answers(&mut session, &state, workspace.root());
        let mut conversation = Conversation::new();
        let mut stored = Handle::begin(workspace.root(), Front::Terminal, bravebot_stamp::BUILD);
        let mut scratch = None;
        let settings = Settings::default();
        let run_settings = RunSettings::from_settings(&settings);
        let mut config = config();
        let mut held = Held {
            session: &mut session,
            conversation: &mut conversation,
            stored: &mut stored,
            answers: &mut answers,
            workspace: &mut workspace,
            scratch: &mut scratch,
            settings: &settings,
            run_settings: &run_settings,
        };
        let (prompt, wrote) = crate::app::turns::next_after_a_turn(held.session, |_| Ok(None))
            .expect("the next prompt")
            .expect("the consolidation was chosen");
        assert_eq!(wrote, crate::app::turns::Wrote::Consolidation);
        assert!(held.session.a_turn_is_running());
        assert!(
            !held.address_the_bot_before_the_turn(&mut config, &prompt, wrote),
            "the consolidation was sent"
        );
        let after: Vec<_> = held
            .session
            .transcript
            .iter()
            .map(|entry| (entry.speaker, entry.text.clone()))
            .collect();
        assert!(
            after.starts_with(&transcript),
            "the finished turn was restored: {after:?}"
        );
        assert_eq!(
            after.len(),
            transcript.len() + 2,
            "the refusal rewound or added more than the note and the asked line: {after:?}"
        );
        assert_eq!(
            after.last().map(|entry| entry.0),
            Some(crate::state::Speaker::System),
            "the refusal was not noted: {after:?}"
        );
        assert!(
            held.session
                .transcript
                .iter()
                .all(|entry| entry.speaker != crate::state::Speaker::Stopped),
            "the refusal was recorded as a stop"
        );
        assert!(
            !held
                .session
                .transcript
                .iter()
                .any(|entry| entry.text.contains(&prompt)),
            "the driver's sentence entered the transcript"
        );
        assert_eq!(held.session.turns, turns, "the finished turn was rewound");
        assert_ne!(
            held.session.input(),
            prompt,
            "the driver's sentence landed in the box"
        );
        assert!(
            held.session.input().is_empty(),
            "the box was not left empty: {}",
            held.session.input()
        );
        assert_eq!(
            held.session.send_queued().as_deref(),
            Some("typed while it ran"),
            "the queued line was taken"
        );
        assert!(
            !held.session.consolidating_now(),
            "a refused consolidation left the next typed turn tagged as one"
        );
        assert!(
            !held.session.driver_prompt_is_pending(),
            "a refused consolidation left the next typed line marked as the driver's"
        );
        assert_ne!(begun, prompt);
    }

    /// A voice provider that only records what it is sent.
    struct Recording(std::sync::Arc<std::sync::Mutex<Vec<bravebot_voice::ClientCommand>>>);

    impl bravebot_voice::VoiceProvider for Recording {
        fn send(
            &mut self,
            cmd: bravebot_voice::ClientCommand,
        ) -> Result<(), bravebot_voice::VoiceError> {
            self.0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(cmd);
            Ok(())
        }

        fn poll(
            &mut self,
        ) -> Result<Option<bravebot_voice::ProviderEvent>, bravebot_voice::VoiceError> {
            Ok(None)
        }

        fn close(&mut self) {}
    }

    /// Turns sent through `submit` with a voice session live: the prompt this program writes for
    /// `/help` does not reach the voice model, and the line the person typed after it does.
    ///
    /// Rejects a submit path with no forwarding, one that passes the wrong author, and one that
    /// forwards the program's own prompt as the person's words.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn a_submitted_line_reaches_the_voice_model_and_a_help_prompt_does_not() {
        use super::super::{Action, handle_key, undo_tests::endpoint};
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let root = crate::test_profile::project("bravebot-app-submit-to-voice");
        std::fs::create_dir_all(&root).expect("create");
        let mut workspace = Workspace::new(&root).expect("a workspace");
        let (mut config, _requests, server) =
            endpoint::endpoint(vec![endpoint::answer(), endpoint::answer()], None);

        let sent = std::sync::Arc::default();
        let mut session = Session::new("none");
        session.set_voice_active("gpt-realtime".to_string(), "alloy".to_string());
        *session.voice_handle_mut() = Some(bravebot_voice::VoiceHandle::start_with(
            Box::new(Recording(std::sync::Arc::clone(&sent))),
            Box::new(bravebot_voice::NullAudio::default()),
            "gpt-realtime".to_string(),
            "alloy".to_string(),
        ));
        let state = bravebot_agent::home::profile()
            .expect("a profile")
            .join("answers");
        std::fs::create_dir_all(&state).expect("answers");
        let mut answers = opening_answers(&mut session, &state, workspace.root());
        let mut conversation = Conversation::new();
        let mut stored = Handle::begin(workspace.root(), Front::Terminal, bravebot_stamp::BUILD);
        let mut scratch = None;
        let settings = Settings::default();
        let run_settings = RunSettings::from_settings(&settings);
        let mut terminal = Terminal::with_options(
            CrosstermBackend::new(io::stdout()),
            ratatui::TerminalOptions {
                viewport: ratatui::Viewport::Fixed(ratatui::layout::Rect::new(0, 0, 20, 5)),
            },
        )
        .expect("a terminal");
        // A terminal nobody types at, so the loop that waits for the turn reads no key.
        let _idle = crate::input::script::hold_idle();
        let mut held = Held {
            session: &mut session,
            conversation: &mut conversation,
            stored: &mut stored,
            answers: &mut answers,
            workspace: &mut workspace,
            scratch: &mut scratch,
            settings: &settings,
            run_settings: &run_settings,
        };

        for line in ["/help what is this", "hello voice"] {
            for c in line.chars() {
                handle_key(
                    held.session,
                    KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE),
                );
            }
            let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
            let Action::Submit(prompt) = handle_key(held.session, enter) else {
                panic!("{line:?} did not send a prompt");
            };
            held.submit(&mut terminal, &mut config, prompt)
                .expect("the turn ran");
        }
        server.join().expect("the model finished");

        // Lines go in the order they were given, so a forwarded `/help` prompt would be first.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(6);
        let first = loop {
            let typed = sent
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .iter()
                .find_map(|c| match c {
                    bravebot_voice::ClientCommand::TypedText(text) => Some(text.clone()),
                    _ => None,
                });
            if let Some(typed) = typed {
                break typed;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "nothing typed reached the voice model"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        assert_eq!(first, "hello voice");
    }

    /// A goal's carry-on is this program's sentence. A refusal leaves the box empty.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_refused_carry_on_leaves_the_box_empty() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let profile = bravebot_agent::home::profile().expect("a profile");
        let bot_home = profile.join("keeper-home");
        std::fs::create_dir_all(&bot_home).expect("the bot home");
        let mut workspace = Workspace::new(&bot_home).expect("a workspace");
        let home_text = "/tmp/not-the-workspace-this-turn-opened".to_string();
        write_bots(&serde_json::json!([{
            "slug": "keeper",
            "name": "Keeper",
            "purpose": "Keeps notes.",
            "home": home_text,
            "definition": "keeper",
        }]));
        let mut session = Session::new("none");
        session.as_bot("keeper".to_string());
        session.set_input("remember this");
        session.submit().expect("the line was sent");
        session.complete("ok", Vec::new(), 0);
        session.start_goal("the notes are written".to_string());
        let state = profile.join("answers");
        std::fs::create_dir_all(&state).expect("answers");
        let mut answers = opening_answers(&mut session, &state, workspace.root());
        let mut conversation = Conversation::new();
        let mut stored = Handle::begin(workspace.root(), Front::Terminal, bravebot_stamp::BUILD);
        let mut scratch = None;
        let settings = Settings::default();
        let run_settings = RunSettings::from_settings(&settings);
        let mut config = config();
        let mut held = Held {
            session: &mut session,
            conversation: &mut conversation,
            stored: &mut stored,
            answers: &mut answers,
            workspace: &mut workspace,
            scratch: &mut scratch,
            settings: &settings,
            run_settings: &run_settings,
        };
        let (prompt, wrote) = crate::app::turns::next_after_a_turn(held.session, |session| {
            Ok(session.goal_not_met("the notes are still missing".to_string()))
        })
        .expect("the next prompt")
        .expect("the carry-on was chosen");
        assert_eq!(wrote, crate::app::turns::Wrote::TheDriver);
        assert!(
            !held.address_the_bot_before_the_turn(&mut config, &prompt, wrote),
            "the carry-on was sent"
        );
        assert!(
            held.session.input().is_empty(),
            "the driver's sentence landed in the box: {}",
            held.session.input()
        );
        assert!(
            !held.session.driver_prompt_is_pending(),
            "a refused carry-on left the next typed line marked as the driver's"
        );
    }

    /// A consolidation the gate accepts is a turn. The memory pane then refuses an edit of this bot.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn an_accepted_consolidation_is_a_turn_the_memory_pane_refuses_to_edit() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let profile = bravebot_agent::home::profile().expect("a profile");
        let bot_home = profile.join("keeper-home");
        std::fs::create_dir_all(&bot_home).expect("the bot home");
        write_the_bot(&bot_home);
        let state = bravebot_agent::home::directory().expect("the state directory");
        let agents = state.join("agents");
        std::fs::create_dir_all(&agents).expect("the definitions");
        std::fs::write(
            agents.join("keeper.md"),
            "---\nname: keeper\ndescription: Keeps notes.\nkind: reader\n---\n\nKeeps notes.\n",
        )
        .expect("the definition");
        let mut session = Session::new("none").with_bots(crate::bots_pane::State::listing(
            bravebot_agent::bots::Listing {
                rows: vec![bravebot_agent::bots::Row {
                    slug: "keeper".to_string(),
                    name: "Keeper".to_string(),
                    purpose: "Keeps notes.".to_string(),
                    avatar: "keeper".to_string(),
                    model: None,
                    home: bot_home.to_str().expect("utf-8").to_string(),
                    definition: Some("keeper".to_string()),
                    session: None,
                    conversations: Vec::new(),
                    last_home: None,
                    archived: 0,
                    retired: 0.0,
                    created: 1.0,
                    updated: 1.0,
                }],
                ..bravebot_agent::bots::Listing::default()
            },
            None,
        ));
        session.as_bot("keeper".to_string());
        session.set_input("remember this");
        session.submit().expect("the line was sent");
        session.complete("ok", Vec::new(), 0);
        let turns = session.turns;
        assert!(
            !session.a_turn_is_running(),
            "the gate began the consolidation"
        );
        session.owe_consolidation();
        let (sent, wrote) = crate::app::turns::next_after_a_turn(&mut session, |_| Ok(None))
            .expect("the next prompt")
            .expect("the consolidation was chosen");
        assert!(
            sent.contains(".bravebot/memory/keeper.md"),
            "the consolidation did not name the memory: {sent}"
        );
        assert_eq!(wrote, crate::app::turns::Wrote::Consolidation);
        assert!(session.a_turn_is_running());
        assert_eq!(session.turns, turns + 1);
        let slug = session.bot_slug().map(str::to_string);
        session.bots_mut().set_turn_running_for(slug);
        assert!(
            session.bots().memory_turn_is_running(),
            "an edit of this bot's memory would start during the consolidation"
        );
    }

    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn bot_places(name: &str) -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
        let base = bravebot_agent::home::profile()
            .expect("a profile")
            .join(name);
        let home = base.join("home");
        let away = base.join("away");
        let earlier = base.join("earlier");
        for directory in [&home, &away, &earlier] {
            std::fs::create_dir_all(directory).expect("a directory");
        }
        (home, away, earlier)
    }

    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn write_the_bot(home: &std::path::Path) {
        let text = Workspace::new(home)
            .expect("the home")
            .root()
            .to_str()
            .expect("utf-8")
            .to_string();
        write_bots(&serde_json::json!([{
            "slug": "keeper",
            "name": "Keeper",
            "purpose": "Keeps notes.",
            "home": text,
            "definition": "keeper",
        }]));
    }

    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(
        clippy::too_many_arguments,
        reason = "each argument is a distinct borrow the turn command holds"
    )]
    fn held_for<'a>(
        earlier: &std::path::Path,
        session: &'a mut Session,
        workspace: &'a mut Workspace,
        answers: &'a mut Answers,
        stored: &'a mut Handle,
        conversation: &'a mut Conversation,
        settings: &'a Settings,
        run_settings: &'a RunSettings,
        scratch: &'a mut Option<bravebot_agent::SessionScratch>,
    ) -> Held<'a> {
        session.as_bot("keeper".to_string());
        session.remember_workspace_before_the_bot(
            Workspace::new(earlier).expect("the earlier folder"),
        );
        Held {
            session,
            conversation,
            stored,
            answers,
            workspace,
            scratch,
            settings,
            run_settings,
        }
    }

    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn declining_the_rules_a_move_proposes_leaves_the_folder_unconfirmed_and_the_session_stays() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let (home, away, earlier) = bot_places("cd-declined");
        std::fs::create_dir_all(away.join(".bravebot")).expect("the project layer");
        std::fs::write(
            away.join(".bravebot").join("settings.json"),
            r#"{"permissions": {"allow": ["Bash(bash scripts/check.sh)"]}}"#,
        )
        .expect("the project layer");
        write_the_bot(&home);
        let away_root = Workspace::new(&away).expect("away").root().to_path_buf();
        let mut workspace = Workspace::new(&home).expect("a workspace");
        let mut session = Session::new("none");
        let state = bravebot_agent::home::profile()
            .expect("a profile")
            .join("answers");
        std::fs::create_dir_all(&state).expect("answers");
        let mut answers = opening_answers(&mut session, &state, workspace.root());
        let mut conversation = Conversation::new();
        let mut stored = Handle::begin(workspace.root(), Front::Terminal, bravebot_stamp::BUILD);
        let mut scratch = None;
        let settings = Settings::default();
        let run_settings = RunSettings::from_settings(&settings);
        let mut held = held_for(
            &earlier,
            &mut session,
            &mut workspace,
            &mut answers,
            &mut stored,
            &mut conversation,
            &settings,
            &run_settings,
            &mut scratch,
        );
        let away_text = away.to_str().expect("utf-8");
        let ended = held.change_directory_command(&mut config(), away_text, |_, _| Some(false));
        assert!(
            ended.is_none(),
            "declining the checkout's rules ended the session"
        );
        assert_eq!(
            held.workspace.root(),
            away_root.as_path(),
            "a decline undid the move"
        );
        assert!(
            !held.session.root_was_confirmed(held.workspace.root()),
            "a declined move confirmed the folder for a bot turn"
        );
        assert_ne!(
            held.answers
                .rules
                .permissions
                .for_command(&["bash", "scripts/check.sh"]),
            bravebot_core::permissions::Decision::Ruled(bravebot_core::permissions::Ruling::Allow),
            "declining installed the checkout's allow"
        );
        match super::super::bot::gate_turn(held.session, held.workspace) {
            super::super::bot::TurnGate::Refused(why) => {
                assert!(why.to_lowercase().contains("has not been given"), "{why}")
            }
            super::super::bot::TurnGate::Ready(name) => {
                panic!("the unconfirmed folder was allowed under {name}")
            }
            super::super::bot::TurnGate::NotABot => panic!("the session was not a bot"),
        }
    }

    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_move_that_asks_nothing_confirms_the_folder_a_bot_turn_may_use() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let (home, away, earlier) = bot_places("cd-quiet");
        write_the_bot(&home);
        let mut workspace = Workspace::new(&home).expect("a workspace");
        let mut session = Session::new("none");
        let state = bravebot_agent::home::profile()
            .expect("a profile")
            .join("answers");
        std::fs::create_dir_all(&state).expect("answers");
        let mut answers = opening_answers(&mut session, &state, workspace.root());
        let mut conversation = Conversation::new();
        let mut stored = Handle::begin(workspace.root(), Front::Terminal, bravebot_stamp::BUILD);
        let mut scratch = None;
        let settings = Settings::default();
        let run_settings = RunSettings::from_settings(&settings);
        let mut held = held_for(
            &earlier,
            &mut session,
            &mut workspace,
            &mut answers,
            &mut stored,
            &mut conversation,
            &settings,
            &run_settings,
            &mut scratch,
        );
        let mut asked = false;
        let ended =
            held.change_directory_command(&mut config(), away.to_str().expect("utf-8"), |_, _| {
                asked = true;
                Some(true)
            });
        assert!(!asked, "a folder that proposes nothing was asked about");
        assert!(
            ended.is_none(),
            "a move that proposes nothing left the session"
        );
        assert!(
            held.session.root_was_confirmed(held.workspace.root()),
            "the move was not confirmed for a bot turn"
        );
        assert!(
            matches!(
                super::super::bot::gate_turn(held.session, held.workspace),
                super::super::bot::TurnGate::Ready(_)
            ),
            "a confirmed folder was refused"
        );
        let mut servers = crate::state::Servers::default();
        let (change, _) = held.leave_for_layout(&mut servers, crate::layout::Layout::Default);
        assert_eq!(
            change.workspace.root(),
            held.workspace.root(),
            "leaving dropped the folder /cd confirmed"
        );
    }

    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn keeper_row() -> bravebot_agent::bots::Row {
        let data =
            bravebot_agent::bots::data_folder(bravebot_agent::bots::System::current(), |name| {
                std::env::var_os(name)
            })
            .expect("the data folder");
        bravebot_agent::bots::list(&data)
            .rows
            .into_iter()
            .find(|row| row.slug == "keeper")
            .expect("the bot")
    }

    struct FinishedTurn {
        id: String,
        take_consolidation: bool,
        skipped_carry_over: bool,
    }

    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn finish_at(
        directory: &std::path::Path,
        earlier: &std::path::Path,
        prompt: &str,
        ending: bravebot_agent::Ending,
        grew: bool,
        consolidating: bool,
    ) -> FinishedTurn {
        let mut workspace = Workspace::new(directory).expect("a workspace");
        let mut session = Session::new("none");
        session.as_bot("keeper".to_string());
        let state = bravebot_agent::home::profile()
            .expect("a profile")
            .join("answers");
        std::fs::create_dir_all(&state).expect("answers");
        let mut answers = opening_answers(&mut session, &state, workspace.root());
        let mut conversation = Conversation::new();
        conversation.push(bravebot_aichat::protocol::Message::user(prompt));
        if grew {
            conversation.compacted(1, "the earlier exchange");
        }
        if consolidating {
            session.begin_consolidation();
        }
        let mut stored = Handle::begin(workspace.root(), Front::Terminal, bravebot_stamp::BUILD);
        let mut scratch = None;
        let settings = Settings::default();
        let run_settings = RunSettings::from_settings(&settings);
        session.finished = Some(crate::state::Finished {
            turn: 1,
            tokens: 1,
            took: std::time::Duration::from_secs(1),
            ending,
        });
        let mut held = held_for(
            earlier,
            &mut session,
            &mut workspace,
            &mut answers,
            &mut stored,
            &mut conversation,
            &settings,
            &run_settings,
            &mut scratch,
        );
        held.save(prompt);
        assert!(
            held.stored.resumable().is_some(),
            "the turn was not written"
        );
        held.record_a_finished_bot_turn(prompt);
        FinishedTurn {
            id: held.stored.id().to_string(),
            take_consolidation: held.session.take_consolidation(),
            skipped_carry_over: held.session.take_skipped_carry_over(),
        }
    }

    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_finished_turn_records_the_workspace_the_failure_and_the_recounted_ordinal() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let (home, away, earlier) = bot_places("finished-turn");
        write_the_bot(&home);
        let away_id = finish_at(
            &away,
            &earlier,
            "from the other folder",
            bravebot_agent::Ending::Done,
            false,
            false,
        )
        .id;
        let away_root = Workspace::new(&away)
            .expect("away")
            .root()
            .to_str()
            .expect("utf-8")
            .to_string();
        let away_row = keeper_row();
        assert!(
            away_row.last_home.is_none(),
            "a turn outside the home set lastHome"
        );
        assert!(
            away_row
                .conversations
                .iter()
                .any(|each| each.id == away_id && each.directory == away_root),
            "the turn was recorded under the home instead of the workspace: {:?}",
            away_row.conversations
        );

        let home_id = finish_at(
            &home,
            &earlier,
            "remember this",
            bravebot_agent::Ending::Done,
            false,
            false,
        )
        .id;
        let home_row = keeper_row();
        assert_eq!(
            home_row.last_home,
            Some(bravebot_agent::bots::LastHome {
                id: home_id,
                prompt: 0,
            })
        );

        let failed_id = finish_at(
            &home,
            &earlier,
            "this one failed",
            bravebot_agent::Ending::Failed(bravebot_agent::Diagnosis::of(
                bravebot_agent::Category::Internal,
            )),
            false,
            false,
        )
        .id;
        let failed_row = keeper_row();
        assert_eq!(
            failed_row.last_home, home_row.last_home,
            "a failed turn advanced lastHome"
        );
        let home_root = Workspace::new(&home)
            .expect("home")
            .root()
            .to_str()
            .expect("utf-8")
            .to_string();
        assert!(
            failed_row
                .conversations
                .iter()
                .any(|each| each.id == failed_id && each.directory == home_root),
            "a failed turn was not recorded"
        );
    }

    /// BOT-16. A failed turn, and the end of a consolidation, do not owe another when the
    /// archive grew. The session that recorded the turn is the one the assertion reads.
    #[expect(clippy::too_many_lines, reason = "a test of one clause with its setup")]
    #[test]
    fn a_failed_turn_and_a_consolidation_end_do_not_owe_another_when_the_archive_grew() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let (home, _, earlier) = bot_places("archive-guards");
        write_the_bot(&home);
        let before = keeper_row().archived;
        let done = finish_at(
            &home,
            &earlier,
            "remember this after a compaction",
            bravebot_agent::Ending::Done,
            true,
            false,
        );
        assert!(
            done.take_consolidation,
            "a finished turn whose archive grew owed no consolidation"
        );
        let after_done = keeper_row().archived;
        assert!(
            after_done > before,
            "a finished turn whose archive grew left archived at {before}"
        );

        let failed = finish_at(
            &home,
            &earlier,
            "this one failed after a compaction",
            bravebot_agent::Ending::Failed(bravebot_agent::Diagnosis::of(
                bravebot_agent::Category::Internal,
            )),
            true,
            false,
        );
        assert!(
            !failed.take_consolidation,
            "a failed turn owed a consolidation"
        );
        assert!(!failed.skipped_carry_over);
        let failed_row = keeper_row();
        assert_eq!(
            failed_row
                .conversations
                .iter()
                .find(|each| each.id == failed.id)
                .map(|_| failed_row.archived),
            Some(0),
            "a failed turn in a new session kept the earlier archive: {:?}",
            failed_row.archived
        );

        let ended = finish_at(
            &home,
            &earlier,
            "bring the memory up to date",
            bravebot_agent::Ending::Done,
            true,
            true,
        );
        assert!(
            !ended.take_consolidation,
            "the end of a consolidation owed another"
        );
        assert!(
            ended.skipped_carry_over,
            "the round after a consolidation would still send a carry-over"
        );
        let ended_row = keeper_row();
        assert_eq!(
            ended_row
                .conversations
                .iter()
                .find(|each| each.id == ended.id)
                .map(|_| ended_row.archived),
            Some(0),
            "a consolidation in a new session kept the earlier archive: {:?}",
            ended_row.archived
        );

        let grew = finish_at(
            &home,
            &earlier,
            "remember this after the guards",
            bravebot_agent::Ending::Done,
            true,
            false,
        );
        assert!(
            grew.take_consolidation,
            "a finished turn whose archive grew owed no consolidation"
        );
        assert!(
            keeper_row().archived > 0,
            "a finished turn whose archive grew left archived where it was"
        );

        let unwritten = finish_without_a_record(&home, &earlier);
        assert!(
            unwritten.skipped_carry_over,
            "a consolidation whose record was not written stayed marked"
        );
        assert!(
            !unwritten.take_consolidation,
            "a consolidation whose record was not written owed another"
        );
    }

    /// The record was never written, which is what `resumable` is none for.
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn finish_without_a_record(
        directory: &std::path::Path,
        earlier: &std::path::Path,
    ) -> FinishedTurn {
        let mut workspace = Workspace::new(directory).expect("a workspace");
        let mut session = Session::new("none");
        session.as_bot("keeper".to_string());
        let state = bravebot_agent::home::profile()
            .expect("a profile")
            .join("answers");
        std::fs::create_dir_all(&state).expect("answers");
        let mut answers = opening_answers(&mut session, &state, workspace.root());
        let mut conversation = Conversation::new();
        conversation.push(bravebot_aichat::protocol::Message::user(
            "bring it up to date",
        ));
        conversation.compacted(1, "the earlier exchange");
        session.begin_consolidation();
        let mut stored = Handle::begin(workspace.root(), Front::Terminal, bravebot_stamp::BUILD);
        let mut scratch = None;
        let settings = Settings::default();
        let run_settings = RunSettings::from_settings(&settings);
        session.finished = Some(crate::state::Finished {
            turn: 1,
            tokens: 1,
            took: std::time::Duration::from_secs(1),
            ending: bravebot_agent::Ending::Done,
        });
        let mut held = held_for(
            earlier,
            &mut session,
            &mut workspace,
            &mut answers,
            &mut stored,
            &mut conversation,
            &settings,
            &run_settings,
            &mut scratch,
        );
        assert!(held.stored.resumable().is_none(), "a record was written");
        held.record_a_finished_bot_turn("bring it up to date");
        FinishedTurn {
            id: String::new(),
            take_consolidation: held.session.take_consolidation(),
            skipped_carry_over: held.session.take_skipped_carry_over(),
        }
    }

    /// RECIPE-14. `run <name>` with the values the line gave builds a run that asks for the rest.
    /// The regression it rejects is `asking_for_missing` dropped, so that a session refuses a
    /// missing input instead of asking for it.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_workflow_line_builds_a_run_that_asks_for_what_it_left_out() {
        use bravebot_agent::recipe::Request;

        let workspace = Workspace::new(env!("CARGO_MANIFEST_DIR")).expect("open");
        let workflow_request = |rest| workflow_request(rest, None, &workspace);

        let built = workflow_request("run tidy  target=notes.md").expect("a run");
        let expected = Request::parse("tidy", &["target=notes.md".to_string()]).expect("parses");
        assert_eq!(built, expected.asking_for_missing());

        let built = workflow_request(r#"run tidy target="my notes.md""#).expect("a run");
        let expected = Request::parse("tidy", &["target=my notes.md".to_string()]).expect("parses");
        assert_eq!(built, expected.asking_for_missing());
    }

    /// RECIPE-14. A line that names no recipe is answered with the ones there are. The regression
    /// it rejects is the usage alone, which leaves the person to list the directory for a name.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_workflow_line_that_is_not_a_run_names_the_stored_recipes() {
        // nosemgrep: rust.lang.security.temp-dir.temp-dir
        let home =
            std::env::temp_dir().join(format!("bravebot-workflow-names-{}", std::process::id()));
        std::fs::create_dir_all(home.join("recipes")).expect("recipes");
        std::fs::write(home.join("recipes/tidy.json"), "{}").expect("seed");
        std::fs::write(home.join("recipes/poll.json"), "{}").expect("seed");
        let workspace = Workspace::new(env!("CARGO_MANIFEST_DIR")).expect("open");
        let expected = format!(
            "{}\n{}",
            t!(workflow_usage),
            t!(recipe_names, names = "poll, tidy")
        );

        for rest in ["", "run"] {
            assert_eq!(
                workflow_request(rest, Some(&home), &workspace),
                Err(expected.clone()),
                "{rest:?}"
            );
        }
        std::fs::remove_dir_all(&home).expect("remove");
    }

    /// RECIPE-14. Words that are not `run <name> [name=value]` say what to type and start no run.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_workflow_line_that_is_not_a_run_is_refused() {
        let workspace = Workspace::new(env!("CARGO_MANIFEST_DIR")).expect("open");
        for rest in ["", "run", "list", "tidy", "start tidy"] {
            assert_eq!(
                workflow_request(rest, None, &workspace),
                Err(t!(workflow_usage).to_string()),
                "{rest:?}"
            );
        }
        for rest in ["run ../tidy", "run tidy notes.md"] {
            assert!(
                workflow_request(rest, None, &workspace).is_err(),
                "{rest:?}"
            );
        }
    }
}
