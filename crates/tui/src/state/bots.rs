//! BOT-17.

#[cfg_attr(
    not(test),
    expect(
        clippy::wildcard_imports,
        reason = "a child of state.rs, which holds Session and the types every sibling shares"
    )
)]
use super::*;
use crate::bots_pane::{Focus, State, drawn};
use std::cell::RefCell;
use std::rc::Rc;

impl Session {
    pub fn without_a_session(&self) -> bool {
        self.without_a_session
    }

    pub fn with_no_session_begun(mut self) -> Self {
        self.without_a_session = true;
        self
    }

    pub fn with_bots(mut self, bots: State) -> Self {
        self.bots = bots;
        self
    }

    pub fn bots(&self) -> &State {
        &self.bots
    }

    pub fn bots_mut(&mut self) -> &mut State {
        &mut self.bots
    }

    pub fn frame_columns(&self) -> u16 {
        self.laid.columns
    }

    pub fn panes_are_drawn(&self) -> bool {
        self.interface_layout == crate::layout::Layout::Bots && drawn(self.laid.columns)
    }

    pub fn panes_have_the_keys(&self) -> bool {
        self.panes_are_drawn() && self.bots.focus() == Focus::Panes
    }

    pub fn start_in_the_list_where_it_is_drawn(&mut self, columns: u16) {
        let focus = if drawn(columns) {
            Focus::Panes
        } else {
            Focus::Prompt
        };
        self.bots.set_focus(focus);
    }

    pub fn as_bot(&mut self, slug: String) {
        self.bot = Some(slug);
    }

    pub fn bot_slug(&self) -> Option<&str> {
        self.bot.as_deref()
    }

    pub fn owe_consolidation(&mut self) {
        if self.bot.is_some() {
            self.consolidation_owed = true;
        }
    }

    pub fn take_consolidation(&mut self) -> bool {
        std::mem::take(&mut self.consolidation_owed)
    }

    pub fn owe_carry_over(&mut self) {
        if self.bot.is_some() {
            self.carry_over_owed = true;
        }
    }

    pub fn take_carry_over(&mut self) -> bool {
        std::mem::take(&mut self.carry_over_owed)
    }

    /// The next choice of what to send leaves an owed carry-over where it is.
    ///
    /// Recording a finished consolidation sets this, because that recording has already cleared
    /// the consolidating flag. The choice takes the skip once, so a later round can send the
    /// carry-over.
    pub fn skip_carry_over(&mut self) {
        self.carry_over_skipped = true;
    }

    pub fn take_skipped_carry_over(&mut self) -> bool {
        std::mem::take(&mut self.carry_over_skipped)
    }

    pub fn carry_over_is_owed(&self) -> bool {
        self.carry_over_owed
    }

    pub fn begin_consolidation(&mut self) {
        self.consolidating = true;
    }

    pub fn consolidating_now(&self) -> bool {
        self.consolidating
    }

    pub fn end_consolidation(&mut self) -> bool {
        std::mem::take(&mut self.consolidating)
    }

    pub fn request_bot(&mut self, slug: String, conversation: Option<ConversationAt>) {
        self.bot_open = Some(BotOpen { slug, conversation });
    }

    pub fn take_bot_open(&mut self) -> Option<BotOpen> {
        self.bot_open.take()
    }

    /// The map the open session holds, for the memory view's standing.
    ///
    /// `None` when no session is open, which is a map that trusts nothing.
    pub fn memory_map(&self) -> Option<TrustStore> {
        self.memory_map.clone()
    }

    pub fn set_memory_map(&mut self, trust: Option<TrustStore>) {
        self.memory_map = trust;
    }

    /// The map a turn of this session is using, copied here for the memory pane.
    ///
    /// The pane cannot see the answers the event loop holds. The loop calls this with that map
    /// on the key the pane is about to read.
    pub fn note_the_sessions_map(&mut self, trust: TrustStore) {
        if self.bot.is_some() {
            self.memory_map = Some(trust);
        }
    }

    pub fn return_to_the_list(&mut self) {
        self.return_to_the_list = true;
    }

    pub fn take_return_to_the_list(&mut self) -> bool {
        std::mem::take(&mut self.return_to_the_list)
    }

    pub fn share_confirmed_directories(&self) -> Rc<RefCell<Vec<std::path::PathBuf>>> {
        Rc::clone(&self.confirmed_cd)
    }

    pub fn use_confirmed_directories(&mut self, confirmed: Rc<RefCell<Vec<std::path::PathBuf>>>) {
        self.confirmed_cd = confirmed;
    }

    pub fn note_confirmed_directory(&self, path: std::path::PathBuf) {
        let path = spelling_a_bot_records(path);
        let mut confirmed = self.confirmed_cd.borrow_mut();
        if !confirmed.iter().any(|have| have == &path) {
            confirmed.push(path);
        }
    }

    pub fn confirmed_directories(&self) -> Vec<std::path::PathBuf> {
        self.confirmed_cd.borrow().clone()
    }

    pub fn remember_workspace_before_the_bot(&mut self, workspace: bravebot_agent::Workspace) {
        self.before_the_bot = Some(workspace);
    }

    /// The workspace a bot session should leave behind. A typed `/cd` keeps the directory it
    /// confirmed. The move into the bot's folder does not.
    ///
    /// The answers about the shared skill directories go with whichever is handed back, since the
    /// workspace from before the move was set aside before the question was asked (INSTR-18).
    pub fn workspace_to_leave_with(
        &self,
        current: bravebot_agent::Workspace,
    ) -> bravebot_agent::Workspace {
        if self.root_was_confirmed(current.root()) {
            return current;
        }
        let Some(mut before) = self.before_the_bot.clone() else {
            return current;
        };
        before.take_shared_skills_answers_from(&current);
        before
    }

    /// Whether a typed `/cd` confirmed `root`. A `\\?\` drive path of any length and a `\\?\UNC`
    /// path are the same directory as the ordinary spelling.
    pub fn root_was_confirmed(&self, root: &std::path::Path) -> bool {
        let root = spelling_a_bot_records(root.to_path_buf());
        self.confirmed_directories()
            .iter()
            .any(|path| spelling_a_bot_records(path.clone()) == root)
    }

    /// A bot turn refused before it was sent is not a turn. The prompt goes back before the refusal
    /// is noted, unless the box already holds a draft: a note first is another transcript entry,
    /// and the prompt then stays sent. A stop recorded because the box or the queue was taken is
    /// removed. Putting the prompt back onto the queue would send it again as soon as the session
    /// is idle.
    pub fn unwind_a_refused_bot_turn(&mut self, prompt: &str, why: impl Into<String>) {
        let queued = !self.queued.is_empty();
        let draft = !self.input.trim().is_empty();
        if !self.restore(prompt) && (queued || draft) {
            if self
                .transcript
                .last()
                .is_some_and(|entry| entry.speaker == Speaker::Stopped)
            {
                self.transcript.pop();
            }
            if !draft {
                let at = self.turn_start.transcript_len;
                if at < self.transcript.len() {
                    self.transcript.remove(at);
                }
                let returning = self
                    .shown_exactly(prompt)
                    .unwrap_or_else(|| self.folded(prompt));
                self.set_input(returning);
                self.return_what_the_turn_took();
            }
        }
        self.note(why);
        self.turns = self.turn_start.turns;
        self.turn_in_flight = false;
        self.turn_places.remove(&(self.turn_start.turns + 1));
        // A consolidation the gate refused never ran, so the next typed line is not one.
        self.consolidating = false;
    }

    pub fn model_from_the_definition(&self) -> Option<String> {
        self.model_from_the_definition.clone()
    }

    pub fn note_model_from_the_definition(&mut self, model: String) {
        self.model_from_the_definition = Some(model);
    }

    pub fn clear_model_from_the_definition(&mut self) {
        self.model_from_the_definition = None;
    }

    pub fn use_model(&mut self, model: Option<String>) {
        self.model = model;
    }
}

/// The spelling a bot's row and its confirmed-folder list can hold.
///
/// Windows resolves a drive path as `\\?\C:\...` and a share as `\\?\UNC\server\share\...`.
/// [`bravebot_agent::bots::is_absolute_path`] rejects the `\\?\` prefix, so a turn in that spelling
/// would be refused and the conversation would not be recorded. The prefix comes off at any length.
/// A path that is not one of those two stays as it is, including one that is not text.
pub fn spelling_a_bot_records(path: std::path::PathBuf) -> std::path::PathBuf {
    let Some(text) = path.to_str() else {
        return path;
    };
    let Some(rest) = text.strip_prefix(r"\\?\") else {
        return path;
    };
    if let Some(share) = rest.strip_prefix(r"UNC\") {
        return std::path::PathBuf::from(format!(r"\\{share}"));
    }
    let bytes = rest.as_bytes();
    let drive =
        bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\';
    if drive {
        std::path::PathBuf::from(rest)
    } else {
        path
    }
}

/// A bot the panes asked the phase to open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BotOpen {
    pub slug: String,
    pub conversation: Option<ConversationAt>,
}

/// The id alone is not the identity, because the same id can be recorded in two directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationAt {
    pub id: String,
    pub directory: String,
}
