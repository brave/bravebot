//! The pickers that `/model`, `/config`, `/theme`, `/effort`, `/sandbox` and `/sidebar` open, held as state of the session.
//!
//! `/model` is always a mode of the session. The others are loops of their own at rest: each draws,
//! reads a key and returns what was picked. A turn cannot wait inside such a loop, because the same
//! thread draws the turn and puts the worker's questions on the screen. So while a turn runs they
//! are modes of the session too: the key handler gives them every key, the frame draws them over
//! everything else, and the loop that runs the turn goes on as before. A question the worker asks
//! takes the screen for as long as it is open, and the picker is there again when it is answered.
//!
//! The model picker opens before its rows are known and takes them when the endpoints have
//! answered, so typing `/model` draws at once.
//!
//! The rows, the cursor and the keys are the ones each picker module defines. What this adds is
//! only where the state lives.
//!
//! Nothing labelled is involved. The rows are fixed strings or names a person picks from, and the
//! pick is the person's own keystroke.

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyModifiers};

use crate::list_picker::{self, Outcome};
use crate::theme::Theme;
use bravebot_aichat::models::Model;

use crate::{
    config_prompt, effort_prompt, model_prompt, sandbox_prompt, sidebar_prompt, theme_prompt,
};

/// A picker that is open.
#[derive(Debug)]
pub enum Picking {
    /// `/model`, with the roster the endpoints offered when it was typed.
    Model(model_prompt::Picker),
    /// `/image-model`, filtered to image-capable API-key models.
    ImageModel(model_prompt::Picker),
    /// `/theme` alone. The theme under the cursor is in force while the picker is open.
    Theme(theme_prompt::Picker),
    /// `/effort` or `/effort session`, open in the scope the person typed.
    Effort(effort_prompt::Picker),
    /// `/config`.
    Editing(config_prompt::Picker),
    /// `/sandbox` alone, the modes `run` may be held to, open on the one in force.
    Sandbox(sandbox_prompt::Picker),
    /// `/sidebar`, a checklist of the sections of the info panel (PANEL-17).
    Sidebar(sidebar_prompt::Picker),
}

/// What a person picked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Picked {
    /// The row, and how long the pick lasts.
    Model(Model, model_prompt::Scope),
    /// The image-generation model, and how long the pick lasts.
    ImageModel(Model, model_prompt::Scope),
    Theme(Theme),
    /// The row, and how long the pick lasts.
    Effort(effort_prompt::Row, model_prompt::Scope),
    Editing(config_prompt::Row),
    /// The mode, which is carried out as `/sandbox <mode>` is.
    Sandbox(sandbox_prompt::Row),
}

/// What a key press did to an open picker.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Continue,
    /// Left with what was in force alone.
    Cancelled,
    Picked(Picked),
    /// A section of the info panel was turned on or off, and these are the sections turned off now.
    /// The picker stays open.
    Changed(crate::panel::Sections),
}

impl Picking {
    pub fn press(&mut self, code: KeyCode, modifiers: KeyModifiers) -> Step {
        match self {
            Picking::Model(picker) => {
                let outcome = match model_prompt::handle_key(picker, code, modifiers) {
                    model_prompt::Outcome::Continue => Outcome::Continue,
                    model_prompt::Outcome::Cancel => Outcome::Cancel,
                    model_prompt::Outcome::Select => Outcome::Select,
                };
                let scope = picker.scope();
                step(outcome, picker.chosen().cloned(), |model| {
                    Picked::Model(model, scope)
                })
            }
            Picking::ImageModel(picker) => {
                let outcome = match model_prompt::handle_key(picker, code, modifiers) {
                    model_prompt::Outcome::Continue => Outcome::Continue,
                    model_prompt::Outcome::Cancel => Outcome::Cancel,
                    model_prompt::Outcome::Select => Outcome::Select,
                };
                let scope = picker.scope();
                step(outcome, picker.chosen().cloned(), |model| {
                    Picked::ImageModel(model, scope)
                })
            }
            Picking::Theme(picker) => {
                let outcome = theme_prompt::press(picker, code, modifiers);
                step(outcome, picker.chosen().cloned(), Picked::Theme)
            }
            Picking::Effort(picker) => {
                let outcome = list_picker::handle_key(picker, code, modifiers);
                let scope = picker.scope().unwrap_or_default();
                step(outcome, picker.chosen().copied(), |row| {
                    Picked::Effort(row, scope)
                })
            }
            Picking::Editing(picker) => {
                let outcome = list_picker::handle_key(picker, code, modifiers);
                step(outcome, picker.chosen().copied(), Picked::Editing)
            }
            Picking::Sandbox(picker) => {
                let outcome = list_picker::handle_key(picker, code, modifiers);
                step(outcome, picker.chosen().copied(), Picked::Sandbox)
            }
            Picking::Sidebar(picker) => {
                sidebar_step(sidebar_prompt::press(picker, code, modifiers))
            }
        }
    }

    /// Where [`Picking::draw`] draws the panel in a frame of `frame`.
    pub fn popup(&self, frame: ratatui::layout::Rect) -> crate::state::Popup {
        let listed = |placed: list_picker::Placed| crate::state::Popup {
            panel: crate::state::Panel::Picker,
            area: placed.area,
            list: Some(placed.list),
        };
        match self {
            Picking::Model(picker) | Picking::ImageModel(picker) => {
                listed(model_prompt::placed(frame, picker))
            }
            Picking::Theme(picker) => listed(theme_prompt::placed(frame, picker)),
            Picking::Effort(picker) => listed(effort_prompt::placed(frame, picker)),
            Picking::Editing(picker) => listed(config_prompt::placed(frame, picker)),
            Picking::Sandbox(picker) => listed(sandbox_prompt::placed(frame, picker)),
            Picking::Sidebar(picker) => listed(sidebar_prompt::placed(frame, picker)),
        }
    }

    /// Give a mouse event to the picker, as it was drawn at `popup` (MOUSE-15, MOUSE-46, MOUSE-47).
    pub fn pointer(
        &mut self,
        popup: &crate::state::Popup,
        mouse: ratatui::crossterm::event::MouseEvent,
        last: &mut Option<crate::select::Click>,
        now: std::time::Instant,
        wheel: u16,
    ) -> Step {
        let placed = list_picker::Placed {
            area: popup.area,
            list: popup.list.unwrap_or_default(),
        };
        match self {
            Picking::Model(picker) => {
                let outcome =
                    match model_prompt::handle_mouse(picker, placed, mouse, last, now, wheel) {
                        model_prompt::Outcome::Continue => Outcome::Continue,
                        model_prompt::Outcome::Cancel => Outcome::Cancel,
                        model_prompt::Outcome::Select => Outcome::Select,
                    };
                let scope = picker.scope();
                step(outcome, picker.chosen().cloned(), |model| {
                    Picked::Model(model, scope)
                })
            }
            Picking::ImageModel(picker) => {
                let outcome =
                    match model_prompt::handle_mouse(picker, placed, mouse, last, now, wheel) {
                        model_prompt::Outcome::Continue => Outcome::Continue,
                        model_prompt::Outcome::Cancel => Outcome::Cancel,
                        model_prompt::Outcome::Select => Outcome::Select,
                    };
                let scope = picker.scope();
                step(outcome, picker.chosen().cloned(), |model| {
                    Picked::ImageModel(model, scope)
                })
            }
            Picking::Theme(picker) => {
                let outcome = theme_prompt::click(picker, placed, mouse, last, now, wheel);
                step(outcome, picker.chosen().cloned(), Picked::Theme)
            }
            Picking::Effort(picker) => {
                let outcome = list_picker::handle_mouse(picker, placed, mouse, last, now, wheel);
                let scope = picker.scope().unwrap_or_default();
                step(outcome, picker.chosen().copied(), |row| {
                    Picked::Effort(row, scope)
                })
            }
            Picking::Editing(picker) => {
                let outcome = list_picker::handle_mouse(picker, placed, mouse, last, now, wheel);
                step(outcome, picker.chosen().copied(), Picked::Editing)
            }
            Picking::Sandbox(picker) => {
                let outcome = list_picker::handle_mouse(picker, placed, mouse, last, now, wheel);
                step(outcome, picker.chosen().copied(), Picked::Sandbox)
            }
            Picking::Sidebar(picker) => sidebar_step(sidebar_prompt::click(
                picker, placed, mouse, last, now, wheel,
            )),
        }
    }

    /// Draw the panel over whatever is already in the frame.
    pub fn draw(&self, frame: &mut Frame) {
        match self {
            Picking::Model(picker) | Picking::ImageModel(picker) => {
                model_prompt::draw(frame, picker)
            }
            Picking::Theme(picker) => theme_prompt::draw(frame, picker),
            Picking::Effort(picker) => effort_prompt::draw(frame, picker),
            Picking::Editing(picker) => config_prompt::draw(frame, picker),
            Picking::Sandbox(picker) => sandbox_prompt::draw(frame, picker),
            Picking::Sidebar(picker) => sidebar_prompt::draw(frame, picker),
        }
    }
}

/// What a key did, given the row under the cursor. A row taken with nothing under the cursor leaves
/// the picker as a cancel does.
fn step<R>(outcome: Outcome, chosen: Option<R>, picked: impl FnOnce(R) -> Picked) -> Step {
    match outcome {
        Outcome::Continue => Step::Continue,
        Outcome::Cancel => Step::Cancelled,
        Outcome::Select => chosen.map_or(Step::Cancelled, |row| Step::Picked(picked(row))),
    }
}

fn sidebar_step(outcome: sidebar_prompt::Outcome) -> Step {
    match outcome {
        sidebar_prompt::Outcome::Continue => Step::Continue,
        sidebar_prompt::Outcome::Close => Step::Cancelled,
        sidebar_prompt::Outcome::Changed(sections) => Step::Changed(sections),
    }
}
