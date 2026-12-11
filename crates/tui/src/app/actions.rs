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
use super::turns::{Continued, next_after_a_turn, run_turn_animated, whose_line};
use super::{
    BACKGROUND_LOSES, Ended, RunSettings, Suggesting, Switch, branch_session,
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
        terminal: &mut Tty,
        config: &mut Config,
        directory: &str,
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
            |asking, carried| crate::trust_prompt::ask_granted(terminal, asking, carried),
        );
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
        (changed == Changed::Left).then(|| left_behind(self.stored, self.workspace))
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
                // Release the foreground worktree lock after the record is written and before
                // handing over to the background process so its resume never races into Locked
                // (WORKTREE-9).
                release_worktree_for_background(self.workspace);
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
        let record = record_to_resume(
            self.session,
            self.workspace.project_root(),
            self.stored.id(),
            typed,
        )?;
        *switch = Some(switch_session(
            self.session,
            self.workspace,
            servers,
            record,
        ));
        Some(left_behind(self.stored, self.workspace))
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
        self.workspace
            .sources()
            .is_trusted_in(&self.recorded_trust())
    }

    /// The session's map with the record of untrusted memories applied, as a turn starts from it.
    fn recorded_trust(&self) -> TrustStore {
        bravebot_agent::memory::with_recorded(
            &self.answers.trust,
            self.workspace.sources(),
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
            .with_deadlines(bravebot_agent::exec::Deadlines::from_settings(
                self.settings,
            ));
        let mut trail = Trail::new();
        let mut asking =
            crate::confirm::TerminalConfirmer::new(terminal, self.session.wheel_rows());
        let mut confirmer =
            bravebot_agent::Confining::new(&mut asking, permission_mode, task.auto_vetting);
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
        ) {
            Ok(done) => {
                self.answers.trust = done.trust;
                let heading = match done.applied {
                    true => t!(checkouts_applied, id = id),
                    false => t!(checkouts_not_applied, id = id),
                };
                self.session.note(format!("{heading}\n{}", done.text));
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
        self.stored.append_audit(self.session.turns, trail.events());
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
        } else {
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
        (*self.conversation, *self.stored) = clear_session(
            self.session,
            self.workspace,
            brief.as_ref().and(source.as_deref()),
        );
        // Where this map came from decides nothing further: a directory a settings file
        // named was opened by an answer the cleared session's user gave, and it closed
        // with that session rather than carrying into this one.
        let Some((mut fresh, whence)) = opening_trust(
            terminal,
            self.session,
            self.workspace.project_root(),
            Beginning::New,
            self.stored.id(),
        ) else {
            return Some(left_behind(self.stored, self.workspace));
        };
        if let Some(worktree) = self.workspace.session_worktree() {
            clear_worktree_trust(&mut fresh, &self.answers.trust, worktree.key());
        }
        self.answers.trust = fresh;
        // And the rules a new session opens with, for the root it is in: the grants the
        // cleared session installed were answered by its user, and the files may have
        // changed since. Where the person already granted a rule the record says so, and
        // nothing is asked twice.
        if !self.answers.rules.read_for(
            self.session,
            self.workspace.project_root(),
            whence,
            self.stored.id(),
            |asking, carried| crate::trust_prompt::ask_granted(terminal, asking, carried),
        ) {
            return Some(left_behind(self.stored, self.workspace));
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
            handoff_answered(self.session, goal, done);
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
        // A prompt sent while this one was running goes when it ends, in the order it was
        // typed, and so does anything typed during that one. Looping here rather than
        // going back round the outer loop keeps a queued prompt from waiting on a key
        // press that nobody is there to make.
        // Whose line each one is, which decides whether a `@path` in it vouches for a
        // file.
        let whose = whose_line(self.session);
        // Whatever was offered is not the next prompt any more. An answer still on its way
        // is for a state that has passed, and is dropped when the chain's own request
        // replaces it below.
        self.session.dismiss_suggestion();
        let mut sending = Some((prompt, whose));
        while let Some((prompt, wrote)) = sending {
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

            self.session.record_turn(history_start, self.conversation);
            self.session
                .rewind
                .keep_backups(self.workspace.take_backups());

            // Written after each turn rather than at the end, because the end may never
            // come: the session worth resuming is the one whose machine slept and never
            // woke. Best-effort, like everything else under ~/.bravebot.
            self.save(&prompt);
            self.stored.append_audit(self.session.turns, &events);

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

/// Release the foreground worktree entry and its directory lock after writing the record and
/// before handing off to `/bg` so the background process's resume never races into `Locked`
/// (WORKTREE-9). Releases only the session worktree's lock explicitly without dropping delegate
/// checkouts prematurely.
pub(crate) fn release_worktree_for_background(workspace: &mut Workspace) {
    if workspace.session_worktree().is_some() {
        workspace.release_worktree_lock();
        *workspace = workspace.leave_session_worktree();
    }
}

/// Copy opening project trust rules into `worktree_key` for `/clear` and `/handoff` while
/// preserving every distrust rule recorded for files inside the worktree during the previous
/// conversation so a previously distrusted worktree file never becomes trusted (WORKTREE-9).
pub(crate) fn clear_worktree_trust(
    fresh: &mut bravebot_core::trust::TrustStore,
    previous: &bravebot_core::trust::TrustStore,
    worktree_key: &str,
) {
    fresh.copy_beneath("", worktree_key);
    let prefix = worktree_key.trim_end_matches('/');
    let mut kept = previous.clone();
    kept.withdraw_beneath(worktree_key);
    for (path, decision) in kept.rules() {
        if decision == Some(bravebot_core::Integrity::Untrusted)
            && (path == prefix
                || path
                    .strip_prefix(prefix)
                    .is_some_and(|rest| rest.starts_with('/')))
        {
            fresh.distrust(path);
        }
    }
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "tests fail by panicking")]
mod worktree_action_tests {
    use super::*;
    use bravebot_agent::workspace::Workspace;
    use bravebot_core::Integrity;
    use bravebot_core::event::RecordingSink;
    use bravebot_core::permissions::Permissions;

    /// WORKTREE-9: `/clear` inside a worktree copies the opening project trust rules into the
    /// worktree AND preserves any distrust rule recorded on a worktree file from the prior
    /// conversation.
    #[test]
    fn clear_worktree_trust_preserves_distrust_rules_on_worktree_files() {
        let dir = tempfile::tempdir().expect("tempdir");
        let project = dir.path().join("project");
        let wt_path = dir.path().join("state/checkouts/key/w1");
        std::fs::create_dir_all(&project).expect("project");
        std::fs::create_dir_all(&wt_path).expect("wt");

        let mut previous = bravebot_agent::workspace::trust_store(&project);
        previous.trust(".");
        let wt_key = wt_path.to_string_lossy().to_string();
        previous.copy_beneath("", &wt_key);
        let dirty_file = format!("{wt_key}/written_untrusted.rs");
        let clean_file = format!("{wt_key}/README.md");
        previous.distrust(&dirty_file);
        assert_eq!(
            previous.integrity_of(&dirty_file),
            Some(Integrity::Untrusted)
        );

        let mut fresh = bravebot_agent::workspace::trust_store(&project);
        fresh.trust(".");
        clear_worktree_trust(&mut fresh, &previous, &wt_key);

        assert_eq!(
            fresh.integrity_of(&dirty_file),
            Some(Integrity::Untrusted),
            "distrusted file in worktree must stay untrusted after /clear"
        );
        assert_eq!(
            fresh.integrity_of(&clean_file),
            Some(Integrity::Trusted),
            "ordinary worktree file should inherit opening project trust"
        );
    }

    /// WORKTREE-9, TS-004: driving the real `/bg` handover through `Held::background` releases the
    /// foreground worktree directory lock explicitly (even if another `Workspace` clone is still
    /// alive) so a subsequent `restore_session_worktree` in the background process succeeds
    /// immediately.
    #[test]
    fn background_handover_releases_worktree_lock_before_resume() {
        if !crate::test_profile::in_isolated_profile() {
            return;
        }
        let repo = crate::test_profile::project("bg-worktree-handover");
        let state = bravebot_agent::home::directory().expect("state dir");
        std::fs::create_dir_all(&repo).expect("repo");
        std::fs::create_dir_all(&state).expect("state");
        let run_git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .args(args)
                .current_dir(&repo)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_SYSTEM", "/dev/null")
                .output()
                .expect("git");
            assert!(out.status.success(), "{args:?}: {:?}", out.stderr);
        };
        run_git(&["init", "-b", "main"]);
        run_git(&["config", "user.email", "test@example.com"]);
        run_git(&["config", "user.name", "Test"]);
        run_git(&["config", "commit.gpgsign", "false"]);
        std::fs::write(repo.join("README.md"), "hi\n").expect("write");
        run_git(&["add", "README.md"]);
        run_git(&["commit", "-m", "init"]);

        let base = Workspace::new(&repo).expect("workspace");
        let mut trust = bravebot_agent::workspace::trust_store(base.root());
        trust.trust(".");
        let mut sink = RecordingSink::new();
        let mut wt = base
            .make_session_worktree(
                &state,
                &mut trust,
                &Permissions::new(),
                Some("bg".into()),
                &mut sink,
            )
            .expect("make worktree");
        let kept = wt.session_checkouts()[0].clone();

        // Keep an extra clone alive across `/bg` to prove lock release is explicit rather than
        // relying on the last `Arc` dropping.
        let extra_clone = wt.clone();

        // Save a resumable session record so `Held::background` sees a recorded session.
        let mut session = Session::new("none");
        let mut conversation = bravebot_agent::Conversation::new();
        let mut stored = bravebot_session::sessions::Handle::begin(
            base.project_root(),
            bravebot_session::sessions::Front::Terminal,
            bravebot_stamp::BUILD,
        );
        stored.set_worktree(Some("w1".into()));
        let snapshot = conversation.snapshot();
        stored.save(
            "bg handover",
            bravebot_session::sessions::Standing {
                history: None,
                conversation: &snapshot,
                turns: 1,
                tokens: 0,
                split: Default::default(),
                spend: &std::collections::BTreeMap::new(),
                timing: &std::collections::BTreeMap::new(),
                model: None,
                todos: &std::collections::BTreeMap::new(),
                asides: &[],
                trust: &trust,
                programs: &bravebot_core::programs::TrustedPrograms::default(),
                directories: &[],
                manifest: None,
                rewind: &[],
                checkouts: std::slice::from_ref(&kept),
                touched: None,
                answered_by_mode: false,
            },
        );
        assert!(stored.to_resume().is_some());

        // While foreground holds the worktree, another session's restore is refused as Locked.
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            let res = base.restore_session_worktree(&state, &kept);
            assert!(
                matches!(
                    res,
                    Err(bravebot_agent::workspace::WorktreeRestoreError::Locked { .. })
                ),
                "expected Locked while foreground holds worktree: {res:?}"
            );
        }

        // Drive the real `/bg` handover through `Held::background`.
        let settings = bravebot_config::Settings::default();
        let run_settings = RunSettings::from_settings(&settings);
        let mut answers = super::super::opening::Answers::opening(
            trust,
            bravebot_core::programs::TrustedPrograms::new(),
            super::super::opening::Rules {
                sources: super::super::opening::RuleSources {
                    state: Some(state.clone()),
                    named: None,
                    managed: bravebot_config::Managed::default(),
                },
                permissions: Permissions::new(),
            },
        );
        let mut scratch = None;
        let ended = Held {
            session: &mut session,
            conversation: &mut conversation,
            stored: &mut stored,
            answers: &mut answers,
            workspace: &mut wt,
            scratch: &mut scratch,
            settings: &settings,
            run_settings: &run_settings,
        }
        .background();

        #[cfg(unix)]
        {
            assert!(
                matches!(ended, Some(Ended::Background { .. })),
                "expected Ended::Background from Held::background, got {ended:?}"
            );
            assert!(wt.session_worktree().is_none());

            // Background process's restore succeeds even while `extra_clone` is still alive.
            let resumed = base
                .restore_session_worktree(&state, &kept)
                .expect("background restore must succeed once foreground releases lock");
            assert!(resumed.session_worktree().is_some());
            drop(extra_clone);
        }
        #[cfg(not(unix))]
        {
            let _ = (ended, extra_clone);
        }
    }
}
