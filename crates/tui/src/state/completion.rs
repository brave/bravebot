//! Completion of the word at the caret: skills, definitions, sessions and arguments.

use super::*;

/// A definition picked from the `@` list for the line in the box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pick {
    /// The definition's name, as the list offered it.
    pub name: String,
    /// What the pick wrote into the line, which is how the line says the pick stands.
    pub marker: String,
}

/// What a half-typed line could still become.
///
/// One kind at a time: a word opening with a slash is a command or a skill's name, and one opening
/// with an `@` is a file reference, so the keys that walk the list never have to ask which of the
/// two they are walking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Offered {
    /// Nothing is being typed towards, so the list is closed.
    Nothing,
    /// The commands first and then the skills, walked as one list. Commands only where the word is
    /// the whole line, since anywhere else a command is a prompt.
    Slash {
        commands: Vec<crate::command_table::Command>,
        skills: Vec<crate::skills::Skill>,
    },
    Files(Vec<bravebot_mentions::Entry>),
    /// Every key and marker, listed under the box. Not a completion: there is nothing to choose,
    /// which is why the keys that walk a list leave this one alone.
    Shortcuts,
}

/// How long an answer from [`Session::offered`] is trusted without the line changing.
const OFFERED_FRESH: Duration = Duration::from_secs(2);

/// What [`Session::offered`] answered, with everything it answered from.
#[derive(Debug)]
pub(crate) struct OfferedFor {
    at: Instant,
    epoch: u64,
    status: Status,
    shortcuts: bool,
    shell: bool,
    input: String,
    caret: usize,
    workspace: std::path::PathBuf,
    reference_sources: Vec<(String, std::path::PathBuf)>,
    offered: Offered,
}

impl Session {
    /// Hold the skills a slash word could become while the line holds a slash word, and let them go
    /// once it holds none.
    ///
    /// Held for the whole line rather than for the word being typed, because the names are also
    /// what says a finished word is a skill, drawn in its own colour with what it takes after it.
    pub fn settle_skills(&mut self, resolve: impl FnOnce() -> Vec<crate::skills::Skill>) {
        let typing =
            !self.shell && self.status != Status::Working && crate::skills::mentioned(&self.input);
        match (typing, self.skills.is_some()) {
            (true, false) => {
                self.skills = Some(resolve());
                self.offered_epoch += 1;
            }
            (false, true) => {
                self.skills = None;
                self.offered_epoch += 1;
            }
            _ => {}
        }
    }

    /// Hold the past sessions an `@` could name while the caret follows a reference, and let them
    /// go once it does not.
    ///
    /// `resolve` returns a row for each session of the directory, newest first, and is called once
    /// per reference rather than once per key.
    pub fn settle_sessions(&mut self, resolve: impl FnOnce() -> Vec<bravebot_mentions::Entry>) {
        let typing = !self.shell
            && self.status != Status::Working
            && bravebot_mentions::typed_reference(self.slash_head()).is_some();
        match (typing, self.past_sessions.is_some()) {
            (true, false) => {
                self.past_sessions = Some(resolve());
                self.offered_epoch += 1;
            }
            (false, true) => {
                self.past_sessions = None;
                self.offered_epoch += 1;
            }
            _ => {}
        }
    }

    /// Hold the definitions an `@` could address the line to while the caret follows a reference,
    /// and let them go once it does not.
    ///
    /// `resolve` returns a row for each definition the session resolves, and is called once per
    /// reference rather than once per key.
    pub fn settle_definitions(&mut self, resolve: impl FnOnce() -> Vec<bravebot_mentions::Entry>) {
        let typing = !self.shell
            && self.status != Status::Working
            && bravebot_mentions::typed_reference(self.slash_head()).is_some();
        match (typing, self.definitions_offered.is_some()) {
            (true, false) => {
                self.definitions_offered = Some(resolve());
                self.offered_epoch += 1;
            }
            (false, true) => {
                self.definitions_offered = None;
                self.offered_epoch += 1;
            }
            _ => {}
        }
    }

    /// The skills held while a slash word is being typed, and none otherwise.
    ///
    /// None while work runs, even if the line that started it was holding some: the loop that
    /// calls [`Session::settle_skills`] is not reached again until the work ends, so what was held
    /// when Enter was pressed would otherwise be drawn as recognised for the whole turn.
    pub fn held_skills(&self) -> &[crate::skills::Skill] {
        if self.status == Status::Working {
            return &[];
        }
        self.skills.as_deref().unwrap_or_default()
    }

    /// Forget what was last offered, so the next [`Session::offered`] reads the disk again.
    ///
    /// Called as each key is taken, which is what keeps a list that is up honest about a file that
    /// has gone since it was drawn, while the many callers a key press has share one reading.
    pub fn reread_offers(&mut self) {
        self.offered_epoch += 1;
    }

    /// What the half-typed line could still become: a command or a skill, or a file reference.
    ///
    /// Asked at least once a frame and by about twenty callers a key press, and answering reads a
    /// directory after an `@`, so the answer is kept for as long as everything it was worked out
    /// from is unchanged: the line, the mode, the directories and the skills and sessions held.
    /// Kept for [`OFFERED_FRESH`] at most, since the one thing that changes it unseen is the disk.
    pub fn offered(&self) -> Offered {
        self.offered_memo
            .get(
                |kept| {
                    kept.at.elapsed() < OFFERED_FRESH
                        && kept.epoch == self.offered_epoch
                        && kept.status == self.status
                        && kept.shortcuts == self.shortcuts
                        && kept.shell == self.shell
                        && kept.input == self.input
                        && kept.caret == self.caret
                        && kept.workspace == self.workspace
                        && kept.reference_sources == self.reference_sources
                },
                || OfferedFor {
                    at: Instant::now(),
                    epoch: self.offered_epoch,
                    status: self.status,
                    shortcuts: self.shortcuts,
                    shell: self.shell,
                    input: self.input.clone(),
                    caret: self.caret,
                    workspace: self.workspace.clone(),
                    reference_sources: self.reference_sources.clone(),
                    offered: self.compute_offered(),
                },
            )
            .offered
            .clone()
    }

    /// Worked out afresh, reading whatever it has to from the disk.
    ///
    /// One of the two at most. Both are the last word, and a word opens with a slash or with an
    /// `@`, so nothing can be both.
    fn compute_offered(&self) -> Offered {
        // First, before either guard below. The list of keys is documentation somebody asked for by
        // pressing a key, not machinery for finishing the line, so neither a turn in flight nor a
        // command line has anything to say about it. It takes the place of what is offered, since
        // the two answer the same space and only one of them was asked for.
        //
        // Answered after the guards, the flag was set by the press and the list had nowhere to go,
        // so `?` during a turn did nothing on screen and then put the list up unasked when the turn
        // ended. A turn going somewhere the person did not want is when they most want a key.
        if self.shortcuts {
            return Offered::Shortcuts;
        }
        // A command typed while work runs is carried out or queued (CMD-8), so the words are
        // offered to be found. Skills and files are not: the skills are not read while work runs.
        if self.status == Status::Working {
            let commands = if self.shell {
                Vec::new()
            } else {
                self.commands_before_the_caret()
            };
            return if commands.is_empty() {
                Offered::Nothing
            } else {
                Offered::Slash {
                    commands,
                    skills: Vec::new(),
                }
            };
        }
        // A command line is neither a slash command nor a sentence with a file reference in it.
        // `/usr/bin/env` and an address with an `@` in it are ordinary arguments here, and
        // completing either would rewrite the line under someone typing a path.
        if self.shell {
            return Offered::Nothing;
        }
        let commands = self.commands_before_the_caret();
        let skills = match &self.skills {
            Some(held) => crate::skills::offered_for(held, self.slash_head())
                .into_iter()
                // A prompt of a server is taken with a stub for each argument, which would be
                // written in front of the text after the caret and read as that text's arguments.
                .filter(|skill| !self.text_follows_the_slash_head() || !skill.is_a_server_prompt())
                .collect(),
            None => Vec::new(),
        };
        if !commands.is_empty() || !skills.is_empty() {
            return Offered::Slash { commands, skills };
        }
        match bravebot_mentions::typed_reference(self.slash_head()) {
            Some(typed) => {
                // Ahead of the files, where `bravebot-mentions` puts them for both front ends: a
                // person who types `@` is most often addressing somebody.
                let mut entries = bravebot_mentions::definitions_matching(
                    &typed,
                    self.definitions_offered.as_deref().unwrap_or_default(),
                );
                entries.extend(bravebot_mentions::matching(
                    &self.workspace,
                    &typed,
                    &self.reference_sources,
                ));
                // After the files: a session is named by a title or an id rather than walked
                // into, and a path being typed towards is what a person most often means.
                entries.extend(self.sessions_matching(&typed));
                if entries.is_empty() {
                    Offered::Nothing
                } else {
                    Offered::Files(entries)
                }
            }
            None => Offered::Nothing,
        }
    }

    /// The past sessions a half-typed reference could still become: those whose reference starts
    /// with it, and, for words that are no path, those whose title holds them.
    fn sessions_matching(&self, typed: &str) -> Vec<bravebot_mentions::Entry> {
        const MOST: usize = 10;
        let Some(held) = &self.past_sessions else {
            return Vec::new();
        };
        let wanted = typed.to_lowercase();
        held.iter()
            .filter(|row| {
                typed.is_empty()
                    || row.path.starts_with(typed)
                    || (!typed.contains('/')
                        && row
                            .title
                            .as_deref()
                            .is_some_and(|title| title.to_lowercase().contains(&wanted)))
            })
            .take(MOST)
            .cloned()
            .collect()
    }

    /// The commands the half-typed line could still become.
    pub fn completions(&self) -> Vec<crate::command_table::Command> {
        match self.offered() {
            Offered::Slash { commands, .. } => commands,
            _ => Vec::new(),
        }
    }

    /// Which offered command is under the cursor, or `None` when no command is offered.
    ///
    /// Clamped here rather than when the input changes, because the list is a function of the
    /// input: typing a letter can shorten it, and a cursor past the end would otherwise choose
    /// nothing at the moment Tab was pressed.
    pub fn highlighted_completion(&self) -> Option<crate::command_table::Command> {
        let Offered::Slash { commands, skills } = self.offered() else {
            return None;
        };
        let at = self.completion.min(commands.len() + skills.len() - 1);
        commands.get(at).copied()
    }

    /// Which offered skill is under the cursor, or `None` when the cursor is on a command or no
    /// skill is offered.
    pub fn highlighted_skill(&self) -> Option<crate::skills::Skill> {
        let Offered::Slash { commands, skills } = self.offered() else {
            return None;
        };
        let at = self.completion.min(commands.len() + skills.len() - 1);
        skills.get(at.checked_sub(commands.len())?).cloned()
    }

    /// Which offered file is under the cursor, or `None` when no file is offered.
    pub fn highlighted_entry(&self) -> Option<bravebot_mentions::Entry> {
        let Offered::Files(entries) = self.offered() else {
            return None;
        };
        entries
            .get(self.completion.min(entries.len().saturating_sub(1)))
            .cloned()
    }

    /// Whether something is being offered, so the keys that walk the list belong to it.
    ///
    /// The shortcuts are not: there is nothing to choose among them, so Tab and the arrows keep
    /// meaning what they mean everywhere else while the list is up.
    pub fn is_completing(&self) -> bool {
        matches!(self.offered(), Offered::Slash { .. } | Offered::Files(_))
    }

    /// Whether taking what is offered would change the line.
    ///
    /// What Enter turns on. Tab may be pressed on a finished word harmlessly, but Enter has to
    /// choose between completing and sending, and a prompt ending in `@README.md` is a finished
    /// sentence even though the word is still what the list is about. Completing there would leave
    /// a user pressing Enter twice to say something perfectly well formed.
    pub fn completion_would_change_the_line(&self) -> bool {
        match self.offered() {
            Offered::Nothing | Offered::Shortcuts => false,
            Offered::Slash { skills, .. } => {
                let typed = crate::skills::typed(self.slash_head());
                // A skill's name typed in full is a finished sentence, as a file's is, whatever
                // the untouched cursor is on: `/review` names a skill of its own while `/review-pr`
                // or a command sharing the letters is listed above it.
                if self.completion == 0
                    && typed.is_some_and(|typed| skills.iter().any(|skill| skill.name == typed))
                {
                    return false;
                }
                if let Some(command) = self.highlighted_completion() {
                    return crate::command_table::enter_takes_the_row(self.slash_head(), &command);
                }
                self.highlighted_skill()
                    .zip(typed)
                    .is_some_and(|(skill, typed)| skill.name != typed)
            }
            Offered::Files(entries) => {
                let Some(typed) = bravebot_mentions::typed_reference(self.slash_head()) else {
                    return false;
                };
                bravebot_mentions::enter_completes(
                    &self.workspace,
                    &typed,
                    &entries,
                    self.completion,
                    &self.reference_sources,
                )
            }
        }
    }

    /// How many things are offered, which is what bounds the cursor that walks them.
    pub fn offered_count(&self) -> usize {
        match self.offered() {
            Offered::Slash { commands, skills } => commands.len() + skills.len(),
            Offered::Files(entries) => entries.len(),
            Offered::Nothing | Offered::Shortcuts => 0,
        }
    }

    /// Where the cursor is among what is offered, which the frame keeps in view when the list is
    /// longer than the room under the box. Not held to the list's length: the caller clamps it to
    /// the list it is drawing.
    pub fn completion_cursor(&self) -> usize {
        self.completion
    }

    /// Move down what is offered, stopping at the end.
    pub fn next_completion(&mut self) {
        let last = self.offered_count().saturating_sub(1);
        self.completion = (self.completion + 1).min(last);
    }

    /// Move up what is offered, stopping at the top.
    pub fn previous_completion(&mut self) {
        self.completion = self.completion.saturating_sub(1);
    }

    /// Put the cursor on the item at `index` of what is offered, stopping at the last (MOUSE-15).
    pub fn select_completion(&mut self, index: usize) {
        self.completion = index.min(self.offered_count().saturating_sub(1));
    }

    /// Move the cursor `rows` items down what is offered, or up, stopping at the last and the first
    /// (MOUSE-46).
    pub fn walk_completions(&mut self, rows: u16, down: bool) {
        for _ in 0..rows {
            if down {
                self.next_completion();
            } else {
                self.previous_completion();
            }
        }
    }

    /// Which item of what is offered is drawn at a cell, as the last frame drew the list, where
    /// there is a list to choose from and the cell is on a row of it.
    pub fn completion_at(&self, row: u16, column: u16) -> Option<usize> {
        match self.target_at(row, column)?.hit {
            Hit::Item(index) => Some(index),
            _ => None,
        }
    }

    /// Take what is under the cursor.
    ///
    /// A command replaces the whole line, since a command *is* the line. A skill or a file
    /// replaces only the half-typed word, because the rest is the sentence it was written into.
    ///
    /// None adds a trailing space where there is more to type: a command expecting an argument
    /// gets one, and so do a skill and a file, while a directory does not, so the path can be
    /// typed onwards into it. A server's prompt gets the names of its required arguments instead,
    /// each as `name=` with the caret after the last, so the person gives values and types no name.
    pub fn accept_completion(&mut self) {
        match self.offered() {
            Offered::Slash { .. } => {
                if let Some(command) = self.highlighted_completion() {
                    let word = if command.argument.is_empty() {
                        command.name.to_string()
                    } else {
                        format!("{} ", command.name)
                    };
                    self.write_slash_word("", &word);
                } else if let Some(skill) = self.highlighted_skill() {
                    let start = self.last_word_starts_at();
                    if !self
                        .slash_head()
                        .get(start..)
                        .is_some_and(|word| word.starts_with('/'))
                    {
                        return;
                    }
                    let kept = self.input[..start].to_string();
                    self.write_slash_word(&kept, &skill.taken_as());
                } else {
                    return;
                }
            }
            Offered::Files(_) => {
                let Some(entry) = self.highlighted_entry() else {
                    return;
                };
                if entry.kind == bravebot_mentions::Kind::Definition {
                    self.pick_definition(&entry.path);
                    return;
                }
                // The `@` that opened the reference is the one at the head of the last word
                // before the caret, not the last `@` in the line. A file may have one in its
                // name, and cutting there rebuilds the line around a path nobody chose:
                // `@logo@2` plus the offered `logo@2x.png` becomes `@logo@logo@2x.png`.
                let head = self.slash_head();
                let start = bravebot_mentions::last_word_starts_at(head);
                let Some((kept, word)) = head.split_at_checked(start) else {
                    return;
                };
                if !word.starts_with('@') {
                    return;
                }
                // Escaped, so a name holding whitespace or a backslash is still one word, and the
                // same name, when the line is read back.
                let path = bravebot_mentions::escape(&entry.path);
                let written = format!("{kept}@{path}");
                let tail = self.text_after_the_slash_head();
                self.write_reference_word(&written, &tail, !entry.is_directory);
            }
            Offered::Nothing | Offered::Shortcuts => return,
        }
        // A choice from a list drawn over the line rather than typing, so `.` does not make it again:
        // a file chosen this way would be named a second time.
        if let Some(inserting) = &mut self.inserting {
            inserting.change = None;
        }
        self.completion = 0;
    }

    /// Address the line to the definition `name`: the word being typed is replaced by the marker of
    /// the pick, and the definition is staged beside the line (ADDRESS-2, MEMORY-14).
    ///
    /// Nothing is named in the line, so what the pick adds is the marker alone, written where the
    /// word was and followed by a space. A line holds one pick: the marker of an earlier one is
    /// taken out. The name is one the list offered, taken from the set the session resolved, and is
    /// checked against that set again when the line is sent.
    fn pick_definition(&mut self, name: &str) {
        let head = self.slash_head();
        let start = bravebot_mentions::last_word_starts_at(head);
        let Some((kept, word)) = head.split_at_checked(start) else {
            return;
        };
        if !word.starts_with('@') {
            return;
        }
        let marker = bravebot_mentions::marker(name, name);
        let mut kept = kept.to_string();
        let mut tail = self.text_after_the_slash_head();
        // A line holds one pick, so a second takes the first one's marker out of the line, from
        // the text before the word or from the text after the caret.
        if let Some(earlier) = self.pick.take() {
            if bravebot_mentions::marker_in(&kept, &earlier.marker) {
                let without = bravebot_mentions::without_marker(&kept, &earlier.marker);
                kept = if without.is_empty() {
                    without
                } else {
                    format!("{without} ")
                };
            }
            if bravebot_mentions::marker_in(&tail, &earlier.marker) {
                tail = tail
                    .replace(&format!("{} ", earlier.marker), "")
                    .replace(&earlier.marker, "");
            }
        }
        self.write_reference_word(&format!("{kept}{marker}"), &tail, true);
        self.pick = Some(Pick {
            name: name.to_string(),
            marker,
        });
        if let Some(inserting) = &mut self.inserting {
            inserting.change = None;
        }
    }

    /// Whether the line in the box is addressed by a pick that still stands: the marker it wrote is
    /// in the line. Taking the marker out is how a person changes their mind, as it is for a
    /// dropped file (DROP-6).
    pub fn pick_stands(&self) -> bool {
        !self.shell
            && self
                .pick
                .as_ref()
                .is_some_and(|pick| bravebot_mentions::marker_in(&self.input, &pick.marker))
    }

    /// Take the line as the `/agent` argument its pick makes of it: the definition's name and the
    /// line without the marker, with what the line carried.
    ///
    /// The same argument `/agent <name> <task>` carries, so the line takes the same road from here
    /// and is settled against the same set. `None` where no pick stands.
    pub fn take_summons(&mut self) -> Option<Commanded> {
        if !self.pick_stands() {
            return None;
        }
        let pick = self.pick.take()?;
        let mut commanded = self.take_command_remembered_as(|line| {
            let task = bravebot_mentions::without_marker(line, &pick.marker);
            format!(
                "{} {} {task}",
                crate::command_table::AGENT_COMMAND,
                pick.name
            )
        });
        let task = bravebot_mentions::without_marker(&commanded.line, &pick.marker);
        commanded.line = format!("{} {task}", pick.name);
        Some(commanded)
    }

    /// Put the line in the box as the `/agent` line its pick makes of it, for the queue, which
    /// carries commands by their words. `false` where no pick stands.
    pub fn pick_into_the_line(&mut self) -> bool {
        if !self.pick_stands() {
            return false;
        }
        let Some(pick) = self.pick.take() else {
            return false;
        };
        let task = bravebot_mentions::without_marker(&self.input, &pick.marker);
        self.put_in_the_box(format!("/agent {} {task}", pick.name));
        true
    }

    /// What Tab would make of a level started after `/effort `, with the caret at the end of it.
    pub fn argument_completion(&self) -> Option<String> {
        if self.shell || self.caret() != self.input.len() {
            return None;
        }
        let skills: Vec<&str> = self
            .held_skills()
            .iter()
            .map(|skill| skill.name.as_str())
            .collect();
        crate::command_table::complete_argument(&self.input, &skills)
    }

    /// Finish the level started after `/effort ` as far as the levels that fit it agree.
    pub fn accept_argument_completion(&mut self) {
        if let Some(line) = self.argument_completion() {
            self.put_in_the_box(line);
        }
    }

    /// The line up to the caret, which is what a slash word or an `@` reference is completed from.
    ///
    /// What follows the caret was written before the word and is neither read nor replaced, so a
    /// word put in front of a sentence is offered as it is at the end of one. In NORMAL and
    /// VISUAL mode the caret is on a character and not between two, so the character under it is
    /// the last one typed.
    fn slash_head(&self) -> &str {
        let end = if self.vi_normal() {
            self.input
                .get(self.caret..)
                .and_then(|rest| rest.chars().next())
                .map_or(self.caret, |under| self.caret + under.len_utf8())
        } else {
            self.caret
        };
        self.input.get(..end).unwrap_or(&self.input)
    }

    /// What follows [`Session::slash_head`], which a completion leaves as it was.
    fn text_after_the_slash_head(&self) -> String {
        self.input
            .get(self.slash_head().len()..)
            .unwrap_or_default()
            .to_string()
    }

    /// Whether the line goes on after [`Session::slash_head`].
    fn text_follows_the_slash_head(&self) -> bool {
        self.slash_head().len() < self.input.len()
    }

    /// The commands the slash word before the caret could still become.
    ///
    /// None once the word is settled by a space, and so none for the word `/model session` is
    /// offered after, which is written over the whole line.
    fn commands_before_the_caret(&self) -> Vec<crate::command_table::Command> {
        let head = self.slash_head();
        if self.text_follows_the_slash_head() && head.trim_start().contains(char::is_whitespace) {
            return Vec::new();
        }
        crate::command_table::completions(head)
    }

    /// Write `word` where the slash word before the caret begins, after `kept`, and leave the text
    /// after the caret as it was.
    ///
    /// A word ending where the line does is the whole of what the box holds, with the caret at its
    /// end. Where text follows, a space keeps the word from running into it, the one already there
    /// where there is one, and the caret goes after that space to carry on from.
    fn write_slash_word(&mut self, kept: &str, word: &str) {
        let tail = self
            .input
            .get(self.slash_head().len()..)
            .unwrap_or_default()
            .to_string();
        if tail.is_empty() {
            self.put_in_the_box(format!("{kept}{word}"));
            return;
        }
        let written = format!("{kept}{}", word.trim_end());
        let gap = if tail.starts_with(char::is_whitespace) {
            ""
        } else {
            " "
        };
        let step = if gap.is_empty() {
            tail.chars().next().map_or(0, char::len_utf8)
        } else {
            gap.len()
        };
        let caret = written.len() + step;
        self.put_in_the_box(format!("{written}{gap}{tail}"));
        self.caret = caret;
    }

    /// Write `written`, which ends with the reference or marker taken, and leave the text after the
    /// caret as it was.
    ///
    /// Where nothing follows, a finished word gets the space that closes it and a directory gets
    /// none, so the path goes on. Where text follows, a space keeps the word from running into it,
    /// the one already there where there is one. The caret goes after that space for a finished
    /// word and directly after a directory's slash.
    fn write_reference_word(&mut self, written: &str, tail: &str, finished: bool) {
        if tail.is_empty() {
            let closing = if finished { " " } else { "" };
            self.put_in_the_box(format!("{written}{closing}"));
            return;
        }
        let gap = if tail.starts_with(char::is_whitespace) {
            ""
        } else {
            " "
        };
        let caret = if !finished {
            written.len()
        } else if gap.is_empty() {
            written.len() + tail.chars().next().map_or(0, char::len_utf8)
        } else {
            written.len() + gap.len()
        };
        self.put_in_the_box(format!("{written}{gap}{tail}"));
        self.caret = caret;
    }

    /// Where the last word before the caret begins, which is where a completion of it is written.
    fn last_word_starts_at(&self) -> usize {
        self.slash_head()
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_whitespace())
            .map_or(0, |(at, c)| at + c.len_utf8())
    }
}
