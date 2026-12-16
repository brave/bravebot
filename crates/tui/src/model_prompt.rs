//! Choosing which model to think with.
//!
//! Shown by `/model`. The list comes from the endpoints rather than from a set compiled in, so it
//! is whatever the backends actually offer today, and the choice is written to `~/.bravebot`: it
//! outlives the session that made it and applies in every directory.
//!
//! Drawn as a centred panel over the session, the shape every other question here takes. Typing
//! narrows the list, and the rows are grouped under the service that answers them, because a
//! roster is now several rosters at once: Brave's, a Bedrock account's, and whatever a gateway
//! serves, which on its own runs to hundreds of names.
//!
//! Nothing labelled is involved and nothing is quarantined. The names never reach a model: they
//! are drawn for a person, who picks one, and what they picked becomes the `model` field of later
//! requests. That field is routing, and a person choosing it off a list they read is the
//! endorsement for it, the same way a person approving a write destination is.
//!
//! A section can be folded to its heading, so a service with hundreds of models can be put out of
//! the way to reach the ones under it, and the page keys walk the list a screenful at a time. The
//! heading of a folded section is a row the cursor stops on, so a list folded entirely can still be
//! walked, and a section is opened from its heading. A heading is never taken as the model.

use bravebot_aichat::models::Model;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Constraint, Direction, Layout, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::mpsc;

use crate::list_picker::{self, Placed};
use crate::select::{self, Click};
use crate::theme;
use crate::wrap::display_width;
use bravebot_i18n::t;
use unicode_width::UnicodeWidthChar;

/// What a listing asked for in the background sends as the services behind it answer
/// ([BACKEND-64](../../../docs/specs/backends.md#BACKEND-64)).
///
/// One message per service rather than one for the whole roster, so a picker draws a service's rows
/// the moment they arrive and does not hold them behind the slowest service still being asked.
#[derive(Debug)]
pub enum Listed {
    /// One service answered: its rows, at the position [BACKEND-4] gives it among every other
    /// service's, and the sentence to say instead where it could not be read
    /// ([BACKEND-19](../../../docs/specs/backends.md#BACKEND-19)).
    ///
    /// [BACKEND-4]: ../../../docs/specs/backends.md#BACKEND-4
    Settled {
        slot: usize,
        rows: Vec<Model>,
        problem: Option<String>,
    },
    /// Every service has answered. No more rows are coming.
    Done,
    /// Nothing could be offered at all, and why.
    Failed(String),
}

/// What [`Picker::settle`] found.
#[derive(Debug, PartialEq, Eq)]
pub enum Arrival {
    /// Nothing has arrived, or nothing was being waited for.
    Nothing,
    /// The rows arrived. These are the sentences about services whose rows could not be read.
    Rows(Vec<String>),
    /// There is no list to choose from. This is why.
    Failed(String),
}

/// How long a pick lasts: every later session, this project, or the one session it is made in.
///
/// Chosen by the word the person typed after `/model` and by Tab in the picker, and by nothing
/// else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Scope {
    /// The pick is recorded globally, so the next session opens on it. What `/model` does.
    #[default]
    EverySession,
    /// The pick is recorded for this project. What `/model project` does.
    ThisProject,
    /// The pick is in force here and recorded nowhere. What `/model session` does.
    ThisSession,
}

impl Scope {
    /// The next scope in Tab order: every session, then this project, then this session only.
    pub fn next(self) -> Self {
        match self {
            Scope::EverySession => Scope::ThisProject,
            Scope::ThisProject => Scope::ThisSession,
            Scope::ThisSession => Scope::EverySession,
        }
    }

    /// The previous scope in Shift-Tab order.
    pub fn prev(self) -> Self {
        match self {
            Scope::EverySession => Scope::ThisSession,
            Scope::ThisProject => Scope::EverySession,
            Scope::ThisSession => Scope::ThisProject,
        }
    }
}

/// What the picker is showing and where the cursor is.
#[derive(Debug)]
pub struct Picker {
    /// Everything on offer so far, in the order the roster was composed in: flattened from `chunks`
    /// every time one more of them arrives.
    models: Vec<Model>,
    /// Each service's rows that have arrived, keyed by the slot [BACKEND-4] gives it, so a service
    /// that answers out of turn still lands in that order once `models` is next flattened from this.
    ///
    /// [BACKEND-4]: ../../../docs/specs/backends.md#BACKEND-4
    chunks: BTreeMap<usize, Vec<Model>>,
    /// What has been typed to narrow it.
    search: String,
    /// Which of the matching models is under the cursor.
    selected: usize,
    /// The one in use when the picker opened, so it can be marked as current.
    current: Option<String>,
    /// Where the rows will come from, while the endpoints are still being asked for them.
    listing: Option<mpsc::Receiver<Listed>>,
    /// The first row drawn, held where a press left it: a press moves the cursor to a model that is
    /// already drawn and the rows stay where they are, so a second press on the same cell is on the
    /// same model. A key, a turn of the wheel or a letter typed lets go of it, and the list moves as
    /// it always did.
    held_from: Option<usize>,
    /// A model a prompt file named, for the cursor to open on instead of the one in use (CMD-17).
    wanted: Option<String>,
    /// The services whose section is folded: the heading is drawn and the models under it are not,
    /// so no key stops on them and none of them can be taken. The cursor stops on the heading
    /// instead, which `selected` records as the first model of the section.
    folded: Vec<String>,
    /// How many rows tall the list was when it was last drawn, for a page key to move by. Set by
    /// [`draw`], the one place that knows how much room the panel came out with.
    page: Cell<usize>,
    /// How long the pick lasts, which Enter takes along with the row.
    scope: Scope,
    /// Whether the picker is selecting the image-generation model (`/image-model`) rather than
    /// the main conversation model (`/model`).
    image: bool,
    /// Whether a key or the mouse has put the cursor somewhere since the picker opened.
    ///
    /// Unset, [`Picker::grow`] keeps looking for the model a prompt file named or the one in use
    /// among each arrival, since the configured rows a settings file names often answer before the
    /// service carrying that model does, and holding the cursor by key would leave it on whatever
    /// arrived first rather than on the model the person opened the picker to find.
    moved: bool,
}

impl Picker {
    /// Open on the model in use, since that is the row a user is looking for.
    pub fn new(models: Vec<Model>, current: Option<&str>) -> Self {
        let mut picker = Self {
            models,
            chunks: BTreeMap::new(),
            search: String::new(),
            selected: 0,
            current: current.map(str::to_string),
            listing: None,
            held_from: None,
            wanted: None,
            folded: Vec::new(),
            page: Cell::new(0),
            scope: Scope::EverySession,
            image: false,
            moved: false,
        };
        picker.select_current();
        picker
    }

    /// Open in `scope`, which Tab changes while the picker is open.
    pub fn starting_in(mut self, scope: Scope) -> Self {
        self.scope = scope;
        self
    }

    /// Label the panel for `/image-model` rather than `/model`.
    pub fn for_image_models(mut self) -> Self {
        self.image = true;
        self
    }

    /// How long the pick lasts if Enter is pressed now.
    pub fn scope(&self) -> Scope {
        self.scope
    }

    /// Open with no rows, to take them from `listing` when the endpoints have answered.
    ///
    /// The endpoints are asked over the network, and a picker that waited for them would leave the
    /// person looking at the line they typed `/model` on until the slowest one answered.
    pub fn loading(current: Option<&str>, listing: mpsc::Receiver<Listed>) -> Self {
        Self {
            listing: Some(listing),
            ..Self::new(Vec::new(), current)
        }
    }

    /// Open the cursor on the model with this key or name once the rows are here, where the list
    /// has one, and say so where it has not. The model in use stays marked as current.
    pub fn wanting(mut self, model: Option<String>) -> Self {
        self.wanted = model;
        self
    }

    /// Whether the rows are still being waited for.
    pub fn is_loading(&self) -> bool {
        self.listing.is_some()
    }

    /// Take whatever rows have arrived since the last call, without waiting for more.
    ///
    /// Drains every message waiting on the channel, so a pass of the loop that is slow to ask again
    /// still sees each service that answered meanwhile rather than only the last of them. What has
    /// been typed while waiting narrows the rows when they come, and the cursor goes to the model in
    /// use among the ones that match, the first time any arrive; an arrival after that keeps the
    /// cursor on the model it was already on ([`Picker::grow`]).
    pub fn settle(&mut self) -> Arrival {
        if self.listing.is_none() {
            return Arrival::Nothing;
        }
        let mut problems = Vec::new();
        let mut grew = false;
        let done = loop {
            let Some(listing) = &self.listing else {
                break None;
            };
            match listing.try_recv() {
                Err(mpsc::TryRecvError::Empty) => break None,
                Ok(Listed::Settled {
                    slot,
                    rows,
                    problem,
                }) => {
                    if !rows.is_empty() {
                        self.chunks.insert(slot, rows);
                        grew = true;
                    }
                    problems.extend(problem);
                }
                Ok(Listed::Done) => break Some(Ok(())),
                Ok(Listed::Failed(problem)) => break Some(Err(problem)),
                // The thread that was asking ended without finishing.
                Err(mpsc::TryRecvError::Disconnected) => {
                    break Some(Err(t!(model_picker_listing_lost).to_string()));
                }
            }
        };
        match done {
            Some(Err(problem)) => {
                self.listing = None;
                Arrival::Failed(problem)
            }
            Some(Ok(())) => {
                self.listing = None;
                self.grow();
                if let Some(wanted) = &self.wanted
                    && !self.holds(wanted)
                {
                    problems.push(t!(model_picker_unknown_name, model = wanted).to_string());
                }
                Arrival::Rows(problems)
            }
            None if grew => {
                self.grow();
                Arrival::Rows(problems)
            }
            None if !problems.is_empty() => Arrival::Rows(problems),
            None => Arrival::Nothing,
        }
    }

    /// Fold what [`Picker::chunks`] now holds into [`Picker::models`]. Until a key or the mouse
    /// moves the cursor, each arrival opens it on the model a prompt file named or the one in use
    /// where either has now joined the rows ([`Picker::wanted_or_current_position`]); failing
    /// that, and always once the person has moved the cursor themselves, it stays on the model it
    /// was already on ([BACKEND-64]).
    ///
    /// The configured rows BACKEND-4 asks for are usually sent before any network reply, so the
    /// first arrival often does not carry the model being looked for, and holding the cursor by key
    /// from there would leave it on whichever of those configured rows happened to answer first.
    /// Re-running the search on every arrival until the person moves the cursor or types means a
    /// later arrival that does carry that model still gets a chance to be found; where it is not
    /// found, [BACKEND-64] still has to hold, so the cursor falls back to the model it was on
    /// rather than the first row [`Picker::select_current`] would open a fresh picker on.
    ///
    /// A model found by its key survives an index shift the way a typed search already has to
    /// ([`Picker::searching`]): a later service's rows can land above an already-drawn row, since
    /// [BACKEND-4] orders the roster by configuration and not by which service answered first, and
    /// holding the cursor by index would walk it onto whatever now sits there instead.
    ///
    /// [BACKEND-4]: ../../../docs/specs/backends.md#BACKEND-4
    /// [BACKEND-64]: ../../../docs/specs/backends.md#BACKEND-64
    fn grow(&mut self) {
        let was = self.under_cursor().map(|model| model.key.clone());
        self.models = self.chunks.values().flatten().cloned().collect();
        let by_key = |picker: &Self| {
            was.as_deref()
                .and_then(|was| picker.matching().iter().position(|model| model.key == was))
        };
        if self.moved {
            if let Some(found) = by_key(self) {
                self.selected = found;
            }
        } else if let Some(found) = self.wanted_or_current_position() {
            self.selected = found;
        } else if let Some(found) = by_key(self) {
            self.selected = found;
        }
        self.held_from = None;
    }

    /// Put the cursor on the model a prompt file named, or the model in use, or the first row where
    /// neither is among the matches.
    fn select_current(&mut self) {
        self.selected = self.wanted_or_current_position().unwrap_or(0);
    }

    /// Where the model a prompt file named is among the matches, or failing that the model in use.
    fn wanted_or_current_position(&self) -> Option<usize> {
        self.wanted_position().or_else(|| {
            self.matching()
                .iter()
                .position(|model| self.is_current(model))
        })
    }

    /// Whether any model on offer, matching what has been typed or not, has this key or name.
    fn holds(&self, name: &str) -> bool {
        self.models
            .iter()
            .any(|model| model.key == name || model.display_name == name)
    }

    /// Where the model a prompt file named is among the matches, by its key and then its name.
    fn wanted_position(&self) -> Option<usize> {
        let wanted = self.wanted.as_deref()?;
        let matching = self.matching();
        matching
            .iter()
            .position(|model| model.key == wanted)
            .or_else(|| {
                matching
                    .iter()
                    .position(|model| model.display_name == wanted)
            })
    }

    /// The models matching what has been typed, grouped by the service that answers them.
    ///
    /// Matched without regard to case and anywhere in the row, because a model is remembered by a
    /// word out of the middle of its name, and by the service it is reached through as readily as
    /// by the name itself. Every word typed has to match something, so a second word narrows.
    pub fn matching(&self) -> Vec<&Model> {
        let terms: Vec<String> = self
            .search
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        let order = self.services();
        let mut hits: Vec<&Model> = self
            .models
            .iter()
            .filter(|model| matches(model, &terms))
            .collect();
        // Stable, so the order a service listed its models in survives the grouping: that order is
        // the backend's own preference, or the order somebody wrote them down in.
        hits.sort_by_key(|model| {
            order
                .iter()
                .position(|service| *service == service_of(model))
                .unwrap_or(usize::MAX)
        });
        hits
    }

    /// Every service in the roster, in the order it is first mentioned.
    ///
    /// First mention rather than alphabetical, because the roster is already composed in the order
    /// somebody should meet it: what a settings file went out of its way to name comes before the
    /// roster everybody has.
    fn services(&self) -> Vec<&str> {
        let mut seen: Vec<&str> = Vec::new();
        for model in &self.models {
            let service = service_of(model);
            if !seen.contains(&service) {
                seen.push(service);
            }
        }
        seen
    }

    /// The model under the cursor, where its section is open.
    ///
    /// A model in a folded section is not drawn, so it is not one a person has read and cannot be
    /// the one they took.
    pub fn chosen(&self) -> Option<&Model> {
        self.under_cursor()
            .filter(|model| !self.is_folded(service_of(model)))
    }

    /// The model the cursor is on, drawn or not.
    fn under_cursor(&self) -> Option<&Model> {
        self.matching().get(self.selected).copied()
    }

    fn is_folded(&self, service: &str) -> bool {
        self.folded.iter().any(|folded| folded == service)
    }

    /// Whether the cursor is on the heading of a folded section. `selected` is then the first of
    /// the section's models, which is not drawn, and the heading is drawn as the row the cursor is
    /// on.
    fn is_hidden(&self) -> bool {
        self.under_cursor()
            .is_some_and(|model| self.is_folded(service_of(model)))
    }

    /// Where among the matching models the ones in open sections are: the models drawn, and the
    /// only ones a key stops on.
    fn open(&self) -> Vec<usize> {
        self.matching()
            .iter()
            .enumerate()
            .filter(|(_, model)| !self.is_folded(service_of(model)))
            .map(|(index, _)| index)
            .collect()
    }

    /// Where among the matching models the keys stop: the models in open sections, and for a folded
    /// section the first of its models, which stands for its heading.
    fn stops(&self) -> Vec<usize> {
        let matching = self.matching();
        let mut stops = Vec::new();
        let mut section: Option<&str> = None;
        for (index, model) in matching.iter().enumerate() {
            let this = service_of(model);
            let first = section != Some(this);
            section = Some(this);
            if first || !self.is_folded(this) {
                stops.push(index);
            }
        }
        stops
    }

    /// Record that a key or the mouse has put the cursor somewhere, so [`Picker::grow`] holds it by
    /// key from here rather than still looking for the model a prompt file named or the one in use.
    ///
    /// Nothing is recorded while nothing has arrived: a letter typed into the search box, or a key
    /// pressed, before any row is on screen reaches no model and moves no cursor, so it is not yet
    /// the person choosing where the cursor goes over the search `grow` is still running.
    fn note_moved(&mut self) {
        if !self.models.is_empty() {
            self.moved = true;
        }
    }

    /// The next row the cursor can be on: a model, or the heading of a folded section.
    fn down(&mut self) {
        let selected = self.selected;
        if let Some(next) = self.stops().into_iter().find(|index| *index > selected) {
            self.selected = next;
        }
        self.held_from = None;
        self.note_moved();
    }

    /// The previous row the cursor can be on: a model, or the heading of a folded section.
    fn up(&mut self) {
        let selected = self.selected;
        if let Some(previous) = self
            .stops()
            .into_iter()
            .rev()
            .find(|index| *index < selected)
        {
            self.selected = previous;
        }
        self.held_from = None;
        self.note_moved();
    }

    /// The next model drawn, over the headings of folded sections. A turn of the wheel counts
    /// models (MOUSE-46).
    fn scroll_down(&mut self) {
        let selected = self.selected;
        if let Some(next) = self.open().into_iter().find(|index| *index > selected) {
            self.selected = next;
        }
        self.held_from = None;
        self.note_moved();
    }

    /// The previous model drawn, over the headings of folded sections.
    fn scroll_up(&mut self) {
        let selected = self.selected;
        if let Some(previous) = self
            .open()
            .into_iter()
            .rev()
            .find(|index| *index < selected)
        {
            self.selected = previous;
        }
        self.held_from = None;
        self.note_moved();
    }

    /// The first row the cursor can be on, which is a folded heading where the first section is
    /// folded.
    fn home(&mut self) {
        if let Some(first) = self.stops().first() {
            self.selected = *first;
        }
        self.held_from = None;
        self.note_moved();
    }

    /// The last row the cursor can be on, which is the heading of the last section where that is
    /// folded.
    fn end(&mut self) {
        if let Some(last) = self.stops().last() {
            self.selected = *last;
        }
        self.held_from = None;
        self.note_moved();
    }

    /// Move the cursor a screenful through the models drawn, going `forward` or back.
    ///
    /// Counted in rows of the list and not in models, since the headings and the gaps are rows too:
    /// a step of as many models as the list is tall would, past each boundary between sections,
    /// carry the cursor further than the list shows, and the rows between were never on screen.
    /// One row less than the list is tall, so the page that arrives begins on the row the last one
    /// ended on, and a window that gave its top row to a held heading still leaves none unseen.
    /// The cursor lands on the last model within that distance in the direction it travels, and
    /// not on the first model past it: a page that ended on a heading or a gap would otherwise
    /// carry the cursor over the models just short of it, and they would not be drawn on either
    /// screen. Where no model is within the distance, only headings and gaps lie between, and the
    /// cursor goes to the next model. Going back, one that ends before the first model stops on
    /// the first.
    fn turn_page(&mut self, forward: bool) {
        let landing = {
            let matching = self.matching();
            let rows = rows(self, &matching);
            let models: Vec<(usize, usize)> = rows
                .iter()
                .enumerate()
                .filter_map(|(row, entry)| match entry {
                    Row::Model(index, _) => Some((row, *index)),
                    Row::Service(_, Some(folded)) => Some((row, folded.first)),
                    _ => None,
                })
                .collect();
            let step = self.page.get().saturating_sub(1).max(1);
            let from = cursor_row(&rows, self.selected);
            let landing = if forward {
                let wanted = from.saturating_add(step);
                models
                    .iter()
                    .rev()
                    .find(|(row, _)| *row > from && *row <= wanted)
                    .or_else(|| models.iter().find(|(row, _)| *row > from))
                    .or(models.last())
            } else {
                let wanted = from.saturating_sub(step);
                models
                    .iter()
                    .rev()
                    .find(|(row, _)| *row <= wanted)
                    .or(models.first())
            };
            landing.map(|(_, index)| *index)
        };
        if let Some(index) = landing {
            self.selected = index;
        }
        self.held_from = None;
        self.note_moved();
    }

    /// Fold the section the cursor is in, and put the cursor on its heading, which is then drawn as
    /// the row the cursor is on. [`Picker::unfold`] opens it again from there.
    fn fold(&mut self) {
        let Some(service) = self
            .under_cursor()
            .map(|model| service_of(model).to_string())
        else {
            return;
        };
        if self.is_folded(&service) {
            return;
        }
        let first = self
            .matching()
            .iter()
            .position(|model| service_of(model) == service)
            .unwrap_or(self.selected);
        self.folded.push(service);
        self.selected = first;
        self.held_from = None;
        self.note_moved();
    }

    /// Open a folded section and put the cursor on its first model: the section the cursor is in,
    /// or the nearest folded one above it, or the first folded one in the list.
    fn unfold(&mut self) {
        let (service, first) = {
            let matching = self.matching();
            let upto = (self.selected + 1).min(matching.len());
            let Some(service) = matching[..upto]
                .iter()
                .rev()
                .map(|model| service_of(model))
                .find(|service| self.is_folded(service))
                .or_else(|| {
                    matching
                        .iter()
                        .map(|model| service_of(model))
                        .find(|service| self.is_folded(service))
                })
            else {
                return;
            };
            let first = matching
                .iter()
                .position(|model| service_of(model) == service)
                .unwrap_or(self.selected);
            (service.to_string(), first)
        };
        self.folded.retain(|folded| *folded != service);
        self.selected = first;
        self.held_from = None;
        self.note_moved();
    }

    fn typed(&mut self, c: char) {
        self.searching(|search| search.push(c));
    }

    fn backspace(&mut self) {
        self.searching(|search| {
            search.pop();
        });
    }

    /// Change what has been typed, keeping the cursor on the model it was on and falling to the
    /// first match where that model no longer matches.
    ///
    /// The key is read before the search changes and looked up after it, and that order is the
    /// whole of the property: read afterwards it is whichever model now sits at the old index, so
    /// the index survives the keystroke and the model does not. Both callers change the search
    /// through here rather than each remembering to read first, since remembering is what there is
    /// to get wrong.
    ///
    /// A cursor that stayed at its index would land on an unrelated model with every keystroke,
    /// and one that reset to the top would lose the row somebody had already found by scrolling.
    fn searching(&mut self, change: impl FnOnce(&mut String)) {
        let was = self.under_cursor().map(|model| model.key.clone());
        change(&mut self.search);
        // A search is a look for something, and a section folded away would hide it.
        self.folded.clear();
        let found = self
            .matching()
            .iter()
            .position(|model| Some(&model.key) == was.as_ref());
        self.selected = found.unwrap_or(0);
        self.held_from = None;
        self.note_moved();
    }

    /// Whether this row is the model already in use.
    ///
    /// Nothing chosen is the default model in use, since that is what a request with no choice sends.
    pub(crate) fn is_current(&self, model: &Model) -> bool {
        match &self.current {
            Some(name) => model.key == *name,
            None => model.key == bravebot_config::DEFAULT_MODEL,
        }
    }
}

/// The service a row is filed under.
///
/// Brave's own roster names no service of its own, and is named here rather than left blank: a list
/// whose other sections say who answers them reads as though the unlabelled rows came from nowhere.
fn service_of(model: &Model) -> &str {
    model
        .provider
        .as_deref()
        .unwrap_or(t!(picker_service_brave))
}

/// Whether every word typed appears somewhere in the row.
///
/// The key as well as the name, because a gateway row is picked by a slug somebody read in another
/// tool, and the service, because "the one on openrouter" is how a person holds it.
fn matches(model: &Model, terms: &[String]) -> bool {
    let haystack =
        format!("{} {} {}", model.display_name, model.key, service_of(model)).to_lowercase();
    terms.iter().all(|term| haystack.contains(term))
}

/// What a key press did to the picker.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Still choosing.
    Continue,
    /// Use the model under the cursor.
    Select,
    /// Leave the model as it was.
    Cancel,
}

/// Interpret one key press.
///
/// Separated from the loop so it can be tested without a terminal.
pub fn handle_key(picker: &mut Picker, code: KeyCode, modifiers: KeyModifiers) -> Outcome {
    if modifiers.contains(KeyModifiers::CONTROL) {
        // Raw mode delivers the interrupt as a key. Someone pressing it wants out of the picker,
        // and leaving the model alone is the way out that changes nothing.
        return match code {
            KeyCode::Char('c') => Outcome::Cancel,
            _ => Outcome::Continue,
        };
    }

    match code {
        KeyCode::Esc => Outcome::Cancel,
        KeyCode::Tab => {
            picker.scope = picker.scope.next();
            // `/image-model` has no project scope, so Tab goes past it.
            if picker.image && picker.scope == Scope::ThisProject {
                picker.scope = picker.scope.next();
            }
            Outcome::Continue
        }
        KeyCode::BackTab => {
            picker.scope = picker.scope.prev();
            if picker.image && picker.scope == Scope::ThisProject {
                picker.scope = picker.scope.prev();
            }
            Outcome::Continue
        }
        // The cursor is in a section folded away, so there is no model drawn to take, and leaving
        // the picker as taking nothing does would close it on a key meant to do something.
        KeyCode::Enter if picker.is_loading() || picker.is_hidden() => Outcome::Continue,
        KeyCode::Enter => Outcome::Select,
        KeyCode::Up => {
            picker.up();
            Outcome::Continue
        }
        KeyCode::Down => {
            picker.down();
            Outcome::Continue
        }
        KeyCode::PageUp => {
            picker.turn_page(false);
            Outcome::Continue
        }
        KeyCode::PageDown => {
            picker.turn_page(true);
            Outcome::Continue
        }
        KeyCode::Home => {
            picker.home();
            Outcome::Continue
        }
        KeyCode::End => {
            picker.end();
            Outcome::Continue
        }
        // The search is a line that only grows at its end, so these two have no caret to move and
        // are free to fold the section the cursor is in and open it again.
        KeyCode::Left => {
            picker.fold();
            Outcome::Continue
        }
        KeyCode::Right => {
            picker.unfold();
            Outcome::Continue
        }
        KeyCode::Backspace => {
            picker.backspace();
            Outcome::Continue
        }
        // A letter narrows the list rather than walking it: with a gateway roster on offer the list
        // is hundreds of rows, and no arrangement of them makes arrowing to one reasonable.
        KeyCode::Char(c) => {
            picker.typed(c);
            Outcome::Continue
        }
        _ => Outcome::Continue,
    }
}

/// What a mouse event did to the picker.
///
/// A left press on a model puts the cursor on it, and a second press on the same model within
/// [`select::MULTI_CLICK`] takes it, as Enter does (MOUSE-15), including Enter's wait for every
/// service to have answered before a press takes a row ([BACKEND-64]). A press on a service's
/// heading or on the space between two sections is on no model and does nothing. A turn of the
/// wheel moves the cursor `wheel` models, stopping at the first and the last (MOUSE-46), over the
/// headings. A left press outside the panel leaves the model alone, as Escape does (MOUSE-47).
/// Nothing else the mouse does leaves the picker or takes a row. `placed` is where [`draw`] drew the
/// panel, and `last` the press that was answered before this one.
///
/// [BACKEND-64]: ../../../docs/specs/backends.md#BACKEND-64
pub fn handle_mouse(
    picker: &mut Picker,
    placed: Placed,
    mouse: MouseEvent,
    last: &mut Option<Click>,
    now: std::time::Instant,
    wheel: u16,
) -> Outcome {
    match mouse.kind {
        MouseEventKind::ScrollDown => {
            for _ in 0..wheel {
                picker.scroll_down();
            }
            return Outcome::Continue;
        }
        MouseEventKind::ScrollUp => {
            for _ in 0..wheel {
                picker.scroll_up();
            }
            return Outcome::Continue;
        }
        MouseEventKind::Down(MouseButton::Left) => {}
        _ => return Outcome::Continue,
    }
    let cell = Position::new(mouse.column, mouse.row);
    if !placed.area.contains(cell) {
        *last = None;
        return Outcome::Cancel;
    }
    let Some(index) = model_at(picker, placed.list, cell) else {
        *last = None;
        return Outcome::Continue;
    };
    let model = picker.matching().get(index).map(|model| model.key.clone());
    // The rows drawn stay where they were: the cursor moves to a model already on the screen.
    picker.held_from = Some(first_drawn(picker, placed.list));
    picker.selected = index;
    picker.note_moved();
    let (click, count) = select::count_press_on(*last, now, (mouse.row, mouse.column), &model);
    *last = Some(click);
    if count == 2 && !picker.is_loading() {
        Outcome::Select
    } else {
        Outcome::Continue
    }
}

/// The row of the list, counting headings and gaps, that is the first drawn in `area`.
fn first_drawn(picker: &Picker, area: Rect) -> usize {
    let matching = picker.matching();
    let rows = rows(picker, &matching);
    window(
        &rows,
        cursor_row(&rows, picker.selected),
        (area.height as usize).max(1),
        picker.held_from,
    )
    .1
}

/// Where the row the cursor is on is among the rows of the list: the model at `selected`, or the
/// heading of the folded section that holds it.
fn cursor_row(rows: &[Row<'_>], selected: usize) -> usize {
    rows.iter()
        .position(|row| match row {
            Row::Model(index, _) => *index == selected,
            Row::Service(_, Some(folded)) => folded.cursor,
            _ => false,
        })
        .unwrap_or(0)
}

/// Which of the matching models is drawn at `cell` of a list drawn in `list`, if one is.
fn model_at(picker: &Picker, list: Rect, cell: Position) -> Option<usize> {
    if !list.contains(cell) {
        return None;
    }
    let drawn = laid_out(picker, list);
    drawn.get(usize::from(cell.y - list.y))?.0
}

/// Where [`draw`] draws the panel in a frame of `frame`: the panel with its border, and the rows of
/// the list in it.
pub fn placed(frame: Rect, picker: &Picker) -> Placed {
    let area = centred(frame, picker);
    let inside = Block::default().borders(Borders::ALL).inner(area);
    Placed {
        area,
        list: split(inside, footer_height(picker, area.width))[2],
    }
}

/// The search, the list and the footer inside the border of the panel, the footer `footer` rows.
fn split(inside: Rect, footer: u16) -> std::rc::Rc<[Rect]> {
    // The blank rows are given up where keeping them would leave the list one row: that row cannot
    // hold a heading and the row under the cursor, and VIEW-15 wants no row on screen without the
    // name of its service. The blank above the key lines goes first.
    let blanks = inside.height.saturating_sub(3 + footer).min(2);
    Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),                        // search
            Constraint::Length(blanks.min(1)),            // blank
            Constraint::Min(1),                           // list
            Constraint::Length(blanks.saturating_sub(1)), // blank
            Constraint::Length(footer),                   // scope rows, keys
        ])
        .split(inside)
}

/// Draw the panel.
pub fn draw(frame: &mut Frame, picker: &Picker) {
    let area = centred(frame.area(), picker);
    frame.render_widget(Clear, area);

    // The theme's own colours rather than the terminal's. `Clear` only empties the cells, so without
    // this the panel is drawn on whatever the terminal's default background is and a theme chosen
    // for readability stops applying at the moment somebody opens a picker.
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme::brand_primary()))
        .title(Span::styled(
            format!(" {} ", heading(picker)),
            Style::default()
                .fg(theme::brand_primary())
                .add_modifier(Modifier::BOLD),
        ))
        .style(Style::default().bg(theme::background()).fg(theme::text()));
    let inside = block.inner(area);
    frame.render_widget(block, area);

    let layout = split(inside, footer_height(picker, area.width));

    let search = match picker.search.is_empty() {
        true => Span::styled(
            t!(model_picker_search_placeholder),
            Style::default().fg(theme::muted()),
        ),
        false => Span::styled(picker.search.clone(), Style::default().fg(theme::text())),
    };
    frame.render_widget(
        Paragraph::new(Line::from(vec![Span::raw(" "), search])),
        layout[0],
    );
    // The terminal's own cursor, so the box a person is typing into is the one blinking, and so it
    // is where a screen reader and a terminal's own selection put it.
    let caret = layout[0].x + 1 + display_width(&picker.search) as u16;
    frame.set_cursor_position(Position::new(
        caret.min(layout[0].right().saturating_sub(1)),
        layout[0].y,
    ));

    picker.page.set(usize::from(layout[2].height));
    frame.render_widget(Paragraph::new(list_lines(picker, layout[2])), layout[2]);

    // The footer is what Enter and Tab do in the scope in force, then the keys that do not depend
    // on it. The scope has its own row because both of them with the keys are wider than the widest
    // panel, and it takes a second row where the panel is too narrow for the scope alone.
    let mut footer: Vec<Line> = list_picker::scope_rows(
        &picker_scope_keys(picker),
        list_picker::scope_room(area.width),
    )
    .into_iter()
    .map(|row| {
        Line::from(Span::styled(
            format!(" {row}"),
            Style::default().fg(theme::text()),
        ))
    })
    .collect();
    footer.push(Line::from(Span::styled(
        format!(" {}", t!(model_picker_keys)),
        Style::default().fg(theme::muted()),
    )));
    frame.render_widget(Paragraph::new(footer), layout[4]);
}

/// The panel's title, which names how long a pick lasts.
fn heading(picker: &Picker) -> String {
    match (picker.image, picker.scope) {
        (true, Scope::EverySession) => t!(image_model_picker_heading_every_session),
        // `/image-model` has no project scope, so the image picker never rests here.
        (true, Scope::ThisProject | Scope::ThisSession) => {
            t!(image_model_picker_heading_this_session)
        }
        (false, Scope::EverySession) => t!(model_picker_heading_every_session),
        (false, Scope::ThisProject) => t!(model_picker_heading_this_project),
        (false, Scope::ThisSession) => t!(model_picker_heading_this_session),
    }
    .to_string()
}

/// What Enter does in `scope`, and the Tab that switches to the next scope.
fn scope_keys(scope: Scope) -> String {
    match scope {
        Scope::EverySession => t!(model_picker_scope_every_session),
        Scope::ThisProject => t!(model_picker_scope_this_project),
        Scope::ThisSession => t!(model_picker_scope_this_session),
    }
    .to_string()
}

/// What Enter and Tab do in the scope `picker` is in: the image picker has no project scope, so
/// its first line names the session as the one Tab goes to.
fn picker_scope_keys(picker: &Picker) -> String {
    match (picker.image, picker.scope) {
        (true, Scope::EverySession) => t!(image_model_picker_scope_every_session).to_string(),
        (_, scope) => scope_keys(scope),
    }
}

/// How many rows the footer takes in a panel `panel_width` wide: the scope rows and the keys row.
fn footer_height(picker: &Picker, panel_width: u16) -> u16 {
    list_picker::footer_height(Some(picker_scope_keys(picker).as_str()), panel_width)
}

/// One drawn row of the list.
enum Row<'a> {
    /// A heading naming the service that answers everything under it, and what is left undrawn
    /// under it where its section is folded.
    Service(&'a str, Option<Folded>),
    /// A model, and where it sits among the matching ones.
    Model(usize, &'a Model),
    /// The space between one service and the next.
    Gap,
}

/// A section drawn as its heading alone.
struct Folded {
    /// Where the first of the matching models under it is among them, which is where the cursor is
    /// when it is on the heading.
    first: usize,
    /// How many of the matching models are under it.
    hidden: usize,
    /// Whether the cursor is on one of them. The heading is then drawn as the row the cursor is
    /// on, since there is no model drawn for it to be on.
    cursor: bool,
}

impl Picker {
    /// How many rows the list would take if nothing had to scroll, for sizing the panel.
    fn rows_needed(&self) -> usize {
        rows(self, &self.matching()).len()
    }
}

/// The rows the matching models make: a heading, its models, a gap, the next heading. A folded
/// section is its heading alone.
fn rows<'a>(picker: &Picker, matching: &[&'a Model]) -> Vec<Row<'a>> {
    let mut rows = Vec::new();
    let mut service: Option<&str> = None;
    for (index, model) in matching.iter().enumerate() {
        let this = service_of(model);
        let folded = picker.is_folded(this);
        if service != Some(this) {
            if service.is_some() {
                rows.push(Row::Gap);
            }
            let shut = Folded {
                first: index,
                hidden: 0,
                cursor: false,
            };
            rows.push(Row::Service(this, folded.then_some(shut)));
            service = Some(this);
        }
        match rows.last_mut() {
            Some(Row::Service(_, Some(shut))) if folded => {
                shut.hidden += 1;
                shut.cursor |= index == picker.selected;
            }
            _ => rows.push(Row::Model(index, model)),
        }
    }
    rows
}

/// The list itself, and a word when the search matches nothing.
fn list_lines(picker: &Picker, area: Rect) -> Vec<Line<'static>> {
    laid_out(picker, area)
        .into_iter()
        .map(|(_, line)| line)
        .collect()
}

/// Each row of the list as drawn in `area`, with which of the matching models it is, or `None` for a
/// heading, a gap and the word for no match. The one place the rows are laid out, so the model a
/// press lands on is the one drawn there.
fn laid_out(picker: &Picker, area: Rect) -> Vec<(Option<usize>, Line<'static>)> {
    let matching = picker.matching();
    if matching.is_empty() && picker.is_loading() {
        return vec![(
            None,
            Line::from(Span::styled(
                format!(" {}", t!(model_picker_loading)),
                Style::default().fg(theme::muted()),
            )),
        )];
    }
    if matching.is_empty() {
        return vec![(
            None,
            Line::from(Span::styled(
                format!(" {}", t!(model_picker_nothing_matches)),
                Style::default().fg(theme::muted()),
            )),
        )];
    }

    let rows = rows(picker, &matching);
    let visible = (area.height as usize).max(1);
    let cursor = cursor_row(&rows, picker.selected);
    let (heading, first, shown) = window(&rows, cursor, visible, picker.held_from);

    // A heading held at the top is always an open section's: only a model is held under one.
    let mut lines: Vec<(Option<usize>, Line<'static>)> = heading
        .map(|service| (None, service_line(service, None, area.width as usize)))
        .into_iter()
        .collect();
    lines.extend(rows.iter().skip(first).take(shown).map(|row| match row {
        Row::Service(service, folded) => (
            None,
            service_line(service, folded.as_ref(), area.width as usize),
        ),
        Row::Gap => (None, Line::raw("")),
        Row::Model(index, model) => (
            Some(*index),
            model_line(
                model,
                *index == picker.selected,
                picker.is_current(model),
                area.width as usize,
            ),
        ),
    }));
    lines
}

/// The heading to hold at the top, where the window starts, and how many of its rows are left.
///
/// A list scrolled into a section has left that section's heading above the screen, and rows that
/// no longer say whose they are is the thing sections were drawn for. So the heading of the section
/// the top row belongs to is kept on the top line, at the cost of one row of the list. The top
/// row's section rather than the cursor's, because a window straddling a boundary begins in the
/// section before the cursor's, and those rows are the ones whose heading is off screen.
fn window<'a>(
    rows: &[Row<'a>],
    cursor: usize,
    visible: usize,
    held_from: Option<usize>,
) -> (Option<&'a str>, usize, usize) {
    // Where a press has held the rows they stay, with the heading they had, while the cursor is
    // among them.
    if let Some(first) = held_from {
        let held = window_from(rows, first, visible);
        if cursor >= first && cursor < first + held.2 && first + held.2 <= rows.len() {
            return held;
        }
    }
    let first = start(rows.len(), cursor, visible);
    // A list one row tall is the only one with nothing to hold a heading over: the row under the
    // cursor is what a person is there to read, and a heading that displaced it would leave the
    // panel saying only whose models these are and never which. Two rows fit both.
    if visible <= 1 {
        return (None, first, visible);
    }
    // A window beginning on a heading, or on the gap above one, already shows the heading of every
    // model in it.
    if section_of(rows, first).is_none() {
        return (None, first, visible);
    }

    // Holding one costs a row, so the window it leaves is a row shorter and begins a row further
    // down than the window drawn without it.
    let shown = visible.saturating_sub(1);
    let held_from = start(rows.len(), cursor, shown);
    match section_of(rows, held_from) {
        // Its own heading is above `held_from`, so the held one is the only time that name is on
        // screen.
        Some(service) => (Some(service), held_from, shown),
        // The shorter window begins on a heading or on the gap above one, so every model in it is
        // under a heading it draws, and the row a held heading would have taken is drawn instead.
        None => (None, held_from, visible),
    }
}

/// The window that begins at `first`: the heading of the section it begins inside held above it, at
/// the cost of a row, as [`window`] draws one that has moved there, or none where it begins on a
/// heading or a gap.
fn window_from<'a>(
    rows: &[Row<'a>],
    first: usize,
    visible: usize,
) -> (Option<&'a str>, usize, usize) {
    match section_of(rows, first) {
        Some(service) if visible > 1 => (Some(service), first, visible - 1),
        _ => (None, first, visible),
    }
}

/// The service a model row is drawn under, or `None` where the row is a heading or a gap.
fn section_of<'a>(rows: &[Row<'a>], at: usize) -> Option<&'a str> {
    if !matches!(rows.get(at), Some(Row::Model(..))) {
        return None;
    }
    rows[..at].iter().rev().find_map(|row| match row {
        Row::Service(service, _) => Some(*service),
        _ => None,
    })
}

/// Where a window of `visible` rows starts with the cursor inside it.
fn start(rows: usize, cursor: usize, visible: usize) -> usize {
    if rows <= visible {
        return 0;
    }
    cursor
        .saturating_sub(visible.saturating_sub(1))
        .min(rows - visible)
}

/// A service heading: who answers for everything drawn under it, and whether the models under it
/// are drawn or folded away.
///
/// The mark sits in the column the models' marks do, so the name starts where the names of the
/// models under it start. A folded section says how many models it holds, since the heading is all
/// there is to read of them, and is drawn as the row the cursor is on where the cursor is in it.
fn service_line(service: &str, folded: Option<&Folded>, width: usize) -> Line<'static> {
    let heading = Style::default()
        .fg(theme::accent())
        .add_modifier(Modifier::BOLD);
    let Some(folded) = folded else {
        return Line::from(Span::styled(format!(" ▾ {service}"), heading));
    };
    let count = format!("  ({})", folded.hidden);
    if folded.cursor {
        let on_bar = Style::default()
            .fg(theme::on_primary())
            .add_modifier(Modifier::BOLD);
        let text = format!(" ▸ {service}{count}");
        let padding = " ".repeat(width.saturating_sub(display_width(&text)));
        return Line::from(vec![Span::styled(text, on_bar), Span::raw(padding)])
            .style(theme::picked_out());
    }
    Line::from(vec![
        Span::styled(format!(" ▸ {service}"), heading),
        Span::styled(count, Style::default().fg(theme::muted())),
    ])
}

/// One model's row: a mark for the one in use, the name, and what the row costs on the right.
fn model_line(model: &Model, selected: bool, current: bool, width: usize) -> Line<'static> {
    // Filled edge to edge rather than only under the words, since a bar that stopped at the end of
    // a short name would read as a highlight over the text rather than as the row being chosen.
    let (name, mark, tag) = match selected {
        true => {
            let on_bar = Style::default().fg(theme::on_primary());
            (
                on_bar.add_modifier(Modifier::BOLD),
                on_bar,
                on_bar.add_modifier(Modifier::BOLD),
            )
        }
        false => (
            Style::default().fg(theme::text()),
            Style::default().fg(theme::ok()),
            Style::default().fg(theme::running()),
        ),
    };

    // Said rather than left to be discovered by a request failing: without a premium key a premium
    // model returns 403 and the session looks broken for no stated reason.
    let label = match model.premium {
        true => format!("{}  ", t!(picker_premium)),
        false => String::new(),
    };
    // The mark rather than a word, because the row a person is looking for is found by scanning a
    // column, and a word at the end of a name is not in one.
    let marker = match current {
        true => " ● ",
        false => "   ",
    };

    let room = width.saturating_sub(display_width(marker) + display_width(&label));
    let shown = clipped(&model.display_name, room);
    let padding = " ".repeat(room.saturating_sub(display_width(&shown)));

    let line = Line::from(vec![
        Span::styled(marker.to_string(), mark),
        Span::styled(shown, name),
        Span::raw(padding),
        Span::styled(label, tag),
    ]);
    match selected {
        true => line.style(theme::picked_out()),
        false => line,
    }
}

/// A name cut to the room there is for it, with an ellipsis where it was cut.
///
/// The beginning is what is kept: a model name is told apart by its first words, and a gateway slug
/// begins with the upstream that serves it.
fn clipped(name: &str, room: usize) -> String {
    if display_width(name) <= room {
        return name.to_string();
    }
    let mut kept = String::new();
    for c in name.chars() {
        if display_width(&kept) + c.width().unwrap_or(0) + 1 > room {
            break;
        }
        kept.push(c);
    }
    kept.push('…');
    kept
}

/// A centred panel sized to the list, never larger than the terminal.
///
/// Wider than the theme picker, since a gateway slug is a good deal longer than a theme's name, and
/// tall enough to show the list where the terminal has the room.
fn centred(area: Rect, picker: &Picker) -> Rect {
    let available = area.width.saturating_sub(4);
    let width = available.min(76).max(available.min(28));
    // Borders, the search box and the blank under it, and the footer rows under their own blank.
    let outside = area.height.saturating_sub(2).max(1);
    let around = 5 + footer_height(picker, width);
    let height = (picker.rows_needed() as u16)
        .saturating_add(around)
        .min(outside)
        .max(outside.min(around + 2));

    let x = area.x + (area.width.saturating_sub(width)) / 2;
    let y = area.y + (area.height.saturating_sub(height)) / 2;
    Rect {
        x,
        y,
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn model(key: &str, display: &str, premium: bool) -> Model {
        Model {
            key: key.to_string(),
            display_name: display.to_string(),
            premium,
            provider: None,
            conversation_tokens: None,
            reads_effort: true,
            advertised: bravebot_aichat::models::Advertised::default(),
        }
    }

    fn served_by(service: &str, key: &str, display: &str) -> Model {
        Model {
            provider: Some(service.to_string()),
            ..model(key, display, false)
        }
    }

    /// The row of the model a request names when nobody has picked one.
    fn the_default() -> Model {
        model(bravebot_config::DEFAULT_MODEL, "Claude Haiku", false)
    }

    fn is_the_default(model: &Model) -> bool {
        model.key == bravebot_config::DEFAULT_MODEL
    }

    /// Answer a loading picker's channel with `rows`, all at one slot, and say the roster is
    /// done: what a test wants where the arrival itself is not what it is testing.
    fn settle_all(answer: &mpsc::Sender<Listed>, rows: Vec<Model>) {
        answer
            .send(Listed::Settled {
                slot: 0,
                rows,
                problem: None,
            })
            .unwrap();
        answer.send(Listed::Done).unwrap();
    }

    fn offered() -> Vec<Model> {
        vec![
            the_default(),
            model("claude-3-sonnet", "Claude 4 Sonnet", true),
            model("llama-3-8b-instruct", "Llama 3 8B", false),
        ]
    }

    /// A roster of the shape a configured session has: a gateway's models, then the ones every
    /// build can reach.
    fn from_two_services() -> Vec<Model> {
        vec![
            served_by("OpenRouter", "openrouter/z-ai/glm-4.6", "z-ai/glm-4.6"),
            served_by(
                "OpenRouter",
                "openrouter/moonshot/kimi-k2",
                "moonshot/kimi-k2",
            ),
            the_default(),
            model("claude-3-sonnet", "Claude 4 Sonnet", true),
        ]
    }

    /// A roster where narrowing moves the surviving models up the list rather than only cutting
    /// its end off. That is what tells a cursor following the model apart from one keeping its
    /// index: with `qwen-72b` gone, every index below it means a different model than it did.
    fn one_service_and_a_word_in_common() -> Vec<Model> {
        vec![
            served_by("OpenRouter", "openrouter/llama-8b", "llama-8b"),
            served_by("OpenRouter", "openrouter/qwen-72b", "qwen-72b"),
            served_by("OpenRouter", "openrouter/llama-70b", "llama-70b"),
            served_by("OpenRouter", "openrouter/llama-405b", "llama-405b"),
        ]
    }

    /// A gateway's roster, longer than the panel at the heights these tests draw at. That is what a
    /// held heading exists for: a cursor scrolled into this section has left the section's own
    /// heading far above the window.
    fn a_roster_longer_than_the_panel() -> Vec<Model> {
        let mut roster = vec![the_default()];
        for index in 0..40 {
            roster.push(served_by(
                "OpenRouter",
                &format!("openrouter/model-{index}"),
                &format!("model-{index}"),
            ));
        }
        roster
    }

    /// A short section, a gateway's roster longer than the panel, then another short section, so a
    /// window can straddle a boundary both into the long section and out of it.
    fn a_long_section_between_two_short_ones() -> Vec<Model> {
        let mut roster = a_roster_longer_than_the_panel();
        roster.push(served_by("Ollama", "ollama/llama3.2", "llama3.2"));
        roster.push(served_by("Ollama", "ollama/mistral", "mistral"));
        roster.push(served_by("Ollama", "ollama/qwen2.5", "qwen2.5"));
        roster
    }

    fn typing(picker: &mut Picker, text: &str) {
        for c in text.chars() {
            handle_key(picker, KeyCode::Char(c), KeyModifiers::NONE);
        }
    }

    /// INPUT-32: the picker narrows its list with every character that carries no Ctrl, so a chord
    /// no action asked for here is read as the letter it carries. The key that prints the whole
    /// plan, Alt-A, narrows the list to the rows with an `a` in them and prints nothing.
    ///
    /// Rejects: a picker that turns an Alt chord away, which leaves a person typing a name with Alt
    /// held with a list that did not narrow.
    #[test]
    fn an_alt_chord_narrows_the_list_as_the_letter_it_carries() {
        let mut picker = Picker::new(from_two_services(), None);
        let keys = |picker: &Picker| -> Vec<String> {
            picker
                .matching()
                .iter()
                .map(|model| model.key.clone())
                .collect()
        };
        assert!(keys(&picker).iter().any(|key| key.contains("kimi")));

        let outcome = handle_key(&mut picker, KeyCode::Char('a'), KeyModifiers::ALT);

        assert_eq!(outcome, Outcome::Continue);
        let narrowed = keys(&picker);
        assert!(
            !narrowed.is_empty() && !narrowed.iter().any(|key| key.contains("kimi")),
            "Alt-A did not narrow the list to the rows holding an a: {narrowed:?}"
        );
    }

    /// The row a user is looking for is the one already in use, so the cursor starts there rather
    /// than at the top of a list they then have to search.
    #[test]
    fn the_picker_opens_on_the_model_in_use() {
        let picker = Picker::new(offered(), Some("llama-3-8b-instruct"));
        assert_eq!(picker.chosen().expect("a model").key, "llama-3-8b-instruct");
    }

    /// Nothing chosen means the request sends the default model, so that is what is in use.
    #[test]
    fn with_no_choice_the_picker_opens_on_the_default() {
        let picker = Picker::new(offered(), None);
        assert!(is_the_default(picker.chosen().expect("a model")));
    }

    /// A listing without the default, or without any model, must not break the picker.
    #[test]
    fn a_listing_without_the_default_or_without_models_still_opens() {
        let without_default: Vec<Model> = offered()
            .into_iter()
            .filter(|row| !is_the_default(row))
            .collect();
        let picker = Picker::new(without_default, None);
        assert!(picker.chosen().is_some());
        assert!(
            picker
                .matching()
                .into_iter()
                .all(|row| !picker.is_current(row)),
            "a row was marked current though the model in force is not listed"
        );

        let empty = Picker::new(Vec::new(), None);
        assert!(empty.chosen().is_none());
    }

    /// A model that has stopped being offered must not leave the cursor pointing past the end.
    #[test]
    fn a_current_model_no_longer_offered_opens_at_the_top() {
        let picker = Picker::new(offered(), Some("withdrawn-model"));
        assert!(is_the_default(picker.chosen().expect("a model")));
    }

    #[test]
    fn the_arrows_walk_the_list_and_stop_at_its_ends() {
        let mut picker = Picker::new(offered(), None);
        handle_key(&mut picker, KeyCode::Up, KeyModifiers::NONE);
        assert!(
            is_the_default(picker.chosen().expect("a model")),
            "walked past the top"
        );

        for _ in 0..5 {
            handle_key(&mut picker, KeyCode::Down, KeyModifiers::NONE);
        }
        assert_eq!(
            picker.chosen().expect("a model").key,
            "llama-3-8b-instruct",
            "walked past the bottom"
        );
    }

    #[test]
    fn enter_selects_and_escape_keeps_the_current_model() {
        let mut picker = Picker::new(offered(), None);
        assert_eq!(
            handle_key(&mut picker, KeyCode::Enter, KeyModifiers::NONE),
            Outcome::Select
        );
        assert_eq!(
            handle_key(&mut picker, KeyCode::Esc, KeyModifiers::NONE),
            Outcome::Cancel
        );
    }

    /// R19. Tab moves the scope from the one the picker opened in to the other, and Tab again, or
    /// Shift-Tab, moves it back, whichever scope it began in. Nothing else about the picker moves:
    /// the cursor and the rows stay, and the key does not take or leave the picker. The faults it
    /// rejects are a Tab that only goes one way, one that does nothing, and one that takes the row.
    #[test]
    fn tab_switches_the_scope_in_both_directions_and_touches_nothing_else() {
        for (start, next, third) in [
            (Scope::EverySession, Scope::ThisProject, Scope::ThisSession),
            (Scope::ThisProject, Scope::ThisSession, Scope::EverySession),
            (Scope::ThisSession, Scope::EverySession, Scope::ThisProject),
        ] {
            let mut picker = Picker::new(offered(), None).starting_in(start);
            assert_eq!(picker.scope(), start);
            let before = named(&picker).map(str::to_string);

            assert_eq!(
                handle_key(&mut picker, KeyCode::Tab, KeyModifiers::NONE),
                Outcome::Continue
            );
            assert_eq!(picker.scope(), next, "Tab did not switch from {start:?}");
            assert_eq!(named(&picker).map(str::to_string), before);

            assert_eq!(
                handle_key(&mut picker, KeyCode::Tab, KeyModifiers::NONE),
                Outcome::Continue
            );
            assert_eq!(picker.scope(), third, "second Tab did not switch");

            assert_eq!(
                handle_key(&mut picker, KeyCode::Tab, KeyModifiers::NONE),
                Outcome::Continue
            );
            assert_eq!(picker.scope(), start, "Tab did not switch back");

            handle_key(&mut picker, KeyCode::BackTab, KeyModifiers::SHIFT);
            assert_eq!(picker.scope(), third, "Shift-Tab did not switch");
            handle_key(&mut picker, KeyCode::BackTab, KeyModifiers::SHIFT);
            assert_eq!(picker.scope(), next, "second Shift-Tab did not switch");
            handle_key(&mut picker, KeyCode::BackTab, KeyModifiers::SHIFT);
            assert_eq!(picker.scope(), start, "Shift-Tab did not switch back");
        }
    }

    /// VIEW-14: Tab and Shift-Tab move the scope and nothing else, from a picker that has a search
    /// typed, a section folded and the cursor off the first row. The search text, the folded set,
    /// the row under the cursor, the rows drawn and the model a following Enter would take are the
    /// same after each key, so a person who looked for a model and folded the sections around it
    /// does not lose either by changing the scope.
    ///
    /// Rejects: a Tab that changes the scope through the search (`searching`, which clears the
    /// folded sections and may move the cursor), one that resets the cursor to the first row, one
    /// that clears the typed text, and one that unfolds. The start of the sibling test above, an
    /// empty search with nothing folded and the cursor on the first row, passes each of them.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn tab_leaves_the_search_the_folded_sections_and_the_cursor_where_they_were() {
        let mut picker = Picker::new(three_services(), None);
        typing(&mut picker, "one");
        // Beta is folded from its only match, then the cursor moves to the row below its heading.
        pressed(&mut picker, &[KeyCode::Down, KeyCode::Left, KeyCode::Down]);

        assert_eq!(picker.search, "one");
        assert_eq!(
            picker.folded,
            ["Beta"],
            "the fixture folded another section"
        );
        assert_eq!(picker.selected, 2, "the cursor is not off the first row");
        let chosen = picker.chosen().expect("a model").key.clone();
        assert_eq!(chosen, "gamma/one");
        let drawn = rendered(&picker);
        let scope = picker.scope();

        for (key, modifiers) in [
            (KeyCode::Tab, KeyModifiers::NONE),
            (KeyCode::Tab, KeyModifiers::NONE),
            (KeyCode::BackTab, KeyModifiers::SHIFT),
            (KeyCode::BackTab, KeyModifiers::SHIFT),
        ] {
            assert_eq!(handle_key(&mut picker, key, modifiers), Outcome::Continue);
            assert_eq!(picker.search, "one", "{key:?} changed the search");
            assert_eq!(picker.folded, ["Beta"], "{key:?} changed what is folded");
            assert_eq!(picker.selected, 2, "{key:?} moved the cursor");
            assert_eq!(
                picker.chosen().expect("a model").key,
                chosen,
                "{key:?} changed the model Enter takes"
            );
        }
        assert_eq!(picker.scope(), scope, "four presses are two round trips");
        assert_eq!(
            rendered(&picker),
            drawn,
            "the rows drawn changed with the scope"
        );
    }

    /// R1 and R5. A picker not told a scope is the every-session one `/model` has always opened, so
    /// the bare command is unchanged. A default of the other scope would record nothing for it.
    #[test]
    fn a_picker_opens_in_the_every_session_scope_unless_told_otherwise() {
        assert_eq!(Picker::new(offered(), None).scope(), Scope::EverySession);
        let (_answer, listing) = mpsc::channel();
        assert_eq!(Picker::loading(None, listing).scope(), Scope::EverySession);
    }

    /// Ctrl-C is what a user reaches for to get out of anything, and leaving the model alone is the
    /// way out that changes nothing.
    #[test]
    fn ctrl_c_leaves_the_model_alone() {
        let mut picker = Picker::new(offered(), None);
        assert_eq!(
            handle_key(&mut picker, KeyCode::Char('c'), KeyModifiers::CONTROL),
            Outcome::Cancel
        );
    }

    /// A gateway serves hundreds of models. Arrowing to one is not a way to choose, so a letter
    /// narrows the list instead of walking it.
    #[test]
    fn typing_narrows_the_list_to_the_models_that_match() {
        let mut picker = Picker::new(from_two_services(), None);
        typing(&mut picker, "kimi");

        let matching: Vec<&str> = picker
            .matching()
            .iter()
            .map(|model| model.display_name.as_str())
            .collect();
        assert_eq!(matching, ["moonshot/kimi-k2"]);
        assert_eq!(
            picker.chosen().expect("a model").display_name,
            "moonshot/kimi-k2"
        );
    }

    /// A model is looked for by any part of what is on the row, and by the service it is reached
    /// through: "the sonnet on openrouter" is how somebody holds a roster of several services.
    #[test]
    fn a_search_matches_the_service_and_the_requestable_name_too() {
        let mut picker = Picker::new(from_two_services(), None);
        typing(&mut picker, "openrouter glm");

        let matching: Vec<&str> = picker
            .matching()
            .iter()
            .map(|model| model.key.as_str())
            .collect();
        assert_eq!(matching, ["openrouter/z-ai/glm-4.6"]);
    }

    /// Case is not how a person remembers a name, and a roster mixes both.
    #[test]
    fn a_search_ignores_case() {
        let mut picker = Picker::new(offered(), None);
        typing(&mut picker, "SONNET");
        assert_eq!(picker.matching().len(), 1);
    }

    /// VIEW-14: a word is looked for in the name shown, the name a request carries and the service,
    /// each on its own. Each word here is held by exactly one of the three places, so a search that
    /// read two of them would leave a model unreachable by the word only the third holds.
    ///
    /// Rejects: a haystack built without the name shown, without the key, or without the service.
    #[test]
    fn a_word_held_by_only_one_place_still_finds_the_model() {
        let models = vec![
            served_by("Gateway", "slug-a", "shown-only"),
            served_by("Gateway", "carried-only", "name-b"),
            served_by("Provider-Z", "slug-c", "name-c"),
        ];
        let found = |word: &str| -> Vec<String> {
            let mut picker = Picker::new(models.clone(), None);
            typing(&mut picker, word);
            picker
                .matching()
                .iter()
                .map(|model| model.key.clone())
                .collect()
        };

        assert_eq!(found("shown-only"), ["slug-a"], "the name shown");
        assert_eq!(found("carried-only"), ["carried-only"], "the name carried");
        assert_eq!(found("provider-z"), ["slug-c"], "the service");
    }

    /// VIEW-14: the box above the list shows what has been typed, and only an empty box shows the
    /// placeholder in its place.
    ///
    /// Rejects: a box that draws the placeholder (or nothing) while the search holds text, which
    /// leaves a person narrowing a list with no sight of what narrows it.
    #[test]
    fn the_search_box_is_drawn_with_what_was_typed() {
        let mut picker = Picker::new(from_two_services(), None);
        let empty = rendered(&picker);
        assert!(
            empty.contains(t!(model_picker_search_placeholder)),
            "{empty}"
        );

        // Nothing matches, so the only place the word can be on the screen is the box.
        typing(&mut picker, "zzz");
        let typed = rendered(&picker);
        assert!(typed.contains("zzz"), "{typed}");
        assert!(
            !typed.contains(t!(model_picker_search_placeholder)),
            "{typed}"
        );
    }

    #[test]
    fn backspace_widens_the_list_again() {
        let mut picker = Picker::new(from_two_services(), None);
        typing(&mut picker, "kimi");
        for _ in 0..4 {
            handle_key(&mut picker, KeyCode::Backspace, KeyModifiers::NONE);
        }
        assert_eq!(picker.matching().len(), from_two_services().len());
    }

    /// A cursor that stayed at its index would land on an unrelated model with every keystroke,
    /// which is worst exactly where the list is long enough to need searching. The keystroke here
    /// leaves the model matching and moves it up one, so an index kept lands on the model below
    /// it rather than off the end of the list.
    #[test]
    fn the_cursor_stays_on_the_model_it_was_on_while_the_search_narrows() {
        let mut picker = Picker::new(
            one_service_and_a_word_in_common(),
            Some("openrouter/llama-70b"),
        );
        assert_eq!(picker.chosen().expect("a model").display_name, "llama-70b");

        typing(&mut picker, "llama");

        assert_eq!(
            picker.chosen().expect("a model").display_name,
            "llama-70b",
            "the cursor kept its index instead of its model"
        );
    }

    /// The same property in the other direction. Backspacing widens the list, which moves the
    /// surviving models down it, and a cursor keeping its index moves off the row a person is
    /// looking at just as surely as one that narrowed.
    #[test]
    fn the_cursor_stays_on_the_model_it_was_on_while_the_search_widens() {
        let mut picker = Picker::new(one_service_and_a_word_in_common(), None);
        typing(&mut picker, "llama");
        // Reached by moving the cursor rather than by typing, so this test depends on nothing the
        // narrowing one covers: what it is about is the keystroke that widens the list.
        handle_key(&mut picker, KeyCode::Down, KeyModifiers::NONE);
        assert_eq!(picker.chosen().expect("a model").display_name, "llama-70b");

        for _ in 0.."llama".len() {
            handle_key(&mut picker, KeyCode::Backspace, KeyModifiers::NONE);
        }

        assert_eq!(picker.matching().len(), 4, "the list did not widen again");
        assert_eq!(
            picker.chosen().expect("a model").display_name,
            "llama-70b",
            "widening the list moved the cursor off the model it was on"
        );
    }

    /// Where what was under the cursor no longer matches, the first thing that does is the one a
    /// person is looking at, and Enter has to select that rather than nothing. The model that goes
    /// here has others both above and below it, so a cursor that kept its index would land on a
    /// surviving model and look like it had followed something.
    #[test]
    fn the_cursor_falls_to_the_first_match_when_what_it_was_on_is_filtered_out() {
        let mut picker = Picker::new(
            one_service_and_a_word_in_common(),
            Some("openrouter/qwen-72b"),
        );
        assert_eq!(picker.chosen().expect("a model").display_name, "qwen-72b");

        typing(&mut picker, "llama");

        assert_eq!(
            picker.chosen().expect("a model").display_name,
            "llama-8b",
            "the cursor did not fall to the first match"
        );
    }

    /// Enter on a search that matches nothing must not choose whatever was under the cursor
    /// before: the row it would pick is not on the screen.
    #[test]
    fn a_search_matching_nothing_leaves_nothing_to_choose() {
        let mut picker = Picker::new(offered(), None);
        typing(&mut picker, "nothing named this");
        assert!(picker.chosen().is_none());
    }

    /// CMD-17: a picker opened for a model a prompt file named puts the cursor on it, by key or by
    /// name, once the rows arrive, and keeps the model in use marked as current. The regressions it
    /// rejects are a cursor left on the model in use, which would make Enter keep the model the file
    /// asked to change, and a model picked without Enter.
    #[test]
    fn a_picker_opened_for_a_named_model_puts_the_cursor_on_it_when_the_rows_arrive() {
        for wanted in ["llama-3-8b-instruct", "Llama 3 8B"] {
            let (answer, listing) = mpsc::channel();
            let mut picker =
                Picker::loading(Some("claude-3-sonnet"), listing).wanting(Some(wanted.to_string()));
            settle_all(&answer, offered());

            assert_eq!(picker.settle(), Arrival::Rows(Vec::new()));

            assert_eq!(
                picker.chosen().expect("a model").key,
                "llama-3-8b-instruct",
                "{wanted}"
            );
            let in_use = picker.matching().into_iter().find(|m| picker.is_current(m));
            assert_eq!(in_use.expect("a current model").key, "claude-3-sonnet");
        }
    }

    /// CMD-17: a name the list does not hold is said, and the cursor is where it would have been
    /// with no name. The regression it rejects is a silent open on the wrong row, which reads as
    /// though the file's model were the one under the cursor.
    #[test]
    fn a_named_model_the_list_lacks_is_said_and_the_cursor_stays_on_the_one_in_use() {
        let (answer, listing) = mpsc::channel();
        let mut picker =
            Picker::loading(Some("claude-3-sonnet"), listing).wanting(Some("no-such".to_string()));
        settle_all(&answer, offered());

        let Arrival::Rows(said) = picker.settle() else {
            panic!("the rows did not arrive");
        };

        assert_eq!(said, [t!(model_picker_unknown_name, model = "no-such")]);
        assert_eq!(picker.chosen().expect("a model").key, "claude-3-sonnet");
    }

    /// CMD-17: a named model the list holds but a typed search filters out is not said to be
    /// missing. The regression it rejects is an unknown-name check made among the rows the search
    /// leaves, which tells a person the list lacks a model that is one keystroke from showing.
    #[test]
    fn a_named_model_the_search_filters_out_is_not_said_to_be_missing() {
        for wanted in ["llama-3-8b-instruct", "Llama 3 8B"] {
            let (answer, listing) = mpsc::channel();
            let mut picker =
                Picker::loading(Some("claude-3-sonnet"), listing).wanting(Some(wanted.to_string()));
            typing(&mut picker, "claude");
            settle_all(&answer, offered());

            assert_eq!(picker.settle(), Arrival::Rows(Vec::new()), "{wanted}");

            assert_eq!(
                picker.chosen().expect("a model").key,
                "claude-3-sonnet",
                "{wanted}: the cursor left the rows the search shows"
            );
        }
    }

    /// A picker that has not been given its rows draws a line saying so, and the line goes when they
    /// arrive. The regression it rejects is an empty box with no explanation, which reads as a
    /// server with no models, and a loading line left on screen over rows that have arrived.
    #[test]
    fn a_picker_waiting_for_its_rows_says_so_and_stops_saying_it_when_they_arrive() {
        let (answer, listing) = mpsc::channel();
        let mut picker = Picker::loading(None, listing);

        let waiting = rendered(&picker);
        assert!(waiting.contains(t!(model_picker_loading)), "{waiting}");
        assert!(
            !waiting.contains(t!(model_picker_nothing_matches)),
            "{waiting}"
        );

        settle_all(&answer, offered());
        assert_eq!(picker.settle(), Arrival::Rows(Vec::new()));

        let arrived = rendered(&picker);
        assert!(!arrived.contains(t!(model_picker_loading)), "{arrived}");
        assert!(arrived.contains("Llama 3 8B"), "{arrived}");
    }

    /// BACKEND-64: a service's rows are drawn as soon as they arrive, while a slower service is
    /// still being asked, rather than once every service has answered.
    ///
    /// The regression this rejects is a picker that holds every arrival back until the channel
    /// carries [`Listed::Done`], which would leave `matching()` empty here even though one service
    /// has already answered.
    #[test]
    fn a_fast_services_rows_are_drawn_while_a_slower_one_is_still_awaited() {
        let (answer, listing) = mpsc::channel();
        let mut picker = Picker::loading(None, listing);
        assert!(picker.matching().is_empty(), "rows before anything arrived");

        answer
            .send(Listed::Settled {
                slot: 0,
                rows: vec![served_by("OpenRouter", "openrouter/fast", "fast")],
                problem: None,
            })
            .unwrap();

        assert_eq!(picker.settle(), Arrival::Rows(Vec::new()));
        assert!(
            picker.is_loading(),
            "the picker stopped loading before every service answered"
        );
        let names: Vec<&str> = picker
            .matching()
            .iter()
            .map(|model| model.display_name.as_str())
            .collect();
        assert_eq!(
            names,
            ["fast"],
            "the fast service's rows were not drawn while the slow one was still awaited"
        );
    }

    /// BACKEND-4, BACKEND-64: a service earlier in the configuration whose rows arrive after a
    /// later service's still lands above it once both are in, since each service's rows are kept
    /// at the position the configuration gives them and not at their arrival order.
    ///
    /// The regression this rejects is rows simply appended as they arrive, which would draw the
    /// service answered first above the one the configuration lists first.
    #[test]
    fn a_services_rows_land_above_an_earlier_arrival_that_a_later_slot_answered() {
        let (answer, listing) = mpsc::channel();
        let mut picker = Picker::loading(None, listing);

        // Slot 1 answers first, even though it is later in the configuration's order.
        answer
            .send(Listed::Settled {
                slot: 1,
                rows: vec![served_by("Later", "later/one", "later-one")],
                problem: None,
            })
            .unwrap();
        assert_eq!(picker.settle(), Arrival::Rows(Vec::new()));
        assert_eq!(
            picker
                .matching()
                .iter()
                .map(|model| model.key.as_str())
                .collect::<Vec<_>>(),
            ["later/one"]
        );

        // Slot 0 answers after it, and its row lands above slot 1's despite arriving second.
        answer
            .send(Listed::Settled {
                slot: 0,
                rows: vec![served_by("Earlier", "earlier/one", "earlier-one")],
                problem: None,
            })
            .unwrap();
        answer.send(Listed::Done).unwrap();
        assert_eq!(picker.settle(), Arrival::Rows(Vec::new()));

        assert_eq!(
            picker
                .matching()
                .iter()
                .map(|model| model.key.as_str())
                .collect::<Vec<_>>(),
            ["earlier/one", "later/one"],
            "the service earlier in the configuration did not land above the one answered first"
        );
    }

    /// BACKEND-64: the cursor stays on the model it was on when a later arrival inserts rows above
    /// it, the same property [`Picker::searching`] already keeps while a typed search narrows or
    /// widens the list.
    ///
    /// The regression this rejects is a cursor kept by index, which an insertion above it would
    /// walk onto whatever model now sits at that index rather than the one a person was looking at.
    #[test]
    fn the_cursor_stays_on_the_model_it_was_on_when_a_later_services_rows_insert_above_it() {
        let (answer, listing) = mpsc::channel();
        let mut picker = Picker::loading(None, listing);

        answer
            .send(Listed::Settled {
                slot: 1,
                rows: vec![
                    served_by("Later", "later/one", "later-one"),
                    served_by("Later", "later/two", "later-two"),
                ],
                problem: None,
            })
            .unwrap();
        assert_eq!(picker.settle(), Arrival::Rows(Vec::new()));
        handle_key(&mut picker, KeyCode::Down, KeyModifiers::NONE);
        assert_eq!(picker.chosen().unwrap().key, "later/two");

        answer
            .send(Listed::Settled {
                slot: 0,
                rows: vec![served_by("Earlier", "earlier/one", "earlier-one")],
                problem: None,
            })
            .unwrap();
        answer.send(Listed::Done).unwrap();
        assert_eq!(picker.settle(), Arrival::Rows(Vec::new()));

        assert_eq!(
            picker.chosen().unwrap().key,
            "later/two",
            "the cursor followed the index instead of the model when a row inserted above it"
        );
    }

    /// A service configured ahead of the rest, such as a Bedrock account or a named gateway, often
    /// answers before Brave does, so the first arrival is usually the one that does not carry the
    /// model in use. Nobody has pressed a key or typed by the time the service carrying it answers,
    /// so the cursor is still free to move onto it.
    #[test]
    fn the_cursor_finds_the_model_in_use_in_a_later_arrival_when_an_earlier_one_did_not_carry_it() {
        let (answer, listing) = mpsc::channel();
        let mut picker = Picker::loading(Some("later/one"), listing);

        answer
            .send(Listed::Settled {
                slot: 0,
                rows: vec![served_by("Earlier", "earlier/one", "earlier-one")],
                problem: None,
            })
            .unwrap();
        assert_eq!(picker.settle(), Arrival::Rows(Vec::new()));
        assert_eq!(
            picker.chosen().unwrap().key,
            "earlier/one",
            "the model in use had not arrived yet, so the cursor opens on the only row there is"
        );

        answer
            .send(Listed::Settled {
                slot: 1,
                rows: vec![
                    served_by("Later", "later/one", "later-one"),
                    served_by("Later", "later/two", "later-two"),
                ],
                problem: None,
            })
            .unwrap();
        answer.send(Listed::Done).unwrap();
        assert_eq!(picker.settle(), Arrival::Rows(Vec::new()));

        assert_eq!(
            picker.chosen().unwrap().key,
            "later/one",
            "a later arrival carrying the model in use left the cursor on an earlier row instead"
        );
    }

    /// Where no arrival ever carries the model in use, the cursor still has to stay on the model it
    /// was already on when a later arrival lands above it ([BACKEND-64]). The regression this
    /// rejects is falling back to the first row the way a freshly opened picker would, which is
    /// right only when there is no model to hold onto yet.
    ///
    /// [BACKEND-64]: ../../../docs/specs/backends.md#BACKEND-64
    #[test]
    fn the_cursor_stays_on_its_model_when_a_later_arrival_lands_above_it_and_carries_neither_name()
    {
        let (answer, listing) = mpsc::channel();
        let mut picker = Picker::loading(Some("elsewhere"), listing);

        answer
            .send(Listed::Settled {
                slot: 1,
                rows: vec![
                    served_by("Later", "later/one", "later-one"),
                    served_by("Later", "later/two", "later-two"),
                ],
                problem: None,
            })
            .unwrap();
        assert_eq!(picker.settle(), Arrival::Rows(Vec::new()));
        assert_eq!(picker.chosen().unwrap().key, "later/one");

        answer
            .send(Listed::Settled {
                slot: 0,
                rows: vec![served_by("Earlier", "earlier/one", "earlier-one")],
                problem: None,
            })
            .unwrap();
        answer.send(Listed::Done).unwrap();
        assert_eq!(picker.settle(), Arrival::Rows(Vec::new()));

        assert_eq!(
            picker.chosen().unwrap().key,
            "later/one",
            "a row inserted above the cursor, naming neither model, moved it to the new top row"
        );
    }

    /// A search that matches nothing in a list that has arrived says so, and does not say the list is
    /// loading.
    #[test]
    fn a_search_matching_nothing_in_a_list_that_arrived_does_not_say_it_is_loading() {
        let mut picker = Picker::new(offered(), None);
        typing(&mut picker, "nothing named this");

        let output = rendered(&picker);
        assert!(
            output.contains(t!(model_picker_nothing_matches)),
            "{output}"
        );
        assert!(!output.contains(t!(model_picker_loading)), "{output}");
    }

    fn rendered_at(picker: &Picker, width: u16, height: u16) -> String {
        screen_at(picker, width, height).concat()
    }

    fn rendered(picker: &Picker) -> String {
        rendered_at(picker, 60, 20)
    }

    fn screen_at(picker: &Picker, width: u16, height: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("terminal");
        terminal
            .draw(|frame| draw(frame, picker))
            .expect("draw succeeds");
        terminal
            .backend()
            .buffer()
            .content()
            .chunks(usize::from(width))
            .map(|line| line.iter().map(|cell| cell.symbol()).collect())
            .collect()
    }

    /// What an `openai` entry that names no models is offered (BACKEND-19): the rows OpenAI lists
    /// less the Responses-only ids. The rows state no capability, so chat, reasoning, embedding,
    /// speech, image and moderation models arrive in one list. Each is keyed by the entry's id and
    /// filed under it.
    fn an_openai_roster() -> Vec<Model> {
        [
            "babbage-002",
            "davinci-002",
            "chat-latest",
            "chatgpt-image-latest",
            "gpt-3.5-turbo",
            "gpt-3.5-turbo-0125",
            "gpt-3.5-turbo-instruct",
            "gpt-4.1",
            "gpt-4.1-2025-04-14",
            "gpt-4.1-mini",
            "gpt-4.1-nano",
            "gpt-4o",
            "gpt-4o-2024-11-20",
            "gpt-4o-mini",
            "gpt-4o-mini-2024-07-18",
            "gpt-4o-mini-search-preview",
            "gpt-4o-mini-transcribe",
            "gpt-4o-mini-tts",
            "gpt-4o-search-preview",
            "gpt-4o-transcribe",
            "gpt-5",
            "gpt-5-2025-08-07",
            "gpt-5-chat-latest",
            "gpt-5-mini",
            "gpt-5-nano",
            "gpt-5.1",
            "gpt-5.1-chat-latest",
            "gpt-5.2",
            "gpt-5.4",
            "gpt-5.4-mini",
            "gpt-5.5",
            "gpt-audio",
            "gpt-image-1",
            "gpt-image-1-mini",
            "gpt-realtime",
            "gpt-realtime-mini",
            "o1",
            "o3",
            "o3-mini",
            "o4-mini",
            "omni-moderation-latest",
            "sora-2",
            "text-embedding-3-large",
            "text-embedding-3-small",
            "text-embedding-ada-002",
            "tts-1",
            "tts-1-hd",
            "whisper-1",
        ]
        .iter()
        .map(|id| served_by("openai", &format!("openai/{id}"), id))
        .collect()
    }

    /// VIEW-14, VIEW-15: a roster that mixes chat, embedding, speech and image models, as an
    /// `openai` entry naming no models is offered, is one section under one heading with nothing
    /// capped. A person reaches an embedding or a speech model by typing words from its name, and a
    /// pick is recorded under the entry's id. Rejects a roster cut to a count, a heading repeated
    /// for each row, and a search that matches any word typed where the clause says every word.
    /// The roster is given to the picker as it is, so this test does not reach the filter that
    /// leaves the Responses-only ids out of a listing ([BACKEND-19]).
    ///
    /// [BACKEND-19]: ../../../docs/specs/backends.md#BACKEND-19
    #[test]
    fn an_openai_roster_of_mixed_models_is_one_section_with_every_row_reachable() {
        let roster = an_openai_roster();
        let mut picker = Picker::new(roster.clone(), Some("openai/gpt-4o-mini"));

        assert_eq!(picker.matching().len(), roster.len(), "a row was dropped");
        assert_eq!(
            picker.chosen().map(|model| model.key.as_str()),
            Some("openai/gpt-4o-mini"),
            "the picker did not open on the model in use"
        );
        let output = rendered_at(&picker, 60, 20);
        assert_eq!(output.matches("openai").count(), 1, "{output}");
        assert!(output.contains("● gpt-4o-mini"), "{output}");
        assert!(!output.contains("openai/gpt-4o-mini"), "{output}");

        let found = |picker: &mut Picker, text: &str| -> Vec<String> {
            for _ in 0..picker.search.len() {
                handle_key(picker, KeyCode::Backspace, KeyModifiers::NONE);
            }
            typing(picker, text);
            picker
                .matching()
                .iter()
                .map(|model| model.key.clone())
                .collect()
        };
        assert_eq!(found(&mut picker, "whisper"), ["openai/whisper-1"]);
        assert_eq!(
            found(&mut picker, "embedding"),
            [
                "openai/text-embedding-3-large",
                "openai/text-embedding-3-small",
                "openai/text-embedding-ada-002"
            ]
        );
        assert_eq!(
            found(&mut picker, "gpt-5.4"),
            ["openai/gpt-5.4", "openai/gpt-5.4-mini"]
        );
        assert_eq!(found(&mut picker, "o3 mini"), ["openai/o3-mini"]);

        found(&mut picker, "tts-1-hd");
        assert_eq!(
            handle_key(&mut picker, KeyCode::Enter, KeyModifiers::NONE),
            Outcome::Select
        );
        assert_eq!(
            picker.chosen().map(|model| model.key.as_str()),
            Some("openai/tts-1-hd")
        );
    }

    /// A premium model returns 403 without a subscription, so which rows those are has to be on the
    /// screen rather than discovered by a request failing.
    #[test]
    fn a_premium_model_says_so() {
        let output = rendered(&Picker::new(offered(), None));
        assert!(output.contains(t!(picker_premium)), "{output}");
    }

    /// Which one is in use answers the question a user opened the picker to ask. A mark rather than
    /// a word, so it is found by scanning one column of a list that may be hundreds of rows.
    #[test]
    fn the_model_in_use_is_marked() {
        let output = rendered(&Picker::new(offered(), Some("claude-3-sonnet")));
        assert!(output.contains("● Claude 4 Sonnet"), "{output}");
        assert!(!output.contains("● Llama 3 8B"), "{output}");
    }

    /// The list is drawn from the display names, never the keys: a key is for a request field and
    /// says nothing to a person choosing.
    #[test]
    fn the_list_shows_names_a_person_reads() {
        let output = rendered(&Picker::new(offered(), None));
        assert!(output.contains("Claude Haiku"), "{output}");
        assert!(output.contains("Llama 3 8B"), "{output}");
        assert!(!output.contains("llama-3-8b-instruct"), "{output}");
    }

    /// The same slug is reachable through more than one service, billed and credentialled
    /// differently, so a list of several rosters has to say which rows are whose.
    #[test]
    fn every_service_heads_its_own_section() {
        let output = rendered(&Picker::new(from_two_services(), None));
        assert!(output.contains("OpenRouter"), "{output}");
        assert!(output.contains(t!(picker_service_brave)), "{output}");
        // The gateway said once, over its rows, rather than repeated on each of them.
        assert_eq!(output.matches("OpenRouter").count(), 1, "{output}");
    }

    /// A section is one run of rows: a roster arriving interleaved would otherwise head the same
    /// service twice and leave a person unsure which of the two headings theirs was under.
    #[test]
    fn a_service_that_appears_twice_in_the_roster_is_still_one_section() {
        let interleaved = vec![
            served_by("OpenRouter", "openrouter/one", "one"),
            model("claude-3-sonnet", "Claude 4 Sonnet", false),
            served_by("OpenRouter", "openrouter/two", "two"),
        ];
        let picker = Picker::new(interleaved, None);
        let shown: Vec<&str> = picker
            .matching()
            .iter()
            .map(|model| model.display_name.as_str())
            .collect();
        assert_eq!(shown, ["one", "two", "Claude 4 Sonnet"]);
    }

    /// Scrolled into the middle of a long roster, the rows on screen still have to say whose they
    /// are, or the heading is only ever visible for the models at the top of a service.
    #[test]
    fn a_heading_stays_above_the_rows_when_the_list_is_scrolled() {
        let mut picker = Picker::new(a_roster_longer_than_the_panel(), None);
        for _ in 0..30 {
            handle_key(&mut picker, KeyCode::Down, KeyModifiers::NONE);
        }

        let output = rendered_at(&picker, 60, 14);
        let under_the_cursor = picker.chosen().expect("a model").display_name.clone();
        assert!(
            output.contains(&under_the_cursor),
            "the cursor is off screen: {output}"
        );
        assert!(output.contains("OpenRouter"), "{output}");
    }

    /// Two headings for one service is "one heading per service" broken, and it spends a row of a
    /// six-row list saying the same word twice. The count has to hold at every offset, because the
    /// window a held heading is decided from and the window drawn are a row apart: only some
    /// offsets put the real heading exactly where the held one goes, which is why a test at one
    /// offset saw nothing.
    #[test]
    fn a_service_is_never_given_two_headings_at_once() {
        let mut picker = Picker::new(a_roster_longer_than_the_panel(), None);

        // From the first press, which puts the cursor in the gateway's own section, to well past
        // the offset where the list has started scrolling under it.
        for presses in 1..=12 {
            handle_key(&mut picker, KeyCode::Down, KeyModifiers::NONE);
            let output = rendered_at(&picker, 60, 14);
            let headings = output.matches("OpenRouter").count();
            assert_eq!(
                headings, 1,
                "after {presses} presses the roster has {headings} headings:\n{output}"
            );
        }
    }

    /// A window straddling a boundary begins in the section before the cursor's, and that
    /// section's heading is the one scrolled off, so the rows at the top are the ones that can be
    /// left saying nothing about what answers them. Drawn at every cursor offset, at each terminal
    /// height that leaves the list two to six rows, so the window begins on a heading, on a gap
    /// and on a model at both boundaries, the one at the end of the list included. The cursor's row
    /// is asserted too, because a list that never scrolled would show every heading.
    #[test]
    fn no_row_on_screen_is_without_its_service_heading_wherever_the_list_is_scrolled() {
        let roster = a_long_section_between_two_short_ones();
        let services: Vec<&str> = roster.iter().map(service_of).collect();
        let answered_by = |name: &str| {
            roster
                .iter()
                .find(|model| model.display_name == name)
                .map(service_of)
        };

        for height in 10..=14 {
            let mut picker = Picker::new(roster.clone(), None);
            for presses in 0..roster.len() {
                if presses > 0 {
                    handle_key(&mut picker, KeyCode::Down, KeyModifiers::NONE);
                }
                let screen = screen_at(&picker, 60, height);
                let shown = screen.join("\n");
                let mut heading = None;
                let mut drawn = Vec::new();
                for line in &screen {
                    let text = line
                        .trim_matches(|c: char| c == '│' || c.is_whitespace())
                        .trim_start_matches(['●', '▾'])
                        .trim();
                    if text.is_empty() {
                        heading = None;
                    } else if services.contains(&text) {
                        heading = Some(text);
                    } else if let Some(service) = answered_by(text) {
                        assert_eq!(
                            heading,
                            Some(service),
                            "at {height} rows, after {presses} presses {text} is drawn without its \
                             heading:\n{shown}"
                        );
                        drawn.push(text);
                    }
                }
                let under_the_cursor = picker.chosen().expect("a model").display_name.as_str();
                assert!(
                    drawn.contains(&under_the_cursor),
                    "at {height} rows, after {presses} presses the cursor is off screen:\n{shown}"
                );
            }
        }
    }

    /// A terminal short enough to leave the list two rows is where the heading is needed most and
    /// affordable least. Abandoning it there draws two model rows with nothing on the panel saying
    /// what would answer either, which is the whole of what sections are drawn for.
    #[test]
    fn a_heading_is_held_where_the_list_has_room_for_two_rows() {
        let mut picker = Picker::new(a_roster_longer_than_the_panel(), None);
        for _ in 0..30 {
            handle_key(&mut picker, KeyCode::Down, KeyModifiers::NONE);
        }

        // Ten rows leave the list two: one for the held heading, one for the row under the cursor.
        let output = rendered_at(&picker, 60, 10);
        let under_the_cursor = picker.chosen().expect("a model").display_name.clone();
        assert!(
            output.contains("OpenRouter"),
            "no service heading: {output}"
        );
        assert!(
            output.contains(&under_the_cursor),
            "the cursor is off screen: {output}"
        );
        // The row above the cursor's is the one the heading was held in place of, so seeing it means
        // the list was taller than two rows and this is not the case the fix is about.
        assert!(
            !output.contains("model-28"),
            "the list is taller than two rows: {output}"
        );
    }

    /// Nine rows would leave the list one with the two blank rows kept. The panel gives up a blank
    /// row instead, so the list has the two rows that a heading and the cursor's row need.
    #[test]
    fn a_blank_row_is_given_up_so_the_heading_and_the_cursor_both_fit() {
        let mut picker = Picker::new(a_roster_longer_than_the_panel(), None);
        for _ in 0..30 {
            handle_key(&mut picker, KeyCode::Down, KeyModifiers::NONE);
        }

        let output = rendered_at(&picker, 60, 9);
        let under_the_cursor = picker.chosen().expect("a model").display_name.clone();
        assert!(
            output.contains("OpenRouter"),
            "a row is on screen without its service heading: {output}"
        );
        assert!(
            output.contains(&under_the_cursor),
            "the cursor is off screen: {output}"
        );
        assert!(
            !output.contains("model-28"),
            "the list is taller than two rows: {output}"
        );
    }

    /// One row cannot carry both, and the model is the half a person opened the picker for: a panel
    /// saying only whose models these are and never which answers nothing.
    #[test]
    fn a_list_with_room_for_one_row_keeps_the_row_under_the_cursor() {
        let mut picker = Picker::new(a_roster_longer_than_the_panel(), None);
        for _ in 0..30 {
            handle_key(&mut picker, KeyCode::Down, KeyModifiers::NONE);
        }

        // Seven rows leave the list one, with no blank row left to give up.
        let output = rendered_at(&picker, 60, 7);
        let under_the_cursor = picker.chosen().expect("a model").display_name.clone();
        assert!(
            output.contains(&under_the_cursor),
            "the cursor is off screen: {output}"
        );
        // A heading on screen here would have to be standing where the cursor's row goes, which pins
        // the height: a list of two rows or more has room for both.
        assert!(
            !output.contains("OpenRouter"),
            "the list is taller than one row: {output}"
        );
    }

    /// Nothing on screen and no word for it reads as a picker that has broken, rather than as a
    /// search that is too narrow.
    #[test]
    fn a_search_matching_nothing_says_so() {
        let mut picker = Picker::new(offered(), None);
        typing(&mut picker, "zzz");
        let output = rendered(&picker);
        assert!(
            output.contains(t!(model_picker_nothing_matches)),
            "{output}"
        );
    }

    /// A picker that covered the screen would replace the session with a page that looks like a
    /// different program. The same centred panel every other question here takes.
    #[test]
    fn the_picker_is_drawn_as_a_centred_panel() {
        let picker = Picker::new(offered(), None);
        let mut terminal = Terminal::new(TestBackend::new(60, 20)).expect("terminal");
        terminal
            .draw(|frame| {
                frame.render_widget(
                    Paragraph::new("the session behind it"),
                    Rect::new(0, 0, 60, 1),
                );
                draw(frame, &picker);
            })
            .expect("draw succeeds");
        let screen: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(screen.contains("the session behind it"), "{screen}");
    }

    /// VIEW-14: the panel is bordered and sits in the middle of the frame: the same margin to its
    /// left and its right, and the same above and below it (one cell more at the bottom or the
    /// right where the difference is odd), at each size drawn, and the border is on the cells the
    /// panel's area names. The expected width is the frame's less two cells either side up to the
    /// widest the panel is, written here and not read from the function that places it.
    ///
    /// Rejects: a panel placed at the left edge or the top (`x` or `y` of 0), one that fills the
    /// frame, and one placed by the frame's size and not by its own, which the row 0 text of
    /// `the_picker_is_drawn_as_a_centred_panel` cannot tell from a centred one.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn the_picker_is_bordered_and_sits_in_the_middle_of_the_frame() {
        for (width, height, expected_width) in [(60u16, 20u16, 56u16), (100, 30, 76), (80, 40, 76)]
        {
            let picker = Picker::new(offered(), None);
            let frame = Rect::new(0, 0, width, height);
            let area = placed(frame, &picker).area;

            assert_eq!(area.width, expected_width, "{width}x{height}: width");
            assert!(
                area.height < height,
                "{width}x{height}: the panel fills the frame"
            );
            let (left, right) = (area.x, width - area.right());
            let (above, below) = (area.y, height - area.bottom());
            assert!(
                left > 0 && right.abs_diff(left) <= 1,
                "{width}x{height}: margins {left} left, {right} right"
            );
            assert!(
                above > 0 && below.abs_diff(above) <= 1,
                "{width}x{height}: margins {above} above, {below} below"
            );

            let screen = screen_at(&picker, width, height);
            let cell = |x: u16, y: u16| {
                screen[usize::from(y)]
                    .chars()
                    .nth(usize::from(x))
                    .expect("a cell")
            };
            assert_eq!(cell(area.x, area.y), '╭', "{width}x{height}: top left");
            assert_eq!(
                cell(area.right() - 1, area.y),
                '╮',
                "{width}x{height}: top right"
            );
            assert_eq!(
                cell(area.x, area.bottom() - 1),
                '╰',
                "{width}x{height}: bottom left"
            );
            assert_eq!(
                cell(area.right() - 1, area.bottom() - 1),
                '╯',
                "{width}x{height}: bottom right"
            );
        }
    }

    /// A panel that grew past the frame would draw nothing at all on a terminal somebody has
    /// squeezed into a corner.
    #[test]
    fn the_panel_stays_inside_a_tiny_terminal() {
        let picker = Picker::new(offered(), None);
        let area = Rect::new(0, 0, 20, 6);
        let panel = centred(area, &picker);
        assert!(panel.width <= area.width, "{panel:?}");
        assert!(panel.height <= area.height, "{panel:?}");
        // Drawn rather than only measured, since a panel wider than the frame panics on render.
        rendered_at(&picker, 20, 6);
    }

    /// A name too long for the panel is cut where it runs out of room. Cutting the front would
    /// take the upstream off a gateway slug, which is the half that says what the model is.
    #[test]
    fn a_name_too_long_for_the_panel_keeps_its_beginning() {
        let long = model(
            "some/very-long-vendor/model-name-that-will-not-fit",
            "some/very-long-vendor/model-name-that-will-not-fit",
            false,
        );
        let output = rendered_at(&Picker::new(vec![long], None), 30, 12);
        assert!(output.contains("some/very-long"), "{output}");
        assert!(output.contains('…'), "{output}");
    }

    fn press(row: u16, column: u16) -> MouseEvent {
        MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }
    }

    fn event(kind: MouseEventKind, row: u16, column: u16) -> MouseEvent {
        MouseEvent {
            kind,
            ..press(row, column)
        }
    }

    /// The panel as a `width` by `height` frame draws it, and the text of every row of the frame.
    fn shown_in(picker: &Picker, width: u16, height: u16) -> (Placed, Vec<String>) {
        (
            placed(Rect::new(0, 0, width, height), picker),
            screen_at(picker, width, height),
        )
    }

    /// The row of the frame a text is drawn on, and a cell in it.
    fn row_of(screen: &[String], text: &str) -> (u16, u16) {
        let row = screen
            .iter()
            .position(|row| row.contains(text))
            .unwrap_or_else(|| panic!("{text} is not on the screen: {screen:#?}"));
        let column = screen[row].find(text).expect("it is on the row");
        (row as u16, column as u16 + 1)
    }

    fn named(picker: &Picker) -> Option<&str> {
        picker.chosen().map(|model| model.display_name.as_str())
    }

    /// The service whose folded heading the cursor is on, if it is on one.
    fn on_heading(picker: &Picker) -> Option<String> {
        let matching = picker.matching();
        rows(picker, &matching).iter().find_map(|row| match row {
            Row::Service(service, Some(folded)) if folded.cursor => Some(service.to_string()),
            _ => None,
        })
    }

    /// MOUSE-15. Rejects: a press that moves nothing, one that takes at once, and a model found from
    /// the row it was not drawn on: the first press puts the cursor on the model it landed on, among
    /// models under two headings, and a second on the same cell takes it.
    #[test]
    fn a_press_on_a_model_moves_the_cursor_and_a_second_takes_it() {
        let mut picker = Picker::new(from_two_services(), None);
        let (shown, screen) = shown_in(&picker, 80, 24);
        let (row, column) = row_of(&screen, "moonshot/kimi-k2");
        let (mut last, now) = (None, std::time::Instant::now());

        let outcome = handle_mouse(&mut picker, shown, press(row, column), &mut last, now, 3);
        assert_eq!(outcome, Outcome::Continue);
        assert_eq!(named(&picker), Some("moonshot/kimi-k2"));

        let outcome = handle_mouse(&mut picker, shown, press(row, column), &mut last, now, 3);
        assert_eq!(outcome, Outcome::Select);
        assert_eq!(named(&picker), Some("moonshot/kimi-k2"));

        // A model under the second heading is found past the gap and the heading between them.
        let mut picker = Picker::new(from_two_services(), None);
        let (row, column) = row_of(&screen, "Claude 4 Sonnet");
        handle_mouse(&mut picker, shown, press(row, column), &mut last, now, 3);
        assert_eq!(named(&picker), Some("Claude 4 Sonnet"));
    }

    /// MOUSE-15. Rejects: a second press on another model, or after the window, taking a model.
    #[test]
    fn two_presses_on_different_models_or_far_apart_take_nothing() {
        let mut picker = Picker::new(from_two_services(), None);
        let (shown, screen) = shown_in(&picker, 80, 24);
        let first = row_of(&screen, "z-ai/glm-4.6");
        let second = row_of(&screen, "moonshot/kimi-k2");
        let (mut last, now) = (None, std::time::Instant::now());
        let late = now + select::MULTI_CLICK + std::time::Duration::from_millis(1);
        for (at, (row, column), when) in [
            ("first", first, now),
            ("second", second, now),
            ("second again, late", second, late),
        ] {
            let outcome = handle_mouse(&mut picker, shown, press(row, column), &mut last, when, 3);
            assert_eq!(outcome, Outcome::Continue, "{at}");
        }
        assert_eq!(named(&picker), Some("moonshot/kimi-k2"));
    }

    /// MOUSE-15. Rejects: a press on a service's heading, on the space between two sections, on the
    /// search box, on the line of keys or on the border moving the cursor or taking a model, a second
    /// press doing either, and a press of another button, a drag or a release acting.
    #[test]
    fn a_press_on_no_model_and_any_other_mouse_event_leave_the_picker_alone() {
        let mut picker = Picker::new(from_two_services(), None);
        let (shown, screen) = shown_in(&picker, 80, 24);
        let (heading, column) = row_of(&screen, "OpenRouter");
        let (now, mut last) = (std::time::Instant::now(), None);
        let before = named(&picker).map(str::to_string);

        // The heading, the gap above the second heading, the box the search is typed into, the line
        // of keys and the border.
        let gap = shown.list.y + 3;
        assert!(
            screen[usize::from(gap)].trim().is_empty() || screen[usize::from(gap)].contains('│')
        );
        for (row, column) in [
            (heading, column),
            (gap, shown.list.x + 2),
            (shown.list.y.saturating_sub(2), shown.list.x),
            (shown.area.bottom() - 2, shown.list.x),
            (shown.area.y, shown.list.x + 3),
        ] {
            for _ in 0..2 {
                let outcome =
                    handle_mouse(&mut picker, shown, press(row, column), &mut last, now, 3);
                assert_eq!(outcome, Outcome::Continue, "({row}, {column})");
            }
        }
        for kind in [
            MouseEventKind::Up(MouseButton::Left),
            MouseEventKind::Drag(MouseButton::Left),
            MouseEventKind::Down(MouseButton::Right),
            MouseEventKind::Down(MouseButton::Middle),
            MouseEventKind::Moved,
        ] {
            let mouse = event(kind, shown.list.y + 1, shown.list.x + 2);
            for _ in 0..2 {
                assert_eq!(
                    handle_mouse(&mut picker, shown, mouse, &mut last, now, 3),
                    Outcome::Continue,
                    "{kind:?}"
                );
            }
        }
        assert_eq!(named(&picker).map(str::to_string), before);
    }

    /// MOUSE-47. Rejects: a left press outside the panel leaving the model picker open or taking the
    /// model under the cursor, and a press on the panel's border counting as outside.
    #[test]
    fn a_left_press_outside_the_panel_keeps_the_current_model() {
        let picker = Picker::new(from_two_services(), None);
        let (shown, _) = shown_in(&picker, 80, 24);
        let panel = shown.area;
        let (now, mut last) = (std::time::Instant::now(), None);
        for (row, column) in [
            (0, 0),
            (panel.y - 1, panel.x + 3),
            (panel.bottom(), panel.x + 3),
            (panel.y + 2, panel.x - 1),
            (panel.y + 2, panel.right()),
        ] {
            let mut picker = Picker::new(from_two_services(), None);
            let outcome = handle_mouse(&mut picker, shown, press(row, column), &mut last, now, 3);
            assert_eq!(outcome, Outcome::Cancel, "({row}, {column})");
        }
        let mut picker = picker;
        let outcome = handle_mouse(
            &mut picker,
            shown,
            press(panel.y, panel.x),
            &mut last,
            now,
            3,
        );
        assert_eq!(outcome, Outcome::Continue, "the corner of the border");
        let right = event(MouseEventKind::Down(MouseButton::Right), 0, 0);
        assert_eq!(
            handle_mouse(&mut picker, shown, right, &mut last, now, 3),
            Outcome::Continue
        );
    }

    /// MOUSE-46. Rejects: a wheel turn that counts headings and gaps as rows, moves the other way,
    /// goes past either end, or takes or leaves the picker.
    #[test]
    fn the_wheel_moves_the_cursor_by_the_models_asked_over_the_headings() {
        let mut picker = Picker::new(from_two_services(), None);
        let (shown, _) = shown_in(&picker, 80, 24);
        let (now, mut last) = (std::time::Instant::now(), None);
        let mut turn = |picker: &mut Picker, kind, wheel| {
            let outcome = handle_mouse(picker, shown, event(kind, 0, 0), &mut last, now, wheel);
            assert_eq!(outcome, Outcome::Continue, "{kind:?}");
            named(picker).map(str::to_string)
        };
        // The models in the order drawn: two under OpenRouter, then the default and Claude, with the
        // cursor opening on the default.
        let default = the_default().display_name;
        assert_eq!(
            turn(&mut picker, MouseEventKind::ScrollUp, 9).as_deref(),
            Some("z-ai/glm-4.6"),
            "past the first model"
        );
        assert_eq!(
            turn(&mut picker, MouseEventKind::ScrollDown, 2).as_deref(),
            Some(default.as_str()),
            "the gap and the heading between the sections were counted as rows"
        );
        assert_eq!(
            turn(&mut picker, MouseEventKind::ScrollDown, 1).as_deref(),
            Some("Claude 4 Sonnet")
        );
        assert_eq!(
            turn(&mut picker, MouseEventKind::ScrollDown, 5).as_deref(),
            Some("Claude 4 Sonnet"),
            "past the last model"
        );
        assert_eq!(
            turn(&mut picker, MouseEventKind::ScrollUp, 1).as_deref(),
            Some(default.as_str())
        );
    }

    /// MOUSE-15. Rejects: finding a press's model from where it sits in the roster, when the list has
    /// scrolled and a held heading takes the top row: each model drawn is the one a press on its row
    /// moves the cursor to, and the held heading is no model.
    #[test]
    fn a_press_finds_its_model_in_a_list_that_has_scrolled_under_a_held_heading() {
        let mut picker = Picker::new(a_roster_longer_than_the_panel(), None);
        for _ in 0..30 {
            handle_key(&mut picker, KeyCode::Down, KeyModifiers::NONE);
        }
        let (shown, screen) = shown_in(&picker, 60, 14);
        let (now, mut last) = (std::time::Instant::now(), None);

        let held = usize::from(shown.list.y);
        assert!(screen[held].contains("OpenRouter"), "{:?}", screen[held]);
        handle_mouse(
            &mut picker,
            shown,
            press(shown.list.y, shown.list.x + 2),
            &mut last,
            now,
            3,
        );
        assert_eq!(
            named(&picker),
            Some("model-29"),
            "the held heading moved the cursor"
        );

        for row in shown.list.y + 1..shown.list.bottom() {
            let drawn = screen[usize::from(row)].clone();
            let name = drawn
                .split_whitespace()
                .find(|word| word.starts_with("model-"))
                .unwrap_or_else(|| panic!("row {row} holds no model: {drawn:?}"))
                .to_string();
            let mut picker = picker_at(30);
            handle_mouse(
                &mut picker,
                shown,
                press(row, shown.list.x + 2),
                &mut last,
                now,
                3,
            );
            assert_eq!(named(&picker), Some(name.as_str()), "row {row}: {drawn:?}");
        }
    }

    /// The `model-N` a row of the screen draws, where it draws one.
    fn model_in(screen: &[String], row: u16) -> Option<String> {
        screen[usize::from(row)]
            .split_whitespace()
            .find(|word| word.starts_with("model-"))
            .map(str::to_string)
    }

    /// The rows of the list as drawn: what the screen holds from the first row of the list to the
    /// last.
    fn list_rows(screen: &[String], shown: Placed) -> Vec<String> {
        screen[usize::from(shown.list.y)..usize::from(shown.list.bottom())].to_vec()
    }

    /// A press and a release on a cell, as a terminal sends them. The release takes nothing.
    fn click(
        picker: &mut Picker,
        shown: Placed,
        last: &mut Option<Click>,
        now: std::time::Instant,
        (row, column): (u16, u16),
    ) -> Outcome {
        let outcome = handle_mouse(picker, shown, press(row, column), last, now, 3);
        let released = event(MouseEventKind::Up(MouseButton::Left), row, column);
        assert_eq!(
            handle_mouse(picker, shown, released, last, now, 3),
            Outcome::Continue
        );
        outcome
    }

    /// MOUSE-15. Rejects: a double click in place that does not take the model pointed at, because a
    /// press that moved the cursor to a row already drawn slid the list, so the second press landed on
    /// another model. On every model drawn in a list that has not scrolled, and in one that has, a
    /// press and a release, a frame, and a press and a release on the same cell put the cursor on the
    /// model drawn there, leave the rows where they were, and take it.
    #[test]
    fn a_double_click_in_place_takes_the_model_pointed_at_on_every_row_of_a_list_scrolled_or_not() {
        let short = || {
            let mut roster = vec![the_default()];
            for index in 0..3 {
                roster.push(served_by(
                    "OpenRouter",
                    &format!("openrouter/model-{index}"),
                    &format!("model-{index}"),
                ));
            }
            Picker::new(roster, None)
        };
        for (opened, scrolled, height) in [
            (short as fn() -> Picker, false, 24),
            (|| picker_at(40) as Picker, true, 14),
        ] {
            let (shown, screen) = shown_in(&opened(), 60, height);
            let rows: Vec<u16> = (shown.list.y..shown.list.bottom())
                .filter(|&row| model_in(&screen, row).is_some())
                .collect();
            assert!(rows.len() >= 3, "{screen:#?}");
            assert_eq!(
                opened().rows_needed() > usize::from(shown.list.height),
                scrolled,
                "{screen:#?}"
            );
            for row in rows {
                let mut picker = opened();
                let (shown, screen) = shown_in(&picker, 60, height);
                let name = model_in(&screen, row).expect("a model");
                let (now, mut last) = (std::time::Instant::now(), None);
                let cell = (row, shown.list.x + 2);

                let first = click(&mut picker, shown, &mut last, now, cell);
                assert_eq!(first, Outcome::Continue, "scrolled {scrolled}, row {row}");
                assert_eq!(named(&picker), Some(name.as_str()));
                let (_, redrawn) = shown_in(&picker, 60, height);
                let second = click(&mut picker, shown, &mut last, now, cell);
                assert_eq!(second, Outcome::Select, "scrolled {scrolled}, row {row}");
                assert_eq!(named(&picker), Some(name.as_str()));
                assert_eq!(
                    list_rows(&redrawn, shown),
                    list_rows(&screen, shown),
                    "scrolled {scrolled}, row {row}: the press slid the list"
                );
            }
        }
    }

    /// BACKEND-64, MOUSE-15. Rejects: Enter or a second press taking the row under the cursor while
    /// a service a picker asked for has not answered yet. Rows stream in as each service answers
    /// ([BACKEND-64]), so a row can be drawn, and a double click can land on it, before every service
    /// has settled.
    ///
    /// [BACKEND-64]: ../../../docs/specs/backends.md#BACKEND-64
    #[test]
    fn enter_and_a_double_click_take_nothing_while_a_service_has_not_yet_answered() {
        let (answer, listing) = mpsc::channel();
        let mut picker = Picker::loading(None, listing);
        answer
            .send(Listed::Settled {
                slot: 0,
                rows: vec![served_by("Earlier", "earlier/one", "earlier-one")],
                problem: None,
            })
            .unwrap();
        assert_eq!(picker.settle(), Arrival::Rows(Vec::new()));
        assert!(picker.is_loading());
        assert_eq!(picker.chosen().expect("a model").key, "earlier/one");

        assert_eq!(
            handle_key(&mut picker, KeyCode::Enter, KeyModifiers::NONE),
            Outcome::Continue,
            "Enter took a row before every service answered"
        );

        let (shown, _) = shown_in(&picker, 60, 14);
        let cell = (shown.list.y, shown.list.x + 2);
        let (now, mut last) = (std::time::Instant::now(), None);
        assert_eq!(
            click(&mut picker, shown, &mut last, now, cell),
            Outcome::Continue
        );
        assert_eq!(
            click(&mut picker, shown, &mut last, now, cell),
            Outcome::Continue,
            "a double click took a row before every service answered"
        );
    }

    /// MOUSE-15. Rejects: a second press counted with the first when the list moved between them,
    /// which takes a model the first press did not name: the wheel moves the cursor and the list with
    /// it, so the cell holds another model, and a press there is a first press on that model. A press
    /// where the model first named is drawn now is the second press on it, and takes it.
    #[test]
    fn a_press_where_the_wheel_has_since_drawn_another_model_is_a_first_press_on_it() {
        let (now, mut last) = (std::time::Instant::now(), None);
        let mut picker = picker_at(40);
        let (shown, screen) = shown_in(&picker, 60, 14);
        let row = (shown.list.y..shown.list.bottom())
            .find(|&row| model_in(&screen, row).is_some())
            .expect("a model");
        let cell = (row, shown.list.x + 2);
        let first_named = model_in(&screen, row).expect("a model");

        click(&mut picker, shown, &mut last, now, cell);
        assert_eq!(named(&picker), Some(first_named.as_str()));
        let wheel = |kind| event(kind, row, cell.1);
        handle_mouse(
            &mut picker,
            shown,
            wheel(MouseEventKind::ScrollUp),
            &mut last,
            now,
            3,
        );
        let (_, redrawn) = shown_in(&picker, 60, 14);
        let drawn_there_now = model_in(&redrawn, row).expect("a model");
        assert_ne!(
            drawn_there_now, first_named,
            "the wheel did not move the list"
        );
        let outcome = click(&mut picker, shown, &mut last, now, cell);
        assert_eq!(
            outcome,
            Outcome::Continue,
            "a model nobody pressed first was taken"
        );
        assert_eq!(named(&picker), Some(drawn_there_now.as_str()));

        let mut picker = picker_at(40);
        let mut last = None;
        click(&mut picker, shown, &mut last, now, cell);
        handle_mouse(
            &mut picker,
            shown,
            wheel(MouseEventKind::ScrollDown),
            &mut last,
            now,
            3,
        );
        let (_, redrawn) = shown_in(&picker, 60, 14);
        let moved_to = (shown.list.y..shown.list.bottom())
            .find(|&at| model_in(&redrawn, at).as_deref() == Some(first_named.as_str()))
            .expect("the model first named is still drawn");
        let outcome = click(&mut picker, shown, &mut last, now, (moved_to, cell.1));
        assert_eq!(
            outcome,
            Outcome::Select,
            "the model first named was not taken"
        );
        assert_eq!(named(&picker), Some(first_named.as_str()));
    }

    /// MOUSE-15. Rejects: a window that stays where a press left it once a key moves the cursor: the
    /// keys and the wheel move it as they always did, so the picker a press and a key left draws what
    /// the picker the keys alone reach the same model in draws.
    #[test]
    fn a_key_after_a_press_moves_the_list_as_the_keys_alone_do() {
        let mut pressed = picker_at(40);
        let (shown, screen) = shown_in(&pressed, 60, 14);
        let (now, mut last) = (std::time::Instant::now(), None);
        let row = (shown.list.y..shown.list.bottom())
            .find(|&row| model_in(&screen, row).is_some())
            .expect("a model");
        let first_named = model_in(&screen, row).expect("a model");
        click(&mut pressed, shown, &mut last, now, (row, shown.list.x + 2));
        handle_key(&mut pressed, KeyCode::Down, KeyModifiers::NONE);
        let (_, after_a_key) = shown_in(&pressed, 60, 14);

        let mut keys = picker_at(40);
        while named(&keys) != Some(first_named.as_str()) {
            handle_key(&mut keys, KeyCode::Up, KeyModifiers::NONE);
        }
        handle_key(&mut keys, KeyCode::Down, KeyModifiers::NONE);
        let (_, by_keys) = shown_in(&keys, 60, 14);

        assert_eq!(named(&pressed), named(&keys));
        assert_eq!(list_rows(&after_a_key, shown), list_rows(&by_keys, shown));
    }

    fn picker_at(index: usize) -> Picker {
        let mut picker = Picker::new(a_roster_longer_than_the_panel(), None);
        for _ in 0..index {
            handle_key(&mut picker, KeyCode::Down, KeyModifiers::NONE);
        }
        picker
    }

    /// Three sections of two models, so a section can be folded with one either side of it, and
    /// none of them is the default model the cursor would open on: it opens on `alpha-one`.
    fn three_services() -> Vec<Model> {
        vec![
            served_by("Alpha", "alpha/one", "alpha-one"),
            served_by("Alpha", "alpha/two", "alpha-two"),
            served_by("Beta", "beta/one", "beta-one"),
            served_by("Beta", "beta/two", "beta-two"),
            served_by("Gamma", "gamma/one", "gamma-one"),
            served_by("Gamma", "gamma/two", "gamma-two"),
        ]
    }

    fn pressed(picker: &mut Picker, keys: &[KeyCode]) {
        for key in keys {
            let outcome = handle_key(picker, *key, KeyModifiers::NONE);
            assert_eq!(outcome, Outcome::Continue, "{key:?}");
        }
    }

    /// The text of each row of a screen without the border and the marks the picker puts before a
    /// name, which is what a model's name or a service's is when it is drawn.
    fn names_on(screen: &[String]) -> Vec<String> {
        screen
            .iter()
            .map(|line| {
                line.trim_matches(|c: char| c == '│' || c.is_whitespace())
                    .trim_start_matches(['●', '▾', '▸'])
                    .trim()
                    .to_string()
            })
            .collect()
    }

    /// The fill behind the first cell of `text` and whether the colours are swapped there: the two
    /// ways [`theme::picked_out`] marks a row, so a row is the one the cursor is on exactly where
    /// these match the cursor's row.
    fn look_of(picker: &Picker, text: &str) -> (ratatui::style::Color, bool) {
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).expect("terminal");
        terminal
            .draw(|frame| draw(frame, picker))
            .expect("draw succeeds");
        let buffer = terminal.backend().buffer().clone();
        let screen: Vec<String> = buffer
            .content()
            .chunks(80)
            .map(|line| line.iter().map(|cell| cell.symbol()).collect())
            .collect();
        let (row, byte) = screen
            .iter()
            .enumerate()
            .find_map(|(row, line)| line.find(text).map(|byte| (row, byte)))
            .unwrap_or_else(|| panic!("{text} is not on the screen: {screen:#?}"));
        let column = screen[row][..byte].chars().count();
        let cell = &buffer[(column as u16, row as u16)];
        (cell.bg, cell.modifier.contains(Modifier::REVERSED))
    }

    /// VIEW-40. Rejects: a fold that hides the wrong section or every section, one that leaves the
    /// models drawn under a heading that says they are folded, and a heading that does not say how
    /// many models it is holding back or which way it will open.
    #[test]
    fn left_folds_the_section_the_cursor_is_in_to_its_heading() {
        let mut picker = Picker::new(three_services(), None);
        pressed(&mut picker, &[KeyCode::Down, KeyCode::Down, KeyCode::Left]);

        let output = rendered_at(&picker, 60, 20);
        assert!(output.contains("▸ Beta  (2)"), "{output}");
        for gone in ["beta-one", "beta-two"] {
            assert!(!output.contains(gone), "{gone} is drawn folded: {output}");
        }
        for kept in ["alpha-one", "alpha-two", "gamma-one", "gamma-two"] {
            assert!(output.contains(kept), "{kept} was folded away: {output}");
        }
        assert!(output.contains("▾ Alpha"), "{output}");
        assert!(output.contains("▾ Gamma"), "{output}");
    }

    /// VIEW-40. Rejects: a fold that leaves the cursor on a model no longer drawn, one that moves
    /// it to another section so the heading just folded cannot be opened, and one that puts it
    /// anywhere but the heading of the section folded, whichever model of the section it was on.
    #[test]
    fn a_fold_puts_the_cursor_on_the_heading_it_folded() {
        let mut first = Picker::new(three_services(), None);
        pressed(&mut first, &[KeyCode::Left]);
        assert_eq!(named(&first), None);
        assert_eq!(on_heading(&first).as_deref(), Some("Alpha"));

        let mut middle = Picker::new(three_services(), None);
        pressed(&mut middle, &[KeyCode::Down, KeyCode::Down, KeyCode::Down]);
        assert_eq!(named(&middle), Some("beta-two"));
        pressed(&mut middle, &[KeyCode::Left]);
        assert_eq!(named(&middle), None);
        assert_eq!(on_heading(&middle).as_deref(), Some("Beta"));

        let mut last = Picker::new(three_services(), None);
        pressed(&mut last, &[KeyCode::End, KeyCode::Left]);
        assert_eq!(named(&last), None);
        assert_eq!(on_heading(&last).as_deref(), Some("Gamma"));
    }

    /// VIEW-40. Rejects: arrow keys, Home and End that stop on a model in a folded section, which
    /// is a row on no screen, and ones that go over the heading of a folded section, which leaves
    /// it with no way to be reached. Up and Down go over the models and stop on the heading, and
    /// Home and End go to the first and last rows a person sees when the sections at both ends are
    /// folded.
    #[test]
    fn the_keys_stop_on_the_heading_of_a_folded_section_and_go_over_its_models() {
        let mut picker = Picker::new(three_services(), None);
        pressed(&mut picker, &[KeyCode::Down, KeyCode::Down, KeyCode::Left]);
        assert_eq!(on_heading(&picker).as_deref(), Some("Beta"));
        pressed(&mut picker, &[KeyCode::Up]);
        assert_eq!(named(&picker), Some("alpha-two"), "up into the fold");
        pressed(&mut picker, &[KeyCode::Down]);
        assert_eq!(on_heading(&picker).as_deref(), Some("Beta"), "down to it");
        pressed(&mut picker, &[KeyCode::Down]);
        assert_eq!(named(&picker), Some("gamma-one"), "down past the fold");
        pressed(&mut picker, &[KeyCode::Up]);
        assert_eq!(on_heading(&picker).as_deref(), Some("Beta"), "up to it");

        let mut ends = Picker::new(three_services(), None);
        pressed(&mut ends, &[KeyCode::Left]);
        pressed(
            &mut ends,
            &[KeyCode::Down, KeyCode::Down, KeyCode::Down, KeyCode::Left],
        );
        assert_eq!(on_heading(&ends).as_deref(), Some("Gamma"));
        pressed(&mut ends, &[KeyCode::Home]);
        assert_eq!(on_heading(&ends).as_deref(), Some("Alpha"), "Home");
        pressed(&mut ends, &[KeyCode::End]);
        assert_eq!(on_heading(&ends).as_deref(), Some("Gamma"), "End");
    }

    /// VIEW-40. Rejects: a list with every section folded that the arrow keys cannot move through,
    /// which leaves a person with the cursor on the last heading folded and no key to reach the
    /// others but Right, one section at a time. Up and Down walk the headings and stop at both
    /// ends, and Right opens the section the cursor is on and no other.
    #[test]
    fn the_arrows_walk_the_headings_of_a_list_folded_entirely() {
        let mut picker = Picker::new(three_services(), None);
        pressed(&mut picker, &[KeyCode::Left, KeyCode::Down, KeyCode::Left]);
        pressed(&mut picker, &[KeyCode::Down, KeyCode::Left]);
        assert_eq!(on_heading(&picker).as_deref(), Some("Gamma"));
        let drawn = rendered_at(&picker, 60, 20);
        assert!(
            !drawn.contains("-one") && !drawn.contains("-two"),
            "a model is drawn: {drawn}"
        );

        pressed(&mut picker, &[KeyCode::Up]);
        assert_eq!(on_heading(&picker).as_deref(), Some("Beta"));
        pressed(&mut picker, &[KeyCode::Up]);
        assert_eq!(on_heading(&picker).as_deref(), Some("Alpha"));
        pressed(&mut picker, &[KeyCode::Up]);
        assert_eq!(
            on_heading(&picker).as_deref(),
            Some("Alpha"),
            "past the top"
        );

        pressed(&mut picker, &[KeyCode::Down, KeyCode::Down, KeyCode::Down]);
        assert_eq!(on_heading(&picker).as_deref(), Some("Gamma"), "the bottom");

        pressed(&mut picker, &[KeyCode::Up, KeyCode::Right]);
        assert_eq!(named(&picker), Some("beta-one"));
        let drawn = rendered_at(&picker, 60, 20);
        assert!(drawn.contains("beta-two"), "{drawn}");
        assert!(
            !drawn.contains("alpha-one") && !drawn.contains("gamma-one"),
            "{drawn}"
        );
    }

    /// VIEW-40. Rejects: a picker that closes when Enter is pressed on a section folded away, which
    /// is what taking nothing does everywhere else, and one that offers a model nobody could see.
    /// Escape still leaves, and Right brings the models back to be taken.
    #[test]
    fn nothing_is_taken_from_a_section_folded_away() {
        let mut picker = Picker::new(one_service_and_a_word_in_common(), None);
        pressed(&mut picker, &[KeyCode::Left]);
        assert!(picker.chosen().is_none(), "a folded model is offered");

        let outcome = handle_key(&mut picker, KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(outcome, Outcome::Continue, "Enter on a folded section");
        pressed(&mut picker, &[KeyCode::Left]);
        assert!(picker.chosen().is_none(), "folding twice opened it");
        let outcome = handle_key(&mut picker, KeyCode::Esc, KeyModifiers::NONE);
        assert_eq!(outcome, Outcome::Cancel);

        pressed(&mut picker, &[KeyCode::Right]);
        assert_eq!(named(&picker), Some("llama-8b"));
        let outcome = handle_key(&mut picker, KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(outcome, Outcome::Select);

        // A section folded beside the cursor's does not stop it being taken.
        let mut beside = Picker::new(three_services(), None);
        pressed(&mut beside, &[KeyCode::Down, KeyCode::Down, KeyCode::Left]);
        let outcome = handle_key(&mut beside, KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(outcome, Outcome::Continue, "Enter on the heading folded");
        pressed(&mut beside, &[KeyCode::Down]);
        let outcome = handle_key(&mut beside, KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(outcome, Outcome::Select);
        assert_eq!(named(&beside), Some("gamma-one"));
    }

    /// VIEW-40. Rejects: Right that opens nothing, one that leaves the cursor where it was and not
    /// in the section that opened, one that opens every section at once, and one that opens them in
    /// an order a person cannot predict. The section the cursor is in opens first, then the nearest
    /// one above it, then the first in the list.
    #[test]
    fn right_opens_a_folded_section_and_puts_the_cursor_on_its_first_model() {
        let mut picker = Picker::new(three_services(), None);
        // Fold all three: Alpha, then Gamma, then Beta, which is the one the cursor is left in.
        pressed(&mut picker, &[KeyCode::Left]);
        pressed(
            &mut picker,
            &[KeyCode::Down, KeyCode::Down, KeyCode::Down, KeyCode::Left],
        );
        pressed(&mut picker, &[KeyCode::Up, KeyCode::Left]);
        assert!(picker.chosen().is_none());
        assert_eq!(on_heading(&picker).as_deref(), Some("Beta"));
        let drawn = rendered_at(&picker, 60, 20);
        for folded in ["▸ Alpha  (2)", "▸ Beta  (2)", "▸ Gamma  (2)"] {
            assert!(drawn.contains(folded), "{folded}: {drawn}");
        }

        pressed(&mut picker, &[KeyCode::Right]);
        assert_eq!(
            named(&picker),
            Some("beta-one"),
            "the section holding the cursor"
        );
        let drawn = rendered_at(&picker, 60, 20);
        assert!(drawn.contains("beta-two"), "{drawn}");
        assert!(
            !drawn.contains("alpha-one") && !drawn.contains("gamma-one"),
            "{drawn}"
        );

        pressed(&mut picker, &[KeyCode::Right]);
        assert_eq!(named(&picker), Some("alpha-one"), "the nearest one above");
        pressed(&mut picker, &[KeyCode::Right]);
        assert_eq!(named(&picker), Some("gamma-one"), "the first one left");
        pressed(&mut picker, &[KeyCode::Right]);
        assert_eq!(
            named(&picker),
            Some("gamma-one"),
            "nothing was left to open"
        );
        let drawn = rendered_at(&picker, 60, 20);
        assert!(!drawn.contains('▸'), "{drawn}");
    }

    /// VIEW-40. Rejects: folds that outlive a search, which hide the very models a person typed to
    /// find, and a cursor that loses its model when the folds go: the cursor was on the heading of
    /// Beta, and is on the first model of Beta once the heading is gone.
    #[test]
    fn typing_or_backspacing_opens_every_section() {
        let mut picker = Picker::new(three_services(), None);
        pressed(&mut picker, &[KeyCode::Down, KeyCode::Down, KeyCode::Left]);
        assert!(!rendered_at(&picker, 60, 20).contains("beta-one"));

        pressed(&mut picker, &[KeyCode::Char('a')]);
        let drawn = rendered_at(&picker, 60, 20);
        assert!(
            drawn.contains("beta-one") && !drawn.contains('▸'),
            "{drawn}"
        );
        assert_eq!(
            named(&picker),
            Some("beta-one"),
            "the cursor lost its model"
        );

        pressed(
            &mut picker,
            &[KeyCode::Down, KeyCode::Down, KeyCode::Down, KeyCode::Left],
        );
        assert!(!rendered_at(&picker, 60, 20).contains("gamma-two"));
        pressed(&mut picker, &[KeyCode::Backspace]);
        let drawn = rendered_at(&picker, 60, 20);
        assert!(
            drawn.contains("gamma-two") && !drawn.contains('▸'),
            "{drawn}"
        );
    }

    /// VIEW-40. Rejects: a folded section that is drawn like any other heading where it holds the
    /// cursor, which leaves a person with an Enter key, no model to take, and nothing on the screen
    /// showing where the cursor is. A folded section the cursor is not in is drawn as a heading.
    #[test]
    fn a_folded_section_holding_the_cursor_is_drawn_as_the_row_it_is_on() {
        let mut on_a_model = Picker::new(one_service_and_a_word_in_common(), None);
        let picked_row = look_of(&on_a_model, "llama-8b");
        let unpicked_heading = look_of(&on_a_model, "OpenRouter");
        assert_ne!(
            picked_row, unpicked_heading,
            "the fixture cannot tell them apart"
        );

        pressed(&mut on_a_model, &[KeyCode::Left]);
        assert_eq!(look_of(&on_a_model, "▸ OpenRouter  (4)"), picked_row);

        let mut beside = Picker::new(three_services(), None);
        pressed(&mut beside, &[KeyCode::Down, KeyCode::Down, KeyCode::Left]);
        assert_eq!(look_of(&beside, "▸ Beta  (2)"), picked_row);
        pressed(&mut beside, &[KeyCode::Down]);
        assert_eq!(look_of(&beside, "▸ Beta  (2)"), unpicked_heading);
        assert_eq!(look_of(&beside, "gamma-one"), picked_row);
    }

    /// VIEW-40, VIEW-41. Rejects: keys that panic, move the cursor or close the picker where there are no
    /// models to act on: a search matching nothing and a list still being waited for.
    #[test]
    fn the_fold_and_page_keys_do_nothing_where_there_are_no_models() {
        let (_held, listing) = mpsc::channel();
        let mut waiting = Picker::loading(None, listing);
        let mut empty = Picker::new(offered(), None);
        typing(&mut empty, "zzzz");
        for picker in [&mut waiting, &mut empty] {
            for key in [
                KeyCode::Left,
                KeyCode::Right,
                KeyCode::PageUp,
                KeyCode::PageDown,
                KeyCode::Home,
                KeyCode::End,
                KeyCode::Up,
                KeyCode::Down,
            ] {
                pressed(picker, &[key]);
                assert!(picker.chosen().is_none(), "{key:?} found a model");
            }
        }
        assert!(waiting.is_loading());
    }

    /// VIEW-40. Rejects: a Ctrl chord read as the key it holds, so Ctrl-Left folds as Left does.
    #[test]
    fn a_ctrl_chord_does_not_fold() {
        let mut picker = Picker::new(three_services(), None);
        let outcome = handle_key(&mut picker, KeyCode::Left, KeyModifiers::CONTROL);
        assert_eq!(outcome, Outcome::Continue);
        let drawn = rendered_at(&picker, 60, 20);
        assert!(
            drawn.contains("alpha-one") && !drawn.contains('▸'),
            "{drawn}"
        );
    }

    /// VIEW-41. Rejects: a page counted in models, which carries the cursor further than the list
    /// shows wherever a heading or a gap is in the way and leaves models that were never on the
    /// screen. At 60 by 15 the list is six rows and a page is five: from the default model on
    /// the second row, past the gap and OpenRouter's heading, to the third of its models. Counting
    /// five models lands two models further on, and counting six rows lands on the fourth.
    #[test]
    fn a_page_moves_the_cursor_a_screenful_less_a_row_counting_headings_and_gaps() {
        let mut picker = Picker::new(a_roster_longer_than_the_panel(), None);
        let (shown, _) = shown_in(&picker, 60, 15);
        assert_eq!(shown.list.height, 6, "the arithmetic below is for six rows");
        assert_eq!(named(&picker), Some("Claude Haiku"));

        pressed(&mut picker, &[KeyCode::PageDown]);
        assert_eq!(named(&picker), Some("model-2"));
        pressed(&mut picker, &[KeyCode::PageUp]);
        assert_eq!(
            named(&picker),
            Some("Claude Haiku"),
            "back to where it began"
        );
    }

    /// VIEW-41. Rejects: pages that skip models, stop short of the end, move the cursor against the
    /// way the key points, or take one press for each model. Every model is drawn on some screen on
    /// the way down and on the way back, across the boundaries of a short section, a long one and
    /// another short one, at each height that leaves the list two to six rows.
    #[test]
    fn paging_shows_every_model_and_stops_at_both_ends() {
        let roster = a_long_section_between_two_short_ones();
        for height in 10..=14 {
            let mut picker = Picker::new(roster.clone(), None);
            pressed(&mut picker, &[KeyCode::Home]);
            let mut seen = std::collections::HashSet::new();
            let mut note = |picker: &Picker| {
                seen.extend(names_on(&screen_at(picker, 60, height)));
            };
            note(&picker);

            // A page is a row less than the list is tall, and at least one row.
            let list = usize::from(placed(Rect::new(0, 0, 60, height), &picker).list.height);
            let step = list.saturating_sub(1).max(1);
            let rows = picker.rows_needed();
            let mut presses = 0;
            let mut was = picker.selected;
            loop {
                pressed(&mut picker, &[KeyCode::PageDown]);
                note(&picker);
                presses += 1;
                assert!(picker.selected >= was, "{height} rows: a page went back");
                if picker.selected == was || presses > rows {
                    break;
                }
                was = picker.selected;
            }
            assert_eq!(
                named(&picker),
                Some("qwen2.5"),
                "{height} rows: did not reach the end"
            );
            for model in &roster {
                assert!(
                    seen.contains(&model.display_name),
                    "{height} rows: {} was never drawn on the way down",
                    model.display_name
                );
            }
            // Each press goes on by the page, so the end is that many rows away at most, and one
            // press for each model, or for each row, is not paging.
            assert!(
                presses <= rows / step + 2,
                "{height} rows: {presses} presses for {rows} rows in pages of {step}"
            );

            let mut seen: std::collections::HashSet<String> =
                names_on(&screen_at(&picker, 60, height))
                    .into_iter()
                    .collect();
            let mut was = picker.selected;
            for _ in 0..=rows {
                pressed(&mut picker, &[KeyCode::PageUp]);
                seen.extend(names_on(&screen_at(&picker, 60, height)));
                assert!(picker.selected <= was, "{height} rows: a page went forward");
                if picker.selected == was {
                    break;
                }
                was = picker.selected;
            }
            assert_eq!(
                named(&picker),
                Some("Claude Haiku"),
                "{height} rows: did not reach the top"
            );
            for model in &roster {
                assert!(
                    seen.contains(&model.display_name),
                    "{height} rows: {} was never drawn on the way up",
                    model.display_name
                );
            }
        }
    }

    /// VIEW-41. Rejects: a page counted over the models of a section folded away, which lands the
    /// cursor on a model that is not drawn. A page lands on the heading of the folded section where
    /// that is the last row within reach: from the default model it reaches the first Ollama
    /// model, and back from the end it stops on OpenRouter's heading.
    #[test]
    fn paging_goes_over_a_folded_section() {
        let mut picker = Picker::new(a_long_section_between_two_short_ones(), None);
        // Down to OpenRouter's first model, then fold it: the cursor goes to the heading.
        pressed(&mut picker, &[KeyCode::Down, KeyCode::Left]);
        assert_eq!(on_heading(&picker).as_deref(), Some("OpenRouter"));
        pressed(&mut picker, &[KeyCode::Up]);
        assert_eq!(named(&picker), Some("Claude Haiku"));

        let (shown, _) = shown_in(&picker, 60, 15);
        assert_eq!(shown.list.height, 6);
        pressed(&mut picker, &[KeyCode::PageDown]);
        assert_eq!(named(&picker), Some("llama3.2"));
        pressed(&mut picker, &[KeyCode::PageDown]);
        assert_eq!(named(&picker), Some("qwen2.5"));
        pressed(&mut picker, &[KeyCode::PageUp]);
        assert_eq!(on_heading(&picker).as_deref(), Some("OpenRouter"));
    }

    /// VIEW-40, MOUSE-46. Rejects: a turn of the wheel that stops on a model of a folded section,
    /// or that counts the folded models against the turns it was asked for.
    #[test]
    fn the_wheel_goes_over_the_models_of_a_folded_section() {
        let mut picker = Picker::new(three_services(), None);
        pressed(&mut picker, &[KeyCode::Down, KeyCode::Down, KeyCode::Left]);
        let (shown, _) = shown_in(&picker, 80, 24);
        let (now, mut last) = (std::time::Instant::now(), None);
        let mut turn = |picker: &mut Picker, kind, wheel| {
            let outcome = handle_mouse(picker, shown, event(kind, 0, 0), &mut last, now, wheel);
            assert_eq!(outcome, Outcome::Continue, "{kind:?}");
            named(picker).map(str::to_string)
        };
        assert_eq!(
            turn(&mut picker, MouseEventKind::ScrollUp, 1).as_deref(),
            Some("alpha-two")
        );
        assert_eq!(
            turn(&mut picker, MouseEventKind::ScrollDown, 1).as_deref(),
            Some("gamma-one")
        );
        assert_eq!(
            turn(&mut picker, MouseEventKind::ScrollDown, 9).as_deref(),
            Some("gamma-two")
        );
    }

    /// VIEW-40, MOUSE-15. Rejects: a press read against the models in the roster rather than the
    /// rows drawn, which names the model a folded section took the place of, and a press on the
    /// heading of a folded section that opens it, takes a model or moves the cursor.
    #[test]
    fn a_press_finds_its_model_among_rows_a_fold_has_left_out() {
        let mut picker = Picker::new(three_services(), None);
        pressed(&mut picker, &[KeyCode::Down, KeyCode::Down, KeyCode::Left]);
        let (shown, screen) = shown_in(&picker, 80, 24);
        let (now, mut last) = (std::time::Instant::now(), None);

        let (row, column) = row_of(&screen, "gamma-two");
        let outcome = handle_mouse(&mut picker, shown, press(row, column), &mut last, now, 3);
        assert_eq!(outcome, Outcome::Continue);
        assert_eq!(named(&picker), Some("gamma-two"));
        let outcome = handle_mouse(&mut picker, shown, press(row, column), &mut last, now, 3);
        assert_eq!(outcome, Outcome::Select);

        let (row, column) = row_of(&screen, "▸ Beta");
        let mut last = None;
        let outcome = handle_mouse(&mut picker, shown, press(row, column), &mut last, now, 3);
        assert_eq!(outcome, Outcome::Continue);
        assert_eq!(
            named(&picker),
            Some("gamma-two"),
            "the heading moved the cursor"
        );
        assert!(
            !rendered_at(&picker, 80, 24).contains("beta-one"),
            "the heading opened the section"
        );
    }

    /// VIEW-40. Rejects: a key line longer than the widest panel, which the terminal cuts off, so
    /// the last words, the one that says how to leave, are the ones that are lost. Also rejects the
    /// same for the scope line, whose Tab half is the only place the second scope is named.
    #[test]
    fn the_key_line_is_drawn_whole_in_the_widest_panel() {
        let keys = t!(model_picker_keys).to_string();
        for scope in [Scope::EverySession, Scope::ThisSession] {
            let picker = Picker::new(offered(), None).starting_in(scope);
            let output = rendered_at(&picker, 120, 24);
            assert!(output.contains(&keys), "{keys} was cut: {output}");
            let scope_line = scope_keys(scope);
            assert!(
                output.contains(&scope_line),
                "{scope_line} was cut in {scope:?}: {output}"
            );
        }
    }

    /// The row of `screen` that holds `text`, with the panel's own border cells around it.
    fn row_holding(screen: &[String], text: &str) -> usize {
        screen
            .iter()
            .position(|row| row.contains(text))
            .unwrap_or_else(|| panic!("{text:?} is not drawn: {screen:#?}"))
    }

    /// The scope a picker is in is told on the top border of its panel and on the first footer row,
    /// and the second footer row says nothing of it.
    fn assert_scope_is_drawn(screen: &[String], title: &str, footer: &str, absent: [&str; 2]) {
        let top = row_holding(screen, title);
        assert!(
            screen[top].contains('╭'),
            "the title is not on the border: {screen:#?}"
        );
        let at = row_holding(screen, footer);
        assert!(at > top, "the footer is not under the title: {screen:#?}");
        let keys = row_holding(screen, t!(model_picker_keys));
        assert_eq!(
            keys,
            at + 1,
            "the keys are not under the scope: {screen:#?}"
        );
        for other in absent {
            assert!(
                screen.iter().all(|row| !row.contains(other)),
                "{other:?} is drawn: {screen:#?}"
            );
        }
    }

    /// R9, R10, R11, R15, R16. Rejects: a footer that does not say Enter records the pick for every
    /// session, one that names no Tab target, a scope drawn nowhere but the footer, and a title
    /// that is the same words in both scopes.
    #[test]
    fn a_picker_opened_by_bare_model_draws_the_every_session_scope_in_title_and_footer() {
        let picker = Picker::new(offered(), None);
        let screen = screen_at(&picker, 80, 24);
        assert_scope_is_drawn(
            &screen,
            t!(model_picker_heading_every_session),
            t!(model_picker_scope_every_session),
            [
                t!(model_picker_heading_this_session),
                t!(model_picker_scope_this_session),
            ],
        );
        let footer = &screen[row_holding(&screen, t!(model_picker_scope_every_session))];
        assert!(footer.contains("Enter: every session"), "{footer}");
        assert!(footer.contains("Tab: this project"), "{footer}");
    }

    /// R12, R13, R14, R15, R16. Rejects: a picker opened in the session-only scope that still draws
    /// the every-session words, a Tab hint that names the scope already in force, and a title that
    /// does not change with the scope.
    #[test]
    fn a_picker_opened_by_model_session_draws_the_this_session_scope_in_title_and_footer() {
        let picker = Picker::new(offered(), None).starting_in(Scope::ThisSession);
        assert_eq!(picker.scope(), Scope::ThisSession);
        let screen = screen_at(&picker, 80, 24);
        assert_scope_is_drawn(
            &screen,
            t!(model_picker_heading_this_session),
            t!(model_picker_scope_this_session),
            [
                t!(model_picker_heading_every_session),
                t!(model_picker_scope_every_session),
            ],
        );
        let footer = &screen[row_holding(&screen, t!(model_picker_scope_this_session))];
        assert!(footer.contains("Enter: this session only"), "{footer}");
        assert!(footer.contains("Tab: every session"), "{footer}");
    }

    /// R11, R19. Rejects: a draw that reads the scope the picker was opened with and not the one
    /// Tab left it in, so the footer says what Enter no longer does.
    #[test]
    fn tab_changes_what_the_title_and_footer_say_in_both_directions() {
        let mut picker = Picker::new(offered(), None);
        pressed(&mut picker, &[KeyCode::Tab]);
        let output = rendered_at(&picker, 80, 24);
        assert!(
            output.contains(t!(model_picker_heading_this_project)),
            "{output}"
        );
        assert!(
            output.contains(t!(model_picker_scope_this_project)),
            "{output}"
        );
        assert!(
            !output.contains(t!(model_picker_scope_every_session)),
            "{output}"
        );

        pressed(&mut picker, &[KeyCode::Tab]);
        let output = rendered_at(&picker, 80, 24);
        assert!(
            output.contains(t!(model_picker_heading_this_session)),
            "{output}"
        );
        assert!(
            output.contains(t!(model_picker_scope_this_session)),
            "{output}"
        );

        pressed(&mut picker, &[KeyCode::Tab]);
        let output = rendered_at(&picker, 80, 24);
        assert!(
            output.contains(t!(model_picker_heading_every_session)),
            "{output}"
        );
        assert!(
            output.contains(t!(model_picker_scope_every_session)),
            "{output}"
        );
        assert!(
            !output.contains(t!(model_picker_scope_this_session)),
            "{output}"
        );
    }

    /// Rejects: a scope line wider than a 60 column terminal's panel, which cuts the Tab half
    /// off and leaves a picker that never says how to leave the scope it is in.
    #[test]
    fn the_scope_line_is_drawn_whole_at_sixty_columns() {
        for scope in [Scope::EverySession, Scope::ThisSession] {
            let picker = Picker::new(offered(), None).starting_in(scope);
            let output = rendered_at(&picker, 60, 20);
            let line = scope_keys(scope);
            assert!(
                output.contains(&line),
                "{line} was cut in {scope:?}: {output}"
            );
        }
    }

    /// The Enter half and the Tab half of the scope line, as the catalog words them.
    fn halves_of(scope: Scope) -> Vec<String> {
        scope_keys(scope)
            .split('·')
            .map(|half| half.trim().to_string())
            .collect()
    }

    /// R8 (narrow terminals). At 40 columns the scope line is wider than the panel, so it is drawn on
    /// a second row instead of being cut after "Tab: thi". Rejects: a scope line left on one row,
    /// which the terminal cuts so the Tab half is lost, a wrapped line that drops a half, and a
    /// panel not made a row taller for it, which hides the last model behind the footer.
    #[test]
    fn the_scope_line_wraps_whole_at_forty_columns() {
        for scope in [Scope::EverySession, Scope::ThisSession] {
            let picker = Picker::new(offered(), None).starting_in(scope);
            let screen = screen_at(&picker, 40, 24);
            let halves = halves_of(scope);
            assert_eq!(halves.len(), 2, "{halves:?}");
            let enter = row_holding(&screen, &halves[0]);
            let tab = row_holding(&screen, &halves[1]);
            assert!(enter < tab, "the halves are not on two rows: {screen:#?}");
            let keys = row_holding(&screen, "PgUp PgDn");
            assert_eq!(
                keys,
                tab + 1,
                "the keys are not under the scope: {screen:#?}"
            );
            for name in ["Claude Haiku", "Claude 4 Sonnet", "Llama 3 8B"] {
                row_holding(&screen, name);
            }
        }
    }

    /// R8. At 60 columns the whole scope line fits one row and is not wrapped: both halves are on
    /// the one row, directly above the keys. Rejects: a wrap that is made whether or not the line
    /// fits, which takes a row from the list in every panel.
    #[test]
    fn the_scope_line_stays_on_one_row_at_sixty_columns() {
        for scope in [Scope::EverySession, Scope::ThisSession] {
            let picker = Picker::new(offered(), None).starting_in(scope);
            let screen = screen_at(&picker, 60, 24);
            let halves = halves_of(scope);
            let enter = row_holding(&screen, &halves[0]);
            assert_eq!(enter, row_holding(&screen, &halves[1]), "{screen:#?}");
            assert_eq!(enter + 1, row_holding(&screen, "PgUp PgDn"), "{screen:#?}");
        }
    }

    /// Rejects: a panel one row too short for the second footer row, which leaves the list the row
    /// the keys are drawn over, so the last model is hidden behind the footer on a tall terminal.
    #[test]
    fn the_second_footer_row_takes_no_row_from_a_list_that_fits() {
        let picker = Picker::new(offered(), None);
        let screen = screen_at(&picker, 80, 24);
        for name in ["Claude Haiku", "Claude 4 Sonnet", "Llama 3 8B"] {
            row_holding(&screen, name);
        }
    }

    #[test]
    fn image_picker_renders_image_specific_heading_and_updates_on_tab() {
        let mut picker = Picker::new(offered(), None).for_image_models();
        let before = rendered_at(&picker, 80, 20);
        assert!(
            before.contains(t!(image_model_picker_heading_every_session)),
            "expected image every-session heading before Tab, got:\n{before}"
        );
        assert!(
            !before.contains(t!(model_picker_heading_every_session)),
            "image picker must not render the ordinary model heading:\n{before}"
        );

        let outcome = handle_key(&mut picker, KeyCode::Tab, KeyModifiers::NONE);
        assert_eq!(outcome, Outcome::Continue);
        let after = rendered_at(&picker, 80, 20);
        assert!(
            after.contains(t!(image_model_picker_heading_this_session)),
            "expected image this-session heading after Tab, got:\n{after}"
        );
        assert!(
            !after.contains(t!(image_model_picker_heading_every_session)),
            "stale every-session heading remained after Tab:\n{after}"
        );
        assert!(
            !after.contains(t!(model_picker_heading_this_session)),
            "image picker must not render the ordinary this-session heading:\n{after}"
        );
    }

    /// `/image-model` has no project scope, so Tab and Shift-Tab take its picker between every
    /// session and this session only and never rest in the project scope, and its first footer line
    /// names the session as the one Tab goes to.
    ///
    /// Rejects: a Tab that stops the image picker in the project scope, where its pick would be
    /// kept for this session only under a heading that says so, and a footer that offers a project.
    #[test]
    fn the_image_picker_skips_the_project_scope_on_tab_and_shift_tab() {
        let mut picker = Picker::new(offered(), None).for_image_models();
        assert_eq!(picker.scope(), Scope::EverySession);
        let footer = rendered_at(&picker, 80, 20);
        assert!(
            footer.contains(t!(image_model_picker_scope_every_session)),
            "the footer did not name the session as Tab's target:\n{footer}"
        );
        assert!(
            !footer.contains(t!(model_picker_scope_every_session)),
            "the footer offered a project:\n{footer}"
        );

        for expected in [Scope::ThisSession, Scope::EverySession, Scope::ThisSession] {
            handle_key(&mut picker, KeyCode::Tab, KeyModifiers::NONE);
            assert_eq!(picker.scope(), expected, "Tab");
        }
        for expected in [Scope::EverySession, Scope::ThisSession] {
            handle_key(&mut picker, KeyCode::BackTab, KeyModifiers::SHIFT);
            assert_eq!(picker.scope(), expected, "Shift-Tab");
        }

        let mut ordinary = Picker::new(offered(), None);
        handle_key(&mut ordinary, KeyCode::Tab, KeyModifiers::NONE);
        assert_eq!(ordinary.scope(), Scope::ThisProject);
    }
}
