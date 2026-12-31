//! Putting the planner's question to the user, in the terminal.
//!
//! The same discipline as [`crate::confirm`], for the same reason: the turn is blocked waiting,
//! so an unreadable terminal, a lost event stream, or a key nobody defined must resolve to a
//! definite answer rather than to a hang. Here that answer is [`Answer::Declined`], which the
//! kernel turns into words the planner can act on.
//!
//! Reached through [`crate::confirm::TerminalConfirmer`], which is the terminal's whole side of
//! the human channel: it draws a diff for a write and this picker for a question.
//!
//! Declining is always one keypress away. A question the user does not want is a question they
//! can dismiss, and a picker with no exit would make the model able to stall the session.
//!
//! A person who has walked away is not declining, and the picker is told how long to wait for them
//! (ASK-9). Past that, every question still open is closed as [`Answer::TimedOut`], which the planner
//! reads as no answer from somebody who may be away.

use bravebot_core::ask::{Answer, Asking, LeftEmpty, Prompt, Row};
use bravebot_i18n::t;
use ratatui::Terminal;
use ratatui::backend::Backend;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyModifiers};
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};
use std::io;
use std::time::{Duration, Instant};

use crate::input;
use crate::state::Session;
use crate::theme;

/// Longest answer the user can type.
///
/// Generous for a sentence and far short of anything that would take the field off screen. The
/// answer is one line, not a document: a long explanation belongs in the next prompt.
const MAX_TYPED: usize = 500;

/// Columns the marker occupies, and so the indent a detail line sits at to align under its label.
const MARKER_WIDTH: usize = 4;

/// What the row offering the free-text field says.
///
/// An entry in the list rather than only a key, because an affordance nobody can see is one most
/// people never find, and answering in your own words is the way out of a set of options that
/// does not contain the answer.
fn own_words() -> &'static str {
    t!(ask_own_words)
}

/// How many rows of the box a line takes once the paragraph has wrapped it.
///
/// Through the wrapping that will draw it, so the budget and the drawing agree. They did not:
/// the budget counted lines, and a question sentence or an option label that wrapped cost the
/// box a row nothing had reserved, which the paragraph then clipped in silence.
fn drawn_rows(line: &Line<'_>, inside: u16) -> usize {
    crate::render::rows_of(line, inside) as usize
}

/// The free-text field as it is drawn: the prompt, what has been typed, and the caret.
///
/// One place, so what the budget measures is what the box draws. They were two, and the budget's
/// copy was the constant 2 whatever had been typed.
fn typed_line(text: &str) -> Vec<Span<'static>> {
    vec![
        Span::styled(
            "  > ",
            Style::default()
                .fg(theme::brand_primary())
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(text.to_string()),
        Span::styled("▏", Style::default().fg(theme::brand_primary())),
    ]
}

/// A server's default the person has not touched, as the field draws it: every word of it behind the
/// margin that marks what the planner was not allowed to read (PROMPT-3), on every row it wraps
/// onto, and the caret, which is this program's, after the last of them.
fn prefilled_rows(text: &str, width: usize) -> Vec<Line<'static>> {
    let margin = Span::styled(
        format!("  {} ", crate::render::QUARANTINE_BAR),
        Style::default().fg(theme::running()),
    );
    let mut rows = crate::render::marked_rows(&margin, &[Span::raw(text.to_string())], width);
    if let Some(last) = rows.last_mut() {
        last.spans.push(Span::styled(
            "▏",
            Style::default().fg(theme::brand_primary()),
        ));
    }
    rows
}

/// A row of the list as it will be drawn: the marker's four columns, then the text.
///
/// Every marker is [`MARKER_WIDTH`] columns and ends on a space, and a detail sits at the same
/// indent, so this wraps where the row it stands for will wrap.
fn indented(text: &str) -> Line<'_> {
    Line::from(vec![Span::raw(" ".repeat(MARKER_WIDTH)), Span::raw(text)])
}

/// Fewest rows a question cut to fit the box keeps, the row saying how much is hidden among them.
///
/// Enough to read a line or two and page on. Fewer than this and the options are what gives way,
/// and they scroll.
const QUESTION_ROWS: usize = 3;

/// Most rows the free-text field is drawn in. A longer text shows its last rows.
const FIELD_ROWS: usize = 8;

/// The key the hints name for scrolling the question. PgUp is named on the row saying how much of
/// the question is hidden, since both in the hints would wrap them on a terminal of 72 columns.
const SCROLL_KEYS: &str = "PgDn";

/// How the rows of the box are shared between the question and the options.
struct Fit {
    /// Rows the question is drawn in, the row saying it is cut among them where it is.
    question: usize,
    /// Whether the question is taller than its rows and scrolls.
    cut: bool,
    /// Rows left for the options, as [`Picker::fitting`] counts them.
    budget: usize,
}

/// The question as it is drawn: a line of the box for each line it was written in, each styled as
/// markdown, the way the transcript styles a reply.
///
/// A question of one line is bold, as every question was. One of several lines is a plan or a
/// document, and drawn bold whole it would hide its own headings and emphasis.
///
/// Styling only, and narrower than the transcript's ([`question_line`]): every character is drawn
/// in the order it was written except the heading, emphasis and code markers at the edge of a run
/// of characters with no blank in it. A fenced block, its fences among it, is drawn as written,
/// since what is inside one is code and a `*` there is not emphasis.
fn question_lines(question: &str) -> Vec<Line<'static>> {
    let source: Vec<&str> = question.lines().collect();
    let base = if source.len() > 1 {
        Style::default()
    } else {
        Style::default().add_modifier(Modifier::BOLD)
    };
    let fenced = crate::markdown::fences(&source);
    let in_a_block = |at: usize| {
        fenced
            .iter()
            .any(|block| (block.open..block.end(source.len())).contains(&at))
    };
    let mut lines: Vec<Line<'static>> = source
        .iter()
        .enumerate()
        .map(|(at, line)| {
            if in_a_block(at) {
                Line::from(Span::styled(line.to_string(), base))
            } else {
                Line::from(question_line(line, base))
            }
        })
        .collect();
    if lines.is_empty() {
        lines.push(Line::raw(""));
    }
    lines
}

/// Whether a run of a question with no blank in it holds an emphasis or code marker inside it, and
/// so is drawn as written.
///
/// Inside means past the brackets, quotation marks and markers that open the run and before the
/// punctuation and markers that close it. A link's target, an address and a path can hold `_`, `*`
/// or a backtick there, and styling them would drop characters of the place the person is reading,
/// as `https://example.test/_v2_/guide` drawn as `https://example.test/v2/guide`. A run that is one
/// code span whole is styled, since the matcher keeps what is inside one as written.
fn as_written(run: &str) -> bool {
    let opening = |c: char| matches!(c, '(' | '[' | '{' | '"' | '\'' | '<');
    let closing = |c: char| {
        matches!(
            c,
            '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '"' | '\'' | '>'
        )
    };
    let marker = |c: char| matches!(c, '*' | '_' | '`');
    let quoted = run.trim_start_matches(opening).trim_end_matches(closing);
    let one_code_span = quoted
        .strip_prefix('`')
        .and_then(|inner| inner.strip_suffix('`'))
        .is_some_and(|inner| !inner.is_empty() && !inner.contains('`'));
    let inside = run
        .trim_start_matches(|c| opening(c) || marker(c))
        .trim_end_matches(|c| closing(c) || marker(c));
    !one_code_span && inside.contains(marker)
}

/// One line of a question outside a fenced block, styled as markdown except for each run
/// [`as_written`] keeps as it is.
///
/// The stretches between those runs go to [`crate::markdown::spans_with`] marking nothing, since
/// nothing scans the cells of the box. A run drawn as written splits the line, so emphasis that
/// opens before one and closes after it is drawn with its markers, which shows more of the question
/// and never less. A heading is bold whole, as the matcher draws one.
#[expect(
    clippy::string_slice,
    reason = "every index is the line's length, or comes from trim_start or find(char::is_whitespace), so it is a char boundary"
)]
fn question_line(line: &str, base: Style) -> Vec<Span<'static>> {
    let marks = crate::text_links::Marks::default();
    let rest = if crate::markdown::heading(line).is_some() {
        base.add_modifier(Modifier::BOLD)
    } else {
        base
    };
    let mut out = Vec::new();
    // Where the stretch not yet drawn begins. Only the first one can begin with the heading's
    // hashes, so only the first is given the line's own style and the rest are given `rest`.
    let mut from = 0;
    let mut at = 0;
    while at < line.len() {
        at = line.len() - line[at..].trim_start().len();
        let end = line[at..]
            .find(char::is_whitespace)
            .map_or(line.len(), |offset| at + offset);
        if at < end && as_written(&line[at..end]) {
            if from < at {
                let style = if from == 0 { base } else { rest };
                out.extend(crate::markdown::spans_with(&line[from..at], style, marks));
            }
            out.push(Span::styled(line[at..end].to_string(), rest));
            from = end;
        }
        at = end;
    }
    if from < line.len() {
        let style = if from == 0 { base } else { rest };
        out.extend(crate::markdown::spans_with(&line[from..], style, marks));
    }
    out
}

/// Widest a tag is drawn, in characters.
///
/// Capped here rather than in the kernel because it is a fact about the box, not about the
/// question: what the tag says is the model's, how much of it fits is the terminal's. A tag that
/// ran on would push the question it labels off the line and cost the person the sentence they
/// have to answer.
const CHIP_WIDTH: usize = 12;

/// Put a series of questions and wait for the answers.
///
/// Standalone because a turn running on a worker thread cannot hold the terminal: the main
/// thread calls this on its behalf.
///
/// Returns no answers wherever it cannot ask, which the kernel reads as a decline for every
/// question. Saying nothing is the one reply that cannot be wrong about how many questions there
/// were.
pub fn ask<B: Backend>(terminal: &mut Terminal<B>, asking: &Asking) -> Vec<Answer> {
    ask_within(terminal, asking, None)
}

/// [`ask`] for the planner's questions, closing them without an answer once `idle` passes with no
/// key pressed (ASK-9).
///
/// `None` waits for as long as it takes, which is [`ask`]. The time is the person's own setting and
/// the clock is the only thing it is compared with, so nothing a question or an answer says
/// reaches the decision. Any key restarts it, and a series that is answered a question at a time
/// gets the whole time again for each.
pub fn ask_within<B: Backend>(
    terminal: &mut Terminal<B>,
    asking: &Asking,
    idle: Option<Duration>,
) -> Vec<Answer> {
    ask_titled(terminal, asking, None, idle)
}

/// [`ask`] for a question the driver puts and not the planner, so the box is not called "the agent
/// is asking".
///
/// A person who sees that title takes the question for a request from the model, which is what
/// they are taught to read with suspicion. `title` is a sentence from this program's own catalog.
pub fn ask_as<B: Backend>(terminal: &mut Terminal<B>, asking: &Asking, title: &str) -> Vec<Answer> {
    ask_titled(terminal, asking, Some(title), None)
}

fn ask_titled<B: Backend>(
    terminal: &mut Terminal<B>,
    asking: &Asking,
    title: Option<&str>,
    idle: Option<Duration>,
) -> Vec<Answer> {
    if asking.prompts.is_empty() {
        return Vec::new();
    }
    let mut picker = Picker::new(asking);
    picker.named = title.map(str::to_string);
    converse(terminal, &mut picker, idle, &mut Keyboard)
}

/// Where the picker's events and its clock come from, so a test can say what arrives when.
trait Events {
    fn now(&mut self) -> Instant;

    /// The next event, or `None` once `within` has passed with none. A `within` of `None` waits for
    /// one however long that is.
    fn next(&mut self, within: Option<Duration>) -> io::Result<Option<Event>>;
}

/// The terminal and the system clock.
struct Keyboard;

impl Events for Keyboard {
    fn now(&mut self) -> Instant {
        Instant::now()
    }

    fn next(&mut self, within: Option<Duration>) -> io::Result<Option<Event>> {
        if let Some(within) = within
            && !input::poll(within)?
        {
            return Ok(None);
        }
        input::read().map(Some)
    }
}

/// Draw the question, take keys, and return the answers once there is nothing left to ask.
///
/// `idle` is how long the person may go without pressing a key before every question still open is
/// closed with [`Answer::TimedOut`] (ASK-9). It is measured from the last key press, or from when
/// the questions were put, and nothing else restarts it: a release, the pointer and a change of
/// size are not somebody answering.
fn converse<B: Backend>(
    terminal: &mut Terminal<B>,
    picker: &mut Picker<'_>,
    idle: Option<Duration>,
    events: &mut impl Events,
) -> Vec<Answer> {
    // A server's form closes on the clock the server is told about, whatever the person's settings
    // say about idling (SERVERS-28).
    let idle = match &picker.asking.server {
        Some(form) => Some(form.closes_after),
        None => idle,
    };
    let mut quiet_since = events.now();
    let mut ignored = false;

    loop {
        // A terminal that cannot show the question cannot collect a considered answer, so
        // decline rather than take a keypress against something nobody saw. Not again for a report
        // of the mouse, which answers nothing and changes nothing drawn (MOUSE-44).
        if !ignored && terminal.draw(|frame| picker.draw(frame)).is_err() {
            return Vec::new();
        }
        ignored = false;

        // Read after drawing, so a draw that took the rest of the time leaves none, and the
        // deadline below is decided on the clock as it is when an event would be taken.
        let left = idle
            .map(|idle| idle.saturating_sub(events.now().saturating_duration_since(quiet_since)));

        // A server's form is closed at its absolute deadline before another event is taken, however
        // much input is still queued, since the server was told when the form ends and a key does not
        // give it more time (SERVERS-28). A person's own question takes a key waiting at the deadline
        // first, below.
        if left == Some(Duration::ZERO) && picker.is_a_servers_form() {
            return picker.time_out();
        }

        let key = match events.next(left) {
            Ok(Some(taken)) => match input::key_of(&taken) {
                // Presses only. The interface asks the terminal for disambiguated keys, which
                // reports releases too, and a release taken for a press answers the next question
                // with the key that answered this one.
                Some(key) if key.kind == event::KeyEventKind::Press => {
                    (key.code, key.modifiers.contains(KeyModifiers::CONTROL))
                }
                _ => {
                    ignored = matches!(taken, Event::Mouse(_));
                    continue;
                }
            },
            // Nothing arrived in the time left. With none left, the person was not there: a key
            // pressed before the time was up is still waiting when this loop was late, and a wait
            // of no length takes it first.
            Ok(None) if left == Some(Duration::ZERO) => return picker.time_out(),
            Ok(None) => continue,
            // Losing the event stream must not invent an answer.
            Err(_) => return Vec::new(),
        };
        let (key, control) = key;
        // A server is waiting on its form for as long as it is told, and a key does not give it more
        // time (SERVERS-28), so only a person's own question restarts the clock.
        if !picker.is_a_servers_form() {
            quiet_since = events.now();
        }
        // Ctrl-C leaves a server's form as Esc does: nothing is sent, and the server is told cancel.
        if control && picker.is_a_servers_form() && key == KeyCode::Char('c') {
            return Vec::new();
        }

        match picker.press(key) {
            Step::Waiting => continue,
            Step::Answered(answers) => return answers,
        }
    }
}

/// What a keypress did.
enum Step {
    Waiting,
    Answered(Vec<Answer>),
}

/// Where the person is within the question on screen.
///
/// Its own value so moving to the next question is one assignment. Marks and half-typed text
/// belong to the question they were made against, and carrying either into the next one would
/// put words in the person's mouth.
struct State {
    cursor: usize,
    /// Whether no option is under the cursor yet, so Enter and Space pick none. Set on a form
    /// whose answer takes effect as it is given, as a worker's permission request does
    /// (WORKER-11): the worker lists its options, and an Enter the person typed before the form
    /// was drawn must not pick the first of them.
    unplaced: bool,
    /// Rows of the question drawn so far, counted from its top with none skipped, at the width in
    /// `read_width`.
    read_to: usize,
    read_width: u16,
    /// Whether the last frame came after every row of the question had been drawn, and had room
    /// for each option Enter would pick. A form whose answer takes effect as it is given takes no
    /// pick until it has (WORKER-11).
    whole: bool,
    /// Toggled options, in the order the user picked them, so the planner reads them back in the
    /// order they were chosen rather than in the order the model wrote them.
    chosen: Vec<usize>,
    /// The free-text field, once opened.
    typed: Option<String>,
    /// Whether the field holds a server's default the person has not touched. Its words are the
    /// server's, so while this is true the field is drawn behind the margin (PROMPT-3); the first
    /// key that changes it makes the text the person's own.
    prefilled: bool,
    /// The most the field takes. [`MAX_TYPED`], or the length of the server's default where that is
    /// longer, so a default is never cut to fit and an untouched field sends what the server offered.
    limit: usize,
    /// First option drawn, so a long list scrolls rather than hiding the cursor.
    offset: usize,
    /// First row of the question drawn, so a question taller than its room scrolls rather than
    /// being cut off.
    scrolled: usize,
}

impl State {
    fn starting(prompt: &Prompt, prefill: Option<String>) -> Self {
        let field = prompt.rows.is_empty();
        let limit = prefill
            .as_ref()
            .map_or(MAX_TYPED, |text| MAX_TYPED.max(text.chars().count()));
        Self {
            cursor: 0,
            unplaced: false,
            read_to: 0,
            read_width: 0,
            whole: false,
            chosen: Vec::new(),
            prefilled: field && prefill.as_ref().is_some_and(|text| !text.is_empty()),
            limit,
            // A question with no options can only be answered in the user's own words, so the
            // field opens itself rather than presenting an empty list to navigate. A server's
            // default starts it filled, whole (SERVERS-28).
            typed: field.then(|| prefill.unwrap_or_default()),
            offset: 0,
            scrolled: 0,
        }
    }
}

/// The picker's state between keypresses.
///
/// Separate from the drawing so the key discipline can be tested without a terminal: what a key
/// does is the part that must not drift.
struct Picker<'a> {
    asking: &'a Asking,
    /// Which question is on screen.
    at: usize,
    /// Settled so far, one per question, in the order they were asked.
    answers: Vec<Answer>,
    here: State,
    /// What the box is called when the driver asked and the planner did not.
    named: Option<String>,
    /// The step after the last question of a series, where every answer is listed and nothing has
    /// yet been sent (ASK-11). `at` stays on the last question while this is up.
    reviewing: bool,
    /// Set while a question is reopened from the review, so settling it goes back to the review
    /// rather than on through the questions after it.
    returning: bool,
    /// How many rows of the question the last frame drew, which is how far a page key scrolls it.
    page: usize,
}

impl<'a> Picker<'a> {
    fn new(asking: &'a Asking) -> Self {
        Self {
            asking,
            at: 0,
            answers: Vec::new(),
            here: Self::starting_at(asking, 0),
            named: None,
            reviewing: false,
            returning: false,
            page: 1,
        }
    }

    /// Where question `at` starts before the person has touched it.
    fn starting_at(asking: &Asking, at: usize) -> State {
        let mut state = State::starting(&asking.prompts[at], prefill(asking, at));
        state.unplaced = asking.server.as_ref().is_some_and(|form| !form.confirms);
        state
    }

    /// Whether picking an option of this form answers at once, with no send question after it.
    fn answers_at_once(&self) -> bool {
        self.asking
            .server
            .as_ref()
            .is_some_and(|form| !form.confirms)
    }

    fn prompt(&self) -> &Prompt {
        &self.asking.prompts[self.at]
    }

    /// Whether the form on screen is an MCP server's request for input (SERVERS-28). Set by the
    /// driver, so nothing a server wrote decides it.
    fn is_a_servers_form(&self) -> bool {
        self.asking.server.is_some()
    }

    /// Whether the question on screen is made of the server's words. The question that sends is
    /// this program's own: it asks whether to send or decline what was answered.
    fn server_words(&self) -> bool {
        self.asking
            .server
            .as_ref()
            .is_some_and(|form| !form.asks_to_send(self.at, self.asking.prompts.len()))
    }

    /// Whether the server marked the question on screen as required, from its `required` list.
    fn required(&self) -> bool {
        self.asking
            .server
            .as_ref()
            .is_some_and(|form| form.is_required(self.at))
    }

    /// Where the free-text row sits: one past the last option.
    fn own_words(&self) -> usize {
        self.prompt().rows.len()
    }

    /// The last stop of the cursor. A server's form has no free-text row on a list: what it takes is
    /// one of the options it offered.
    fn last_stop(&self) -> usize {
        match self.is_a_servers_form() {
            true => self.prompt().rows.len().saturating_sub(1),
            false => self.own_words(),
        }
    }

    fn on_own_words(&self) -> bool {
        !self.is_a_servers_form() && self.here.cursor == self.own_words()
    }

    /// Take this question's answer and move on, finishing when there is nothing left to ask.
    ///
    /// [`Asking::ends_at`] decides the series is over, on the number of questions and never on
    /// what any of them was answered with. That is what makes skipping and finishing the same
    /// operation: an answer the person declined is still an answer to the question they were on.
    ///
    /// The end of a series of more than one is the review and not the return (ASK-11): nothing
    /// leaves the picker until the person confirms it there. A question reopened from the review
    /// goes back to it, since the rest of the series is already answered.
    fn settle(&mut self, answer: Answer) -> Step {
        let ends = self.asking.ends_at(self.at);
        match self.answers.get_mut(self.at) {
            Some(earlier) => *earlier = answer,
            None => self.answers.push(answer),
        }
        let several = self.asking.prompts.len() > 1 && !self.is_a_servers_form();
        if several && (ends || self.returning) {
            self.reviewing = true;
            self.returning = false;
            return Step::Waiting;
        }
        if ends {
            return Step::Answered(std::mem::take(&mut self.answers));
        }
        self.reopen(self.at + 1);
        Step::Waiting
    }

    /// Put question `at` on screen, with the mark or the words the person gave it if they have
    /// answered it before. A question not answered yet starts clean.
    fn reopen(&mut self, at: usize) {
        self.at = at;
        self.reviewing = false;
        self.here = Self::starting_at(self.asking, at);
        match self.answers.get(at) {
            Some(Answer::Chosen(picked)) => {
                self.here.cursor = self
                    .prompt()
                    .rows
                    .iter()
                    .position(|row| picked.first() == Some(&row.index))
                    .unwrap_or(0);
                self.here.chosen = picked.clone();
            }
            Some(Answer::Typed(text)) => {
                self.here.cursor = self.own_words();
                // Words that are still the server's default keep the margin they were drawn with.
                self.here.prefilled = self.here.prefilled
                    && prefill(self.asking, at).as_deref() == Some(text.as_str());
                self.here.typed = Some(text.clone());
            }
            // A field the person left empty was declined on purpose, so it reopens empty and not
            // with the server's default, which confirming would send in place of the omission.
            Some(Answer::Declined) if self.here.typed.is_some() => {
                self.here.typed = Some(String::new());
                self.here.prefilled = false;
            }
            _ => {}
        }
    }

    /// Close every question still open, the one on screen among them, because nobody pressed a key
    /// in time.
    ///
    /// What is already settled stays. What is marked or half typed on the question on screen is not
    /// kept: the person never confirmed it, and reporting an unconfirmed mark as their answer is
    /// the invented reply ASK-7 rules out. A question the person went back to keeps the answer it
    /// had, and so do those after it, since each was given: only a question never answered is
    /// closed.
    fn time_out(&mut self) -> Vec<Answer> {
        let mut answers = std::mem::take(&mut self.answers);
        answers.truncate(self.asking.prompts.len());
        self.asking.closed_on_the_clock(answers)
    }

    /// What a key does on the review: send, or go back to a question.
    ///
    /// A digit is the position of the question, as the title counts them, and escape reopens the
    /// last one. Neither declines anything: escape here is the one way out that does not send, and
    /// the answers already given are kept (ASK-11).
    fn press_review(&mut self, key: KeyCode) -> Step {
        let last = self.asking.prompts.len() - 1;
        let target = match key {
            KeyCode::Enter => return Step::Answered(std::mem::take(&mut self.answers)),
            KeyCode::Esc | KeyCode::Left | KeyCode::Char('h') => last,
            KeyCode::Char(digit) => match digit.to_digit(10) {
                Some(nth @ 1..) if nth as usize <= last + 1 => nth as usize - 1,
                _ => return Step::Waiting,
            },
            _ => return Step::Waiting,
        };
        self.returning = true;
        self.reopen(target);
        Step::Waiting
    }

    fn press(&mut self, key: KeyCode) -> Step {
        if self.reviewing {
            return self.press_review(key);
        }
        // A server's form is left whole by Esc: nothing is sent and the server is told `cancel`, as
        // an unfinished form is never a half-filled `accept` (SERVERS-28).
        if self.is_a_servers_form() && key == KeyCode::Esc {
            return Step::Answered(Vec::new());
        }
        // The question scrolls by page whether or not the field is open, since neither the list
        // nor the field takes these keys. The draw holds the offset to the question's last page.
        match key {
            KeyCode::PageDown => {
                self.here.scrolled = self.here.scrolled.saturating_add(self.page);
                return Step::Waiting;
            }
            KeyCode::PageUp => {
                self.here.scrolled = self.here.scrolled.saturating_sub(self.page);
                return Step::Waiting;
            }
            _ => {}
        }
        match &self.here.typed {
            Some(_) => self.press_in_field(key),
            None => match key {
                // The first arrow puts the cursor on the first option. `j` and `k` are letters of
                // text a person may be typing when the form appears, so they wait for it.
                KeyCode::Up | KeyCode::Down if self.here.unplaced => {
                    self.here.unplaced = false;
                    Step::Waiting
                }
                KeyCode::Char(' ' | 'j' | 'k') | KeyCode::Enter if self.here.unplaced => {
                    Step::Waiting
                }
                KeyCode::Enter if self.answers_at_once() && !self.here.whole => Step::Waiting,
                KeyCode::Up | KeyCode::Char('k') => {
                    self.here.cursor = self.here.cursor.saturating_sub(1);
                    Step::Waiting
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    // Past the last option sits the free-text row, so the range is one longer
                    // than the list.
                    self.here.cursor = (self.here.cursor + 1).min(self.last_stop());
                    Step::Waiting
                }
                // Marks in both kinds of question. A key that works on one and silently does
                // nothing on the other reads as broken, and the person presses it again rather
                // than reaching for enter.
                KeyCode::Char(' ') if !self.on_own_words() => {
                    self.toggle(self.here.cursor);
                    Step::Waiting
                }
                // On the free-text row both keys mean the same thing, which is what the row is
                // for: there is nothing there to mark.
                KeyCode::Char(' ') | KeyCode::Char('o') if !self.is_a_servers_form() => {
                    self.here.typed = Some(String::new());
                    Step::Waiting
                }
                KeyCode::Enter if self.on_own_words() => {
                    self.here.typed = Some(String::new());
                    Step::Waiting
                }
                // Confirms what is toggled, or the option under the cursor when nothing is. One
                // rule for both kinds of question, and no state the user cannot get out of.
                KeyCode::Enter => {
                    let picked = if self.here.chosen.is_empty() {
                        self.prompt()
                            .rows
                            .get(self.here.cursor)
                            .map(|row| vec![row.index])
                            .unwrap_or_default()
                    } else {
                        self.here.chosen.clone()
                    };
                    if picked.is_empty() {
                        return Step::Waiting;
                    }
                    self.settle(Answer::Chosen(picked))
                }
                KeyCode::Esc => self.settle(Answer::Declined),
                // A list question the server did not require can be left empty.
                KeyCode::Delete | KeyCode::Backspace if self.server_words() => {
                    match self
                        .asking
                        .server
                        .as_ref()
                        .map(|form| form.settle_empty(self.at))
                    {
                        Some(LeftEmpty::Answered(left)) => self.settle(left),
                        _ => Step::Waiting,
                    }
                }
                // Back to the question before, with what was answered there. What is marked on
                // this one is not carried, as it belongs to this one.
                KeyCode::Left | KeyCode::Char('h') if self.at > 0 => {
                    // Walking back by hand is walking the series again, so what follows is the
                    // next question and not the review.
                    self.returning = false;
                    self.reopen(self.at - 1);
                    Step::Waiting
                }
                _ => Step::Waiting,
            },
        }
    }

    /// A key pressed while the field for the person's own words is open.
    fn press_in_field(&mut self, key: KeyCode) -> Step {
        let limit = self.here.limit;
        let Some(text) = &mut self.here.typed else {
            return Step::Waiting;
        };
        match key {
            KeyCode::Char(c) if text.chars().count() < limit => {
                text.push(c);
                self.here.prefilled = false;
                Step::Waiting
            }
            KeyCode::Backspace => {
                text.pop();
                self.here.prefilled = false;
                Step::Waiting
            }
            KeyCode::Enter => {
                // A server's text is kept as it was entered, whitespace included, and only an
                // empty field is unanswered. A number typed as only spaces is unanswered too, as
                // the protocol reads it. A planner's question keeps its trimmed answer.
                let answer = match self.asking.server {
                    Some(_) => text.clone(),
                    None => text.trim().to_string(),
                };
                let unanswered = match &self.asking.server {
                    Some(form) => form.is_left_empty(self.at, &answer),
                    None => answer.is_empty(),
                };
                if unanswered {
                    // Nothing typed is not an answer. On a server's form the server's list says
                    // whether it is a skipped question or stays open.
                    if let Some(form) = &self.asking.server
                        && let LeftEmpty::Answered(left) = form.settle_empty(self.at)
                    {
                        return self.settle(left);
                    }
                    return Step::Waiting;
                }
                self.settle(Answer::Typed(answer))
            }
            // Back to the list, or out altogether if there was no list to begin with.
            KeyCode::Esc => {
                self.here.typed = None;
                if self.prompt().rows.is_empty() {
                    return self.settle(Answer::Declined);
                }
                Step::Waiting
            }
            _ => Step::Waiting,
        }
    }

    /// Mark or unmark the option under the cursor.
    ///
    /// Where the question takes one answer, marking a second replaces the first: a list that let
    /// two be marked would then have to decide between them, and the person would have said one
    /// thing and been reported as saying another.
    fn toggle(&mut self, cursor: usize) {
        let Some(index) = self.prompt().rows.get(cursor).map(|row| row.index) else {
            return;
        };
        let multiple = self.prompt().multiple;
        match self.here.chosen.iter().position(|i| *i == index) {
            Some(at) => {
                self.here.chosen.remove(at);
            }
            None => {
                if !multiple {
                    self.here.chosen.clear();
                }
                self.here.chosen.push(index);
            }
        }
    }

    /// A server's field as it is drawn: every word the server wrote behind the margin that marks
    /// what the planner was not allowed to read (PROMPT-3), on every row it wraps onto, and the marks
    /// that are this program's, which the server cannot write, below it and outside the margin.
    ///
    /// The title, the message, the description and the default are the server's. Whether the field is
    /// required is read from the server's `required` list and never from what it wrote.
    fn server_lines(&self, width: usize) -> Vec<Line<'static>> {
        let margin = Span::styled(
            format!("  {} ", crate::render::QUARANTINE_BAR),
            Style::default().fg(theme::running()),
        );
        let bold = Style::default().add_modifier(Modifier::BOLD);
        let mut lines = crate::render::marked_rows(
            &margin,
            &[Span::styled(self.prompt().header.clone(), bold)],
            width,
        );
        for line in self.prompt().question.lines() {
            lines.extend(crate::render::marked_rows(
                &margin,
                &[Span::raw(line.to_string())],
                width,
            ));
        }
        let default = self
            .asking
            .server
            .as_ref()
            .and_then(|form| form.default_for(self.at));
        if let Some(default) = default {
            lines.extend(crate::render::marked_rows(
                &margin,
                &[Span::raw(
                    t!(mcp_elicit_default, value = default).to_string(),
                )],
                width,
            ));
        }
        if self.required() {
            lines.push(Line::from(Span::styled(
                format!("  {}", t!(mcp_elicit_required)),
                Style::default()
                    .fg(theme::brand_primary())
                    .add_modifier(Modifier::BOLD),
            )));
        }
        lines
    }

    /// The server's message above the question that sends, for a form with no field to show it
    /// with, behind the margin on every row it wraps onto. Nothing for any other question.
    fn opening_lines(&self, width: usize) -> Vec<Line<'static>> {
        let Some(opening) = self
            .asking
            .server
            .as_ref()
            .and_then(|form| form.opening())
            .filter(|_| !self.server_words())
        else {
            return Vec::new();
        };
        let margin = Span::styled(
            format!("  {} ", crate::render::QUARANTINE_BAR),
            Style::default().fg(theme::running()),
        );
        opening
            .lines()
            .flat_map(|line| {
                crate::render::marked_rows(&margin, &[Span::raw(line.to_string())], width)
            })
            .collect()
    }

    /// The rows the free-text field is drawn in: behind the margin while it holds a server's default
    /// the person has not touched, and as the person's own line once they have typed.
    ///
    /// The field of a server's form takes only [`FIELD_ROWS`] rows. Past that the rows that are drawn
    /// are the last ones, where the caret is and where a key typed lands, under a row of dots that
    /// says the start is out of sight, so a long default cannot push the field's own keys off the
    /// bottom of a small terminal. The whole of a default is still what an Enter sends. The field of
    /// any other question is drawn whole, as it always was.
    fn field_rows(&self, text: &str, width: usize) -> Vec<Line<'static>> {
        let rows = match self.here.prefilled {
            true => prefilled_rows(text, width),
            false => vec![Line::from(typed_line(text))],
        };
        if !self.is_a_servers_form() {
            return rows;
        }
        let inside = u16::try_from(width).unwrap_or(u16::MAX);
        let drawn = |rows: &[Line<'static>]| -> usize {
            rows.iter().map(|row| drawn_rows(row, inside)).sum()
        };
        if drawn(&rows) <= FIELD_ROWS {
            return rows;
        }
        let kept = FIELD_ROWS - 1;
        let more = Line::from(Span::styled(
            "  \u{2026}",
            Style::default().fg(theme::muted()),
        ));
        let mut windowed = vec![more];
        match self.here.prefilled {
            true => windowed.extend(rows[rows.len().saturating_sub(kept)..].iter().cloned()),
            false => {
                let chars: Vec<char> = text.chars().collect();
                let mut take = chars
                    .len()
                    .min(kept.saturating_mul(width.saturating_sub(4).max(1)));
                let tail = |take: usize| {
                    let from: String = chars[chars.len() - take..].iter().collect();
                    Line::from(typed_line(&from))
                };
                while take > 1 && drawn_rows(&tail(take), inside) > kept {
                    take -= 1;
                }
                windowed.push(tail(take));
            }
        }
        windowed
    }

    fn is_chosen(&self, row: &Row) -> bool {
        self.here.chosen.contains(&row.index)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one box laid out in one pass, each part sized from the ones before it"
    )]
    fn draw(&mut self, frame: &mut ratatui::Frame) {
        if self.reviewing {
            return self.draw_review(frame);
        }
        let screen = frame.area();
        let mut area = centred(screen);
        let inside = area.width.saturating_sub(2).max(1);

        let chip = match self.is_a_servers_form() {
            // A server's title is one of its words and is drawn behind the margin with the rest, and
            // the last question's header is this program's own sentence, which the box title holds.
            true => None,
            false => chip(&self.prompt().header).map(Line::from),
        };
        let chip_rows = chip.as_ref().map_or(0, |chip| drawn_rows(chip, inside));
        let asked = match self.server_words() {
            true => self.server_lines(usize::from(inside)),
            false => {
                let mut lines = self.opening_lines(usize::from(inside));
                lines.extend(question_lines(&self.prompt().question));
                lines
            }
        };
        let wanted: usize = asked.iter().map(|line| drawn_rows(line, inside)).sum();

        // An option costs a line for its label and another for its detail. Where any option has
        // one, the list is spaced out as well, since two unspaced options each carrying a second
        // line read as four options rather than two.
        let spaced = self.prompt().rows.iter().any(|row| row.detail.is_some());
        let gap = usize::from(spaced);

        // Everything drawn below the list: the two borders, the spacer above the tail, and the
        // tail itself. With the field open that is the field and its own keys; otherwise it is
        // the free-text row, whatever space is kept above it, and the key hints.
        //
        // Every one of these is measured in the rows the box will draw it as rather than in the
        // lines it was written as. The hints wrap on a narrow box, and so does the question
        // sentence; a line counted as a row is a line whose second row lands on something else.
        // `scrolls` is whether the hints name the key that scrolls the question, which they do
        // only where the question is cut, so a short question keeps the line it always had.
        let tail = |scrolls: bool| match &self.here.typed {
            // The field is one line and, past a sentence or so, several rows. Counted as one, a
            // person typing pushes their own way out of the field off the bottom of the box.
            Some(text) => {
                self.field_rows(text, usize::from(inside))
                    .iter()
                    .map(|row| drawn_rows(row, inside))
                    .sum::<usize>()
                    + drawn_rows(&Line::from(self.field_keys(scrolls)), inside)
            }
            None => drawn_rows(&Line::from(self.keys(scrolls)), inside) + 1 + gap,
        };
        // An option costs the rows its label wraps onto, not one. Costed at one apiece, a list of
        // ordinary sentences fits twice over and the half that does not fit is drawn past the
        // bottom border: neither on screen, nor counted in `hidden`, nor reachable by scrolling.
        // A server's option labels are drawn behind the margin on every row they wrap onto, after
        // the marker, which is this program's. The margin takes the columns of a marker and the
        // bar, so the cost of a row is counted with it.
        let server_rows = self.server_words();
        let option_margin = || {
            Span::styled(
                format!(
                    "{}{} ",
                    " ".repeat(MARKER_WIDTH),
                    crate::render::QUARANTINE_BAR
                ),
                Style::default().fg(theme::running()),
            )
        };
        let height = |row: &Row, first: bool| {
            let label = match server_rows {
                true => crate::render::marked_rows(
                    &option_margin(),
                    &[Span::raw(row.label.clone())],
                    usize::from(inside),
                )
                .len(),
                false => drawn_rows(&indented(&row.label), inside),
            };
            label
                + row
                    .detail
                    .as_deref()
                    .map_or(0, |detail| drawn_rows(&indented(detail), inside))
                + if first { 0 } else { gap }
        };
        let options: usize = self
            .prompt()
            .rows
            .iter()
            .enumerate()
            .map(|(nth, row)| height(row, nth == 0))
            .sum();
        // The chip, the two borders, the blank row under the question and the one above the keys.
        let chrome = chip_rows + 4;

        // The options and the keys are given their rows before the question is, so a question of
        // any length leaves every choice and the way out on screen (MODE-14, ASK-6). A question
        // that does not fit what is left keeps a few rows and scrolls in them, one of which says
        // how much of it is out of sight.
        let fit = |box_rows: usize| {
            let room = |scrolls: bool| box_rows.saturating_sub(chrome + tail(scrolls));
            let kept = |room: usize| room.saturating_sub(options).max(wanted.min(QUESTION_ROWS));
            let whole = room(false);
            if wanted <= kept(whole) {
                return Fit {
                    question: wanted,
                    cut: false,
                    budget: whole.saturating_sub(wanted).max(1),
                };
            }
            let room = room(true);
            let question = kept(room);
            Fit {
                question,
                cut: true,
                budget: room.saturating_sub(question).max(1),
            }
        };
        let mut fitted = fit(area.height as usize);
        // A question that is cut has the box grow to the height of the terminal, as far as it
        // needs to, since the rows the box leaves above and below it are what the question lacks.
        if fitted.cut {
            let whole = chrome + tail(true) + options + wanted;
            let tall = u16::try_from(whole)
                .unwrap_or(u16::MAX)
                .clamp(area.height, screen.height);
            area.y = screen.y + (screen.height - tall) / 2;
            area.height = tall;
            fitted = fit(tall as usize);
        }
        let budget = fitted.budget;
        // The row saying how much of the question is out of sight is one row of the question's room,
        // or two on a box too narrow for its sentence, and the rows it takes are not the question's.
        let said_rows = match fitted.cut {
            true => drawn_rows(
                &Line::from(t!(ask_more_question, count = wanted).to_string()),
                inside,
            )
            .max(1),
            false => 1,
        };
        let text_rows = if fitted.cut {
            fitted.question.saturating_sub(said_rows).max(1)
        } else {
            wanted
        };
        let hidden_rows = wanted - text_rows;
        self.here.scrolled = self.here.scrolled.min(hidden_rows);
        self.page = text_rows.max(1);

        let mut lines = Vec::new();
        // A question cut short must say so, as a list cut short does, or the end of a plan nobody
        // scrolled to reads as the end of the plan. It counts what is below the rows on screen at
        // the current scroll, and once the end is on screen it says so and how much is above.
        if fitted.cut {
            let below = hidden_rows - self.here.scrolled;
            let more = if below > 0 {
                t!(ask_more_question, count = below).to_string()
            } else {
                t!(ask_question_end, count = self.here.scrolled).to_string()
            };
            lines.push(Line::from(Span::styled(
                more,
                Style::default().fg(theme::muted()),
            )));
        }
        lines.push(Line::raw(""));

        self.scroll_to_cursor(budget, height);

        // Twice, because the line saying how many options were cut is itself a line, and it
        // exists only once something has been cut. Fitting the list first and then discovering
        // there is no room left to say so is how an option ends up silently off the bottom.
        let mut visible = self.fitting(budget, height);
        if visible < self.prompt().rows.len() {
            visible = self.fitting(budget.saturating_sub(1), height);
        }

        for (nth, row) in self
            .prompt()
            .rows
            .iter()
            .skip(self.here.offset)
            .take(visible)
            .enumerate()
        {
            if nth > 0 && spaced {
                lines.push(Line::raw(""));
            }

            let here = !self.here.unplaced && row.index == self.here.cursor;
            // A mark has to be visible or pressing space looks like nothing happened. On a
            // one-answer question the cursor arrow gives way to the mark, so the list stays
            // uncluttered until the person actually picks something.
            let marker = if self.prompt().multiple {
                if self.is_chosen(row) { "[x] " } else { "[ ] " }
            } else if self.is_chosen(row) {
                "  ◉ "
            } else if here {
                "  › "
            } else {
                "    "
            };
            let style = if here {
                Style::default()
                    .fg(theme::brand_primary())
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };
            if server_rows {
                let mut shown = crate::render::marked_rows(
                    &option_margin(),
                    &[Span::styled(row.label.clone(), style)],
                    usize::from(inside),
                );
                if let Some(first) = shown.first_mut() {
                    first.spans.splice(
                        0..1,
                        [
                            Span::styled(marker, style),
                            Span::styled(
                                format!("{} ", crate::render::QUARANTINE_BAR),
                                Style::default().fg(theme::running()),
                            ),
                        ],
                    );
                }
                lines.extend(shown);
            } else {
                lines.push(Line::from(vec![
                    Span::styled(marker, style),
                    Span::styled(row.label.clone(), style),
                ]));
            }

            // Beneath the label rather than beside it, aligned under it, so a long explanation
            // cannot push the option it belongs to off the edge of the box.
            if let Some(detail) = &row.detail {
                lines.push(Line::from(vec![
                    Span::raw(" ".repeat(MARKER_WIDTH)),
                    Span::styled(detail.clone(), Style::default().fg(theme::muted())),
                ]));
            }
        }

        // A list cut short must say so, or an option nobody scrolled to reads as an option that
        // was never offered.
        let hidden = self.prompt().rows.len() - visible;
        if hidden > 0 {
            lines.push(Line::from(Span::styled(
                format!("    {}", t!(ask_more_options, count = hidden)),
                Style::default().fg(theme::muted()),
            )));
        }

        // Last in the list, and drawn only while the field it opens is closed: with the field on
        // screen the person is already answering in their own words, and a row inviting them to
        // do what they are doing is one more thing to read.
        //
        // No mark of its own in either kind of question, because it is a way in rather than a
        // choice: a checkbox beside it would say it could be picked alongside the options.
        if self.here.typed.is_none() && !self.is_a_servers_form() {
            if spaced {
                lines.push(Line::raw(""));
            }
            let style = if self.on_own_words() {
                Style::default()
                    .fg(theme::brand_primary())
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme::muted())
            };
            lines.push(Line::from(vec![
                Span::styled(
                    if self.on_own_words() {
                        "  › "
                    } else {
                        "    "
                    },
                    style,
                ),
                Span::styled(own_words(), style),
            ]));
        }

        lines.push(Line::raw(""));
        match &self.here.typed {
            Some(text) => {
                lines.extend(self.field_rows(text, usize::from(inside)));
                // The field needs its own keys. Drawing none, as this did, leaves a person who
                // opened it with no way out that they can see, and the way out is the hint they
                // most need.
                lines.push(Line::from(self.field_keys(fitted.cut)));
            }
            None => lines.push(Line::from(self.keys(fitted.cut))),
        }

        frame.render_widget(Clear, area);
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(theme::brand_primary()))
            .title(self.title());
        let inner = block.inner(area);
        frame.render_widget(block, area);
        // The question in rows of its own, so it scrolls by the rows it wraps onto and the chip
        // above it and the options below it stay where they are.
        let parts = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(u16::try_from(chip_rows).unwrap_or(u16::MAX)),
                Constraint::Length(u16::try_from(text_rows).unwrap_or(u16::MAX)),
                Constraint::Min(0),
            ])
            .split(inner);
        if let Some(chip) = chip {
            frame.render_widget(Paragraph::new(chip).wrap(Wrap { trim: false }), parts[0]);
        }
        // What this frame shows of the question and of the options Enter would pick. A new width
        // wraps the question into other rows, so what was read at the old one does not count.
        if self.here.read_width != inside {
            self.here.read_width = inside;
            self.here.read_to = 0;
        }
        if self.here.scrolled <= self.here.read_to {
            let reached = self.here.scrolled + usize::from(parts[1].height);
            self.here.read_to = self.here.read_to.max(reached);
        }
        // The row saying the question is cut and the blank one are above the options.
        let above = 1 + if fitted.cut { said_rows } else { 0 };
        let room = usize::from(parts[2].height).saturating_sub(above);
        let cursor = [self.here.cursor];
        let picking = match self.here.chosen.is_empty() {
            true => &cursor[..],
            false => &self.here.chosen[..],
        };
        self.here.whole = self.here.read_to >= wanted
            && picking.iter().all(|&at| {
                self.prompt()
                    .rows
                    .get(at)
                    .is_some_and(|row| height(row, true) <= room)
            });
        frame.render_widget(
            Paragraph::new(asked)
                .wrap(Wrap { trim: false })
                .scroll((u16::try_from(self.here.scrolled).unwrap_or(u16::MAX), 0)),
            parts[1],
        );
        frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), parts[2]);
    }

    /// The review: every question beside what the person did with it, and the keys to send or to
    /// go back (ASK-11).
    ///
    /// The tag and the options are the ones the questions were drawn with, and the words are the
    /// person's own, so nothing is drawn here that the person has not already been shown. Each
    /// question and each answer is cut to the one row it is given, by the columns it takes and not
    /// the characters, so four questions and their keys fit a box that [`centred`] has made as
    /// short as it will: an answer that wrapped would push the keys, which are how the person
    /// sends, off the bottom.
    fn draw_review(&self, frame: &mut ratatui::Frame) {
        let area = centred(frame.area());
        frame.render_widget(Clear, area);
        let inside = usize::from(area.width.saturating_sub(2).max(1));
        let room = inside.saturating_sub(MARKER_WIDTH).max(1);

        let mut lines = vec![Line::from(Span::styled(
            t!(ask_review_heading),
            Style::default().add_modifier(Modifier::BOLD),
        ))];
        lines.push(Line::raw(""));
        for (nth, prompt) in self.asking.prompts.iter().enumerate() {
            let label = match chip(&prompt.header) {
                Some(chip) => chip,
                None => Span::raw(clipped(&prompt.question, room.saturating_sub(3))),
            };
            // A tag is at most CHIP_WIDTH wide and the number takes three, so the row fits unless
            // the box is narrower than both.
            lines.push(Line::from(vec![
                Span::styled(
                    format!(" {} ", nth + 1),
                    Style::default()
                        .fg(theme::brand_primary())
                        .add_modifier(Modifier::BOLD),
                ),
                label,
            ]));
            let (said, style) = match self.answers.get(nth) {
                Some(Answer::Chosen(picked)) => (
                    picked
                        .iter()
                        .filter_map(|index| prompt.rows.iter().find(|row| row.index == *index))
                        .map(|row| row.label.as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                    Style::default(),
                ),
                Some(Answer::Typed(text)) => (text.clone(), Style::default()),
                _ => (
                    t!(ask_review_skipped).to_string(),
                    Style::default().fg(theme::muted()),
                ),
            };
            lines.push(Line::from(vec![
                Span::raw(" ".repeat(MARKER_WIDTH)),
                Span::styled(clipped(&said, room), style),
            ]));
        }
        lines.push(Line::raw(""));
        lines.push(Line::from(self.review_keys()));

        frame.render_widget(
            Paragraph::new(lines)
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_type(BorderType::Rounded)
                        .border_style(Style::default().fg(theme::brand_primary()))
                        .title(self.title()),
                )
                .wrap(Wrap { trim: false }),
            area,
        );
    }

    /// Keys for the review. The way back is named beside the way on, since the point of the
    /// screen is that nothing has been sent.
    fn review_keys(&self) -> Vec<Span<'static>> {
        let bold = Style::default()
            .fg(theme::brand_primary())
            .add_modifier(Modifier::BOLD);
        vec![
            Span::styled("  enter", bold),
            Span::raw(format!(" {}   ", t!(ask_key_send))),
            Span::styled(format!("1-{}", self.asking.prompts.len()), bold),
            Span::raw(format!(" {}   ", t!(ask_key_change))),
            Span::styled("esc", bold),
            Span::raw(format!(" {}", t!(ask_key_back))),
        ]
    }

    /// What the box is called, and where the person is in the series.
    ///
    /// A lone question is not counted: "1 of 1" is noise on the common case, and the count is
    /// there to tell someone partway through a series how much of it is left.
    fn title(&self) -> String {
        if let Some(named) = &self.named {
            return format!(" {named} ");
        }
        if let Some(form) = &self.asking.server {
            // This program's own sentence naming the alias the person gave, so the box is not taken
            // for a question of the model's (SERVERS-28).
            let alias = form.alias.as_str();
            let total = self.asking.prompts.len();
            return match total > 1 {
                true => format!(
                    " {} ",
                    t!(
                        mcp_elicit_title_numbered,
                        alias = alias,
                        at = self.at + 1,
                        total = total
                    )
                ),
                false => format!(" {} ", t!(mcp_elicit_send_header, alias = alias)),
            };
        }
        if self.reviewing {
            return format!(" {} ", t!(ask_review_title));
        }
        let said = bravebot_i18n::ask::place(self.at, self.asking.prompts.len())
            .unwrap_or_else(|| t!(ask_title).to_string());
        format!(" {said} ")
    }

    /// `scrolls` adds the key that scrolls the question, for a question cut to fit the box.
    fn keys(&self, scrolls: bool) -> Vec<Span<'static>> {
        let bold = Style::default()
            .fg(theme::brand_primary())
            .add_modifier(Modifier::BOLD);
        // Short enough to stay on one line in a narrow terminal. A key hint that wraps is a key
        // hint the person skims past, and the way out is the one they must not miss.
        let mut spans = vec![
            Span::styled("  ↑↓", bold),
            Span::raw(format!(" {}   ", t!(ask_key_move))),
        ];
        spans.push(Span::styled("space", bold));
        spans.push(Span::raw(format!(
            " {}   ",
            if self.prompt().multiple {
                t!(ask_key_pick_any)
            } else {
                t!(ask_key_pick_one)
            }
        )));
        spans.push(Span::styled("enter", bold));
        spans.push(Span::raw(format!(" {}   ", t!(ask_key_answer))));
        if scrolls {
            spans.push(Span::styled(SCROLL_KEYS, bold));
            spans.push(Span::raw(format!(" {}   ", t!(ask_key_scroll))));
        }
        // Only where there is a question to go back to, so the first question's line is the one
        // it always was.
        if self.at > 0 && !self.is_a_servers_form() {
            spans.push(Span::styled("←", bold));
            spans.push(Span::raw(format!(" {}   ", t!(ask_key_back))));
        }
        // No hint for the free-text field: it is a row in the list now, and a line this short
        // cannot afford to say twice what the person can already read.
        spans.push(Span::styled(
            "esc",
            Style::default()
                .fg(theme::fail())
                .add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::raw(format!(
            " {}",
            match self.is_a_servers_form() {
                // Esc leaves a server's form whole, so the hint says that and not that it skips.
                true => t!(ask_key_cancel_form),
                false => t!(ask_key_skip),
            }
        )));
        spans
    }

    /// Keys for the free-text field, which are not the keys for the list.
    fn field_keys(&self, scrolls: bool) -> Vec<Span<'static>> {
        let bold = Style::default()
            .fg(theme::brand_primary())
            .add_modifier(Modifier::BOLD);
        let mut spans = vec![
            Span::styled("  enter", bold),
            Span::raw(format!(" {}   ", t!(ask_key_answer))),
        ];
        if scrolls {
            spans.push(Span::styled(SCROLL_KEYS, bold));
            spans.push(Span::raw(format!(" {}   ", t!(ask_key_scroll))));
        }
        spans.extend([
            Span::styled(
                "esc",
                Style::default()
                    .fg(theme::fail())
                    .add_modifier(Modifier::BOLD),
            ),
            // Escape goes back to the options where there are any, and out where there are none. On a
            // server's form it leaves the whole form.
            Span::raw(format!(
                " {}",
                if self.is_a_servers_form() {
                    t!(ask_key_cancel_form)
                } else if self.prompt().rows.is_empty() {
                    t!(ask_key_skip_question)
                } else {
                    t!(ask_key_back_to_options)
                }
            )),
        ]);
        spans
    }

    /// How many options fit in this many lines, counting from the first one drawn.
    ///
    /// At least one, always: a box too small for even one option should show the option and be
    /// cut off, rather than show an empty list and say everything is hidden.
    fn fitting(&self, budget: usize, height: impl Fn(&Row, bool) -> usize) -> usize {
        let mut used = 0;
        let mut visible = 0;
        for (nth, row) in self.prompt().rows.iter().skip(self.here.offset).enumerate() {
            let cost = height(row, nth == 0);
            if visible > 0 && used + cost > budget {
                break;
            }
            used += cost;
            visible += 1;
        }
        visible
    }

    /// Move the window as little as it takes to put the cursor in it.
    ///
    /// Row by row rather than against an estimate of how many options fit, because once a label
    /// wraps they are of different heights and how many fit depends on which ones. An estimate
    /// taken from the tallest of them scrolls a list of short options that had room for all of
    /// them; one taken from the average leaves the cursor below the last drawn row.
    fn scroll_to_cursor(&mut self, budget: usize, height: impl Fn(&Row, bool) -> usize) {
        let rows = &self.asking.prompts[self.at].rows;
        if rows.is_empty() {
            return;
        }

        // Room for the whole list is the one case measured against the whole budget: nothing is
        // hidden, so no line is spent saying what was cut, and there is nothing to scroll.
        let whole: usize = rows
            .iter()
            .enumerate()
            .map(|(nth, row)| height(row, nth == 0))
            .sum();
        if whole <= budget {
            self.here.offset = 0;
            return;
        }
        // Otherwise something is hidden whatever the window is, so the list is fitted a line
        // shorter to leave room for saying so, and the window is measured against that.
        let budget = budget.saturating_sub(1);

        // The free-text row is drawn below the list rather than in it, so a cursor resting there
        // scrolls the list to its end and no further.
        let cursor = self.here.cursor.min(rows.len() - 1);
        if cursor < self.here.offset {
            self.here.offset = cursor;
            return;
        }

        // Backwards from the cursor, to the earliest row the window can start at and still reach
        // it. Taking in the row before costs that row, and costs the row it displaces the spacer
        // that every row but the first carries.
        let mut earliest = cursor;
        let mut used = height(&rows[cursor], true);
        while earliest > 0 {
            let displaced = height(&rows[earliest], false) - height(&rows[earliest], true);
            let cost = used + displaced + height(&rows[earliest - 1], true);
            if cost > budget {
                break;
            }
            used = cost;
            earliest -= 1;
        }
        self.here.offset = self.here.offset.max(earliest);
    }
}

/// Put a series to the person, asking only what the session has not been answered already.
///
/// A planner that loops back over the same decision does not make the person restate it. The note
/// is what keeps that from being invisible: an answer given once and reused silently would look
/// like a question that was never asked. `ask` draws the questions still outstanding, so the count
/// in its title is the number the person has to answer. What the person answers is remembered for
/// the next time, and a question `ask` returned no answer for is drawn again (ASK-8). So is one
/// `ask` closed on the clock, which the transcript says was closed (ASK-9).
pub fn put(
    session: &mut Session,
    asking: &Asking,
    ask: impl FnOnce(&Asking) -> Vec<Answer>,
) -> Vec<Answer> {
    let settled = session.answers.read(asking);
    for prompt in settled.reused() {
        session.note(t!(session_answered_already, question = &prompt.question));
    }

    let fresh = ask(settled.outstanding());
    session.note_closed_on_the_clock(&fresh);
    // Drawn from what was put and what came back, and only where something came back: an
    // interface that returned nothing could not ask (ASK-7), and a row saying every question was
    // skipped would read as the person's choice (ASK-13).
    if !fresh.is_empty() {
        session.returned(bravebot_agent::settled::returned(
            settled.outstanding(),
            &fresh,
        ));
    }

    settled.finish(&mut session.answers, fresh)
}

/// `text` cut to `limit` columns, the last of them an ellipsis where something was cut.
///
/// Columns and not characters, because a wide character takes two and a row measured in
/// characters wraps. Newlines and tabs are one space, since a typed answer is one line but a
/// planner's question need not be.
fn clipped(text: &str, limit: usize) -> String {
    let flat: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let width = |text: &str| Line::from(text.to_string()).width();
    if width(&flat) <= limit {
        return flat;
    }
    let mut cut = String::new();
    for c in flat.chars() {
        cut.push(c);
        if width(&cut) >= limit {
            cut.pop();
            break;
        }
    }
    cut.push('\u{2026}');
    cut
}

/// Where a server's default for the question at `at` starts a typed field, or nothing.
fn prefill(asking: &Asking, at: usize) -> Option<String> {
    asking.server.as_ref()?.default_for(at).map(str::to_string)
}

/// The tag a question is shown under, or nothing where it has none.
///
/// Reversed rather than merely coloured so it reads as a tag at a glance, which is the whole
/// point of it: with several questions in a series the sentence says what is being asked and the
/// tag says which of the pending decisions this one is.
fn chip(header: &str) -> Option<Span<'static>> {
    if header.is_empty() {
        return None;
    }
    let mut text: String = header.chars().take(CHIP_WIDTH).collect();
    if header.chars().count() > CHIP_WIDTH {
        text = header.chars().take(CHIP_WIDTH - 1).collect();
        text.push('\u{2026}');
    }
    Some(Span::styled(
        format!(" {text} "),
        Style::default()
            .fg(theme::brand_primary())
            .add_modifier(Modifier::REVERSED),
    ))
}

/// A centred box, sized to the terminal but never larger than it.
fn centred(area: Rect) -> Rect {
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage(15),
            Constraint::Percentage(70),
            Constraint::Percentage(15),
        ])
        .split(area);

    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(5),
            Constraint::Percentage(90),
            Constraint::Percentage(5),
        ])
        .split(vertical[1])[1]
}

#[cfg(test)]
mod tests {
    use super::*;
    use bravebot_core::ask::{Choice, Question};
    use ratatui::backend::TestBackend;

    fn prompt(multiple: bool) -> Prompt {
        bravebot_core::ask::prompt(&Question::new(
            "Cache layer",
            "Which cache layer?",
            vec![
                Choice::new("HTTP", Some("in front of the handler".into())),
                Choice::new("Query", None),
                Choice::new("Neither", None),
            ],
            multiple,
        ))
    }

    /// A question the driver puts is not titled as the planner's. The regression it rejects is a
    /// question of the driver's drawn under "the agent is asking", which reads as the model asking,
    /// and a title that is ignored where the planner asks.
    #[test]
    fn a_question_the_driver_puts_is_not_titled_as_the_agents() {
        let asking = one(&prompt(false));
        let top_row = |named: Option<&str>| {
            let mut terminal = Terminal::new(TestBackend::new(80, 24)).expect("terminal");
            let mut picker = Picker::new(&asking);
            picker.named = named.map(str::to_string);
            terminal.draw(|frame| picker.draw(frame)).expect("drawn");
            let buffer = terminal.backend().buffer().clone();
            (0..24)
                .flat_map(|y| (0..80).map(move |x| (x, y)))
                .map(|(x, y)| buffer[(x, y)].symbol().to_string())
                .collect::<String>()
        };
        assert!(top_row(None).contains(t!(ask_title)));
        let driver = top_row(Some("sandbox"));
        assert!(driver.contains("sandbox") && !driver.contains(t!(ask_title)));
    }

    /// A series of one, which is what most of these tests are about.
    fn one(prompt: &Prompt) -> Asking {
        Asking {
            prompts: vec![prompt.clone()],
            ..Default::default()
        }
    }

    fn answer(prompt: &Prompt, keys: &[KeyCode]) -> Option<Answer> {
        answers(&one(prompt), keys).map(|mut given| given.remove(0))
    }

    fn answers(asking: &Asking, keys: &[KeyCode]) -> Option<Vec<Answer>> {
        let mut picker = Picker::new(asking);
        for key in keys {
            if let Step::Answered(given) = picker.press(*key) {
                return Some(given);
            }
        }
        None
    }

    fn rendered(prompt: &Prompt) -> String {
        screen_rows(prompt, 80, 24).join("\n")
    }

    /// The screen as separate rows, so a test can assert what sits on a line of its own rather
    /// than only that the text is somewhere on the display.
    fn screen_rows(prompt: &Prompt, width: u16, height: u16) -> Vec<String> {
        rows_after(&one(prompt), &[], width, height)
    }

    /// The screen once some keys have been pressed, for asserting what a later question in a
    /// series looks like.
    fn rows_after(asking: &Asking, keys: &[KeyCode], width: u16, height: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("terminal");
        let mut picker = Picker::new(asking);
        for key in keys {
            picker.press(*key);
        }
        terminal.draw(|frame| picker.draw(frame)).expect("drawn");
        let buffer = terminal.backend().buffer().clone();
        (0..height)
            .map(|y| {
                (0..width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect()
    }

    /// Which column this text starts at, counted in characters rather than bytes: the border and
    /// the cursor marker are multi-byte, so byte offsets do not line up between rows.
    fn column_of(row: &str, text: &str) -> usize {
        let at = row
            .find(text)
            .unwrap_or_else(|| panic!("{text} is not on this row"));
        row[..at].chars().count()
    }

    /// Which row holds this text, for asserting on the layout rather than its contents.
    fn row_holding(rows: &[String], text: &str) -> usize {
        rows.iter()
            .position(|row| row.contains(text))
            .unwrap_or_else(|| panic!("{text} is not on screen"))
    }

    #[test]
    fn moving_and_confirming_picks_the_option_under_the_cursor() {
        assert_eq!(
            answer(&prompt(false), &[KeyCode::Down, KeyCode::Enter]),
            Some(Answer::Chosen(vec![1]))
        );
    }

    #[test]
    fn vim_keys_move_as_the_arrows_do() {
        assert_eq!(
            answer(&prompt(false), &[KeyCode::Char('j'), KeyCode::Enter]),
            answer(&prompt(false), &[KeyCode::Down, KeyCode::Enter])
        );
    }

    /// The cursor must not run off either end, or Enter would confirm nothing and the picker
    /// would look stuck. Its last stop is the free-text row, one past the options.
    #[test]
    fn the_cursor_stops_at_the_ends_of_the_list() {
        let up = [KeyCode::Up, KeyCode::Up, KeyCode::Enter];
        assert_eq!(answer(&prompt(false), &up), Some(Answer::Chosen(vec![0])));

        let down = [KeyCode::Down; 9];
        let mut keys = down.to_vec();
        keys.extend([KeyCode::Up, KeyCode::Enter]);
        assert_eq!(
            answer(&prompt(false), &keys),
            Some(Answer::Chosen(vec![2])),
            "the cursor ran past the free-text row"
        );
    }

    #[test]
    fn several_options_can_be_picked_when_the_question_allows_it() {
        let keys = [
            KeyCode::Char(' '),
            KeyCode::Down,
            KeyCode::Down,
            KeyCode::Char(' '),
            KeyCode::Enter,
        ];
        assert_eq!(
            answer(&prompt(true), &keys),
            Some(Answer::Chosen(vec![0, 2]))
        );
    }

    #[test]
    fn a_pick_can_be_taken_back() {
        let keys = [
            KeyCode::Char(' '),
            KeyCode::Char(' '),
            KeyCode::Down,
            KeyCode::Char(' '),
            KeyCode::Enter,
        ];
        assert_eq!(answer(&prompt(true), &keys), Some(Answer::Chosen(vec![1])));
    }

    /// Space marks on a one-answer question too. A key that works on one kind of question and
    /// silently does nothing on the other reads as broken, and the person presses it again
    /// instead of reaching for enter.
    #[test]
    fn space_marks_the_option_on_a_single_answer_question() {
        let keys = [KeyCode::Char(' '), KeyCode::Enter];
        assert_eq!(answer(&prompt(false), &keys), Some(Answer::Chosen(vec![0])));
    }

    /// Marking is not answering, so the cursor can still be moved afterwards and the mark is what
    /// enter confirms, not wherever the cursor ended up.
    #[test]
    fn a_mark_survives_moving_the_cursor() {
        let keys = [
            KeyCode::Char(' '),
            KeyCode::Down,
            KeyCode::Down,
            KeyCode::Enter,
        ];
        assert_eq!(answer(&prompt(false), &keys), Some(Answer::Chosen(vec![0])));
    }

    /// One answer means one mark. Two marks would leave the picker deciding between them, and the
    /// person would have said one thing and been reported as saying another.
    #[test]
    fn marking_a_second_option_replaces_the_first_when_only_one_answer_is_allowed() {
        let keys = [
            KeyCode::Char(' '),
            KeyCode::Down,
            KeyCode::Char(' '),
            KeyCode::Enter,
        ];
        assert_eq!(answer(&prompt(false), &keys), Some(Answer::Chosen(vec![1])));
    }

    /// And a mark can be taken off again, leaving enter to confirm the cursor as it would have.
    #[test]
    fn a_mark_on_a_single_answer_question_can_be_taken_back() {
        let keys = [
            KeyCode::Char(' '),
            KeyCode::Char(' '),
            KeyCode::Down,
            KeyCode::Enter,
        ];
        assert_eq!(answer(&prompt(false), &keys), Some(Answer::Chosen(vec![1])));
    }

    fn platforms() -> Prompt {
        bravebot_core::ask::prompt(&Question::new(
            "Platforms",
            "Which platforms?",
            vec![Choice::new("Linux", None), Choice::new("macOS", None)],
            true,
        ))
    }

    fn a_series() -> Asking {
        Asking {
            prompts: vec![prompt(false), platforms()],
            ..Default::default()
        }
    }

    /// The point of a series: one question is settled and the next is put, without the turn
    /// having to go back to the model in between.
    #[test]
    fn answering_one_question_moves_on_to_the_next() {
        assert_eq!(
            answers(&a_series(), &[KeyCode::Enter]),
            None,
            "the series ended on its first answer"
        );
        assert_eq!(
            answers(&a_series(), &[KeyCode::Enter, KeyCode::Enter],),
            None,
            "the series was sent before the review was confirmed"
        );
        assert_eq!(
            answers(
                &a_series(),
                &[KeyCode::Enter, KeyCode::Enter, KeyCode::Enter]
            ),
            Some(vec![Answer::Chosen(vec![0]), Answer::Chosen(vec![0])])
        );
    }

    /// The kernel pairs answers to questions by position, so the order they come back in is the
    /// order the questions were asked, whatever order the person moved through the options in.
    #[test]
    fn the_answers_come_back_in_the_order_the_questions_were_asked() {
        let given = answers(
            &a_series(),
            &[
                KeyCode::Down,
                KeyCode::Enter,
                KeyCode::Char(' '),
                KeyCode::Down,
                KeyCode::Char(' '),
                KeyCode::Enter,
                KeyCode::Enter,
            ],
        )
        .expect("the series finished");
        assert_eq!(
            given,
            vec![Answer::Chosen(vec![1]), Answer::Chosen(vec![0, 1])]
        );
    }

    /// Escape skips the question on screen rather than abandoning the series. A person who
    /// cannot answer one of four should not lose the three they can.
    #[test]
    fn skipping_a_question_moves_on_rather_than_abandoning_the_series() {
        let given = answers(&a_series(), &[KeyCode::Esc, KeyCode::Enter, KeyCode::Enter])
            .expect("finished");
        assert_eq!(given, vec![Answer::Declined, Answer::Chosen(vec![0])]);
    }

    /// And the last question is the one that ends it, however it was settled.
    #[test]
    fn skipping_the_last_question_still_ends_the_series() {
        let given = answers(&a_series(), &[KeyCode::Enter, KeyCode::Esc, KeyCode::Enter])
            .expect("finished");
        assert_eq!(given, vec![Answer::Chosen(vec![0]), Answer::Declined]);
    }

    /// Marks belong to the question they were made against. Carrying them forward would report
    /// the person as having said something about a question they had not reached.
    #[test]
    fn marks_from_one_question_do_not_carry_into_the_next() {
        let given = answers(
            &a_series(),
            &[
                KeyCode::Down,
                KeyCode::Down,
                KeyCode::Char(' '),
                KeyCode::Enter,
                KeyCode::Enter,
                KeyCode::Enter,
            ],
        )
        .expect("finished");
        assert_eq!(
            given,
            vec![Answer::Chosen(vec![2]), Answer::Chosen(vec![0])],
            "the second question inherited the first question's cursor or marks"
        );
    }

    /// The series as the review tests put it: three questions, the first answered with the second
    /// option, so that a change to it is visible in what comes back.
    fn three_asked() -> Asking {
        Asking {
            prompts: vec![prompt(false), platforms(), prompt(false)],
            ..Default::default()
        }
    }

    /// The issue's own scenario: answer the first question, go back, change it, confirm. The
    /// regression it rejects is a picker that sends at the last answer (the old behaviour), or one
    /// that keeps the first pick beside the new one, or that drops the answers after it.
    #[test]
    fn an_answer_changed_from_the_review_is_the_one_sent() {
        use KeyCode::*;
        let given = answers(
            &a_series(),
            &[Enter, Enter, Char('1'), Down, Char(' '), Enter, Enter],
        )
        .expect("confirmed");
        assert_eq!(
            given,
            vec![Answer::Chosen(vec![1]), Answer::Chosen(vec![0])]
        );
    }

    /// Nothing leaves until enter on the review, whatever was pressed to reach it.
    #[test]
    fn nothing_is_sent_before_the_review_is_confirmed() {
        use KeyCode::*;
        for keys in [
            vec![Enter, Enter],
            vec![Esc, Esc],
            vec![Enter, Enter, Esc, Enter],
            vec![Enter, Enter, Char('2'), Enter],
        ] {
            assert_eq!(
                answers(&a_series(), &keys),
                None,
                "{keys:?} sent the answers"
            );
        }
    }

    /// A question left for the one before it comes back with what was answered there, in both
    /// kinds, so a person fixing one word does not retype the rest.
    #[test]
    fn going_back_reopens_a_question_with_its_earlier_answer() {
        use KeyCode::*;
        let given = answers(
            &a_series(),
            &[
                Char('o'),
                Char('h'),
                Char('i'),
                Enter,
                Left,
                Enter,
                Enter,
                Enter,
            ],
        )
        .expect("confirmed");
        assert_eq!(given[0], Answer::Typed("hi".into()), "the words were lost");

        let given = answers(
            &a_series(),
            &[Down, Down, Enter, Char('h'), Enter, Enter, Enter],
        )
        .expect("confirmed");
        assert_eq!(given[0], Answer::Chosen(vec![2]), "the mark was lost");
    }

    /// The first question has nothing before it, and what was half done on a question is not
    /// carried back to the one before.
    #[test]
    fn going_back_from_the_first_question_does_nothing() {
        use KeyCode::*;
        assert_eq!(answers(&a_series(), &[Left, Char('h'), Enter, Enter]), None);
        let given = answers(
            &a_series(),
            &[Enter, Down, Char(' '), Left, Enter, Enter, Enter],
        )
        .expect("confirmed");
        assert_eq!(
            given[1],
            Answer::Chosen(vec![0]),
            "a mark left on the question the person went back from was kept"
        );
    }

    /// Changing the middle of three returns to the review and not through the third question.
    #[test]
    fn a_question_reopened_from_the_review_returns_to_the_review() {
        use KeyCode::*;
        let given = answers(
            &three_asked(),
            &[
                Enter,
                Enter,
                Enter,
                Char('2'),
                Down,
                Char(' '),
                Enter,
                Enter,
            ],
        )
        .expect("confirmed");
        assert_eq!(
            given,
            vec![
                Answer::Chosen(vec![0]),
                Answer::Chosen(vec![0, 1]),
                Answer::Chosen(vec![0])
            ]
        );
    }

    /// Escape on the review reopens the last question and declines nothing already answered.
    #[test]
    fn escape_on_the_review_declines_nothing() {
        use KeyCode::*;
        let given = answers(&a_series(), &[Enter, Enter, Esc, Enter, Enter]).expect("confirmed");
        assert_eq!(
            given,
            vec![Answer::Chosen(vec![0]), Answer::Chosen(vec![0])]
        );
    }

    /// A key that names no question changes nothing.
    #[test]
    fn a_digit_past_the_last_question_does_nothing_on_the_review() {
        use KeyCode::*;
        let given =
            answers(&a_series(), &[Enter, Enter, Char('3'), Char('0'), Enter]).expect("confirmed");
        assert_eq!(given.len(), 2);
    }

    /// A lone question is sent as it always was, with no review in between.
    #[test]
    fn a_lone_question_has_no_review() {
        assert_eq!(
            answer(&prompt(false), &[KeyCode::Enter]),
            Some(Answer::Chosen(vec![0]))
        );
    }

    /// The screen: each question's tag beside its answer, a skip said as one, and the keys.
    #[test]
    fn the_review_lists_every_answer_beside_its_question() {
        use KeyCode::*;
        let rows = rows_after(&a_series(), &[Down, Enter, Esc], 80, 24);
        let screen = rows.join("\n");
        assert!(screen.contains(t!(ask_review_title)), "{screen}");
        let first = row_holding(&rows, "Cache layer");
        assert!(rows[first + 1].contains("Query"), "{screen}");
        let second = row_holding(&rows, "Platforms");
        assert!(
            rows[second + 1].contains(t!(ask_review_skipped)),
            "{screen}"
        );
        assert!(
            screen.contains("1-2") && screen.contains(t!(ask_key_send)),
            "{screen}"
        );
    }

    /// An answer as long as the field allows is cut, so the keys that send stay on screen.
    #[test]
    fn a_long_answer_does_not_push_the_keys_off_the_review() {
        use KeyCode::*;
        let mut keys = vec![Char('o')];
        keys.extend(std::iter::repeat_n(Char('x'), 400));
        keys.extend([Enter, Enter]);
        let rows = rows_after(&a_series(), &keys, 60, 20);
        assert!(
            rows.iter().any(|row| row.contains(t!(ask_key_send))),
            "{}",
            rows.join("\n")
        );
    }

    /// The question after the first says how to go back, and the first does not.
    #[test]
    fn the_way_back_is_offered_only_where_there_is_one() {
        let first = rows_after(&a_series(), &[], 80, 24).join("\n");
        let second = rows_after(&a_series(), &[KeyCode::Enter], 80, 24).join("\n");
        assert!(!first.contains(t!(ask_key_back)), "{first}");
        assert!(second.contains(t!(ask_key_back)), "{second}");
    }

    /// Nobody confirmed the review, so a clock that runs out there is ASK-9's case and keeps what
    /// was answered, as it does anywhere else.
    #[test]
    fn a_review_left_alone_keeps_the_answers_given() {
        use KeyCode::*;
        let asking = a_series();
        let mut picker = Picker::new(&asking);
        for key in [Enter, Enter] {
            picker.press(key);
        }
        assert_eq!(
            picker.time_out(),
            vec![Answer::Chosen(vec![0]), Answer::Chosen(vec![0])]
        );
    }

    /// A person who reopens the first of three to fix it and walks away has still given the other
    /// two, and the one they were fixing keeps what it had. The regression it rejects is the clock
    /// reporting confirmed answers as no answer.
    #[test]
    fn a_question_gone_back_to_keeps_its_answer_and_so_do_those_after_it() {
        use KeyCode::*;
        let asking = three_asked();
        let mut picker = Picker::new(&asking);
        for key in [Enter, Enter, Enter, Char('1'), Down, Char(' ')] {
            picker.press(key);
        }
        assert_eq!(
            picker.time_out(),
            vec![
                Answer::Chosen(vec![0]),
                Answer::Chosen(vec![0]),
                Answer::Chosen(vec![0])
            ]
        );
        let asking = a_series();
        let mut picker = Picker::new(&asking);
        for key in [Enter, Left] {
            picker.press(key);
        }
        assert_eq!(
            picker.time_out(),
            vec![Answer::Chosen(vec![0]), Answer::TimedOut]
        );
    }

    /// Going back by hand from a question reopened from the review walks the series on, through
    /// the question that was reopened, and does not jump to the review past it.
    #[test]
    fn going_back_by_hand_from_a_reopened_question_walks_the_series_on() {
        use KeyCode::*;
        let asking = three_asked();
        let mut picker = Picker::new(&asking);
        for key in [Enter, Enter, Enter, Char('3'), Left, Enter] {
            picker.press(key);
        }
        assert!(
            !picker.reviewing,
            "the review came up past the third question"
        );
        assert_eq!(picker.at, 2);
    }

    /// Wide characters and a header as long as the planner likes both take one row each.
    #[test]
    fn a_wide_answer_and_a_long_tag_leave_the_keys_on_the_review() {
        use KeyCode::*;
        let mut long = prompt(false);
        long.header = "h".repeat(200);
        let asking = Asking {
            prompts: vec![long.clone(), long.clone(), long.clone(), long],
            ..Default::default()
        };
        let mut keys = vec![Char('o')];
        keys.extend(std::iter::repeat_n(Char('語'), 300));
        keys.push(Enter);
        keys.extend([Enter, Enter, Enter]);
        let rows = rows_after(&asking, &keys, 60, 20);
        assert!(
            rows.iter().any(|row| row.contains(t!(ask_key_send))),
            "{}",
            rows.join("\n")
        );
    }

    /// The memory is written from what `ask` returns, so an answer corrected on the review is the
    /// one remembered and the first pick is not (ASK-8).
    #[test]
    fn the_answer_remembered_is_the_one_confirmed() {
        use KeyCode::*;
        let asking = a_series();
        let mut session = Session::new(".");
        let given = put(&mut session, &asking, |outstanding| {
            answers(
                outstanding,
                &[Enter, Enter, Char('1'), Down, Char(' '), Enter, Enter],
            )
            .expect("sent")
        });
        assert_eq!(given[0], Answer::Chosen(vec![1]));
        let again = put(&mut session, &asking, |shown| {
            assert!(
                shown.prompts.is_empty(),
                "a confirmed question was put again"
            );
            Vec::new()
        });
        assert_eq!(again, given);
    }

    /// Half-typed text is no different: it was written in answer to the question on screen.
    #[test]
    fn a_field_left_open_does_not_follow_the_person_to_the_next_question() {
        let given = answers(
            &a_series(),
            &[
                KeyCode::Char('o'),
                KeyCode::Char('h'),
                KeyCode::Char('i'),
                KeyCode::Enter,
                KeyCode::Enter,
                KeyCode::Enter,
            ],
        )
        .expect("finished");
        assert_eq!(
            given,
            vec![Answer::Typed("hi".into()), Answer::Chosen(vec![0])]
        );
    }

    /// Someone partway through a series needs to know how much of it is left, or a second
    /// question arriving where they expected to be finished reads as the agent looping.
    #[test]
    fn the_position_in_the_series_is_shown() {
        let rows = rows_after(&a_series(), &[], 80, 24);
        assert!(
            rows.iter().any(|row| row.contains("(1 of 2)")),
            "the first question did not say where it sat: {rows:?}"
        );

        let later = rows_after(&a_series(), &[KeyCode::Enter], 80, 24);
        assert!(
            later.iter().any(|row| row.contains("(2 of 2)")),
            "the second question did not say where it sat: {later:?}"
        );
    }

    /// A lone question cannot be anywhere else in anything, so counting it is noise.
    #[test]
    fn a_lone_question_is_not_labelled_one_of_one() {
        let rows = screen_rows(&prompt(false), 80, 24);
        assert!(
            !rows.iter().any(|row| row.contains("1 of 1")),
            "a single question counted itself: {rows:?}"
        );
    }

    /// The next question has to be the one drawn. Leaving the first on screen would take the
    /// answer to one question against the text of another.
    #[test]
    fn the_next_question_is_the_one_drawn() {
        let later = rows_after(&a_series(), &[KeyCode::Enter], 80, 24);
        let screen = later.join("\n");
        assert!(screen.contains("Which platforms?"), "{screen}");
        assert!(!screen.contains("Which cache layer?"), "{screen}");
    }

    /// A way in that nobody can see is one most people never find, and answering in your own
    /// words is the way out of a set of options that does not contain the answer.
    #[test]
    fn answering_in_your_own_words_is_offered_in_the_list() {
        let rows = screen_rows(&prompt(false), 80, 24);
        assert!(
            rows.iter().any(|row| row.contains(own_words())),
            "the free-text row is not on screen: {rows:?}"
        );
    }

    /// It sits after the options rather than among them, because it is a way in rather than a
    /// choice and putting it in the middle would read as one of the answers.
    #[test]
    fn the_free_text_row_sits_below_every_option() {
        let rows = screen_rows(&prompt(false), 80, 24);
        assert!(
            row_holding(&rows, own_words()) > row_holding(&rows, "Neither"),
            "the free-text row was drawn among the options: {rows:?}"
        );
    }

    /// The cursor has to reach it, or it is a row the person can read and not use.
    #[test]
    fn the_cursor_reaches_the_free_text_row_past_the_last_option() {
        let keys = [
            KeyCode::Down,
            KeyCode::Down,
            KeyCode::Down,
            KeyCode::Enter,
            KeyCode::Char('h'),
            KeyCode::Char('i'),
            KeyCode::Enter,
        ];
        assert_eq!(
            answer(&prompt(false), &keys),
            Some(Answer::Typed("hi".into()))
        );
    }

    /// Space on that row means what enter means. There is nothing there to mark, so a key that
    /// marks elsewhere and does nothing here would read as broken.
    #[test]
    fn space_on_the_free_text_row_opens_the_field_rather_than_marking() {
        let keys = [
            KeyCode::Down,
            KeyCode::Down,
            KeyCode::Down,
            KeyCode::Char(' '),
            KeyCode::Char('n'),
            KeyCode::Char('o'),
            KeyCode::Enter,
        ];
        assert_eq!(
            answer(&prompt(true), &keys),
            Some(Answer::Typed("no".into()))
        );
    }

    /// With the field open the person is already answering in their own words, so a row inviting
    /// them to do what they are doing is one more thing to read.
    #[test]
    fn the_free_text_row_makes_way_for_the_field_it_opens() {
        let rows = rows_after(&one(&prompt(false)), &[KeyCode::Char('o')], 80, 24);
        assert!(
            !rows.iter().any(|row| row.contains(own_words())),
            "the row was still drawn under the open field: {rows:?}"
        );
    }

    /// Marks survive a look at the field: escape comes back to the list, and what was picked
    /// before opening it is still picked.
    #[test]
    fn opening_the_field_and_leaving_it_keeps_what_was_marked() {
        let keys = [
            KeyCode::Char(' '),
            KeyCode::Char('o'),
            KeyCode::Esc,
            KeyCode::Enter,
        ];
        assert_eq!(answer(&prompt(true), &keys), Some(Answer::Chosen(vec![0])));
    }

    /// A picker shown nothing draws nothing and answers nothing, which is what lets the main
    /// loop call it unconditionally.
    #[test]
    fn a_series_with_no_questions_in_it_is_not_drawn() {
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).expect("terminal");
        assert!(ask(&mut terminal, &Asking::default()).is_empty());
    }

    /// Pressing space has to show, or it reads as a key that does nothing.
    #[test]
    fn a_marked_option_is_drawn_as_marked() {
        let question = one(&prompt(false));
        let mut picker = Picker::new(&question);
        picker.press(KeyCode::Char(' '));

        let mut terminal = Terminal::new(TestBackend::new(80, 24)).expect("terminal");
        terminal.draw(|frame| picker.draw(frame)).expect("drawn");
        let screen: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(
            screen.contains("◉"),
            "a marked option is not shown as marked"
        );
    }

    #[test]
    fn the_user_can_answer_in_their_own_words() {
        let keys = [
            KeyCode::Char('o'),
            KeyCode::Char('n'),
            KeyCode::Char('o'),
            KeyCode::Enter,
        ];
        assert_eq!(
            answer(&prompt(false), &keys),
            Some(Answer::Typed("no".into()))
        );
    }

    /// Backspace has to work, or a typo can only be fixed by abandoning the answer.
    #[test]
    fn typing_can_be_corrected() {
        let keys = [
            KeyCode::Char('o'),
            KeyCode::Char('n'),
            KeyCode::Char('x'),
            KeyCode::Backspace,
            KeyCode::Char('o'),
            KeyCode::Enter,
        ];
        assert_eq!(
            answer(&prompt(false), &keys),
            Some(Answer::Typed("no".into()))
        );
    }

    /// An empty field is not an answer, for the same reason Enter does not approve a write: it
    /// is the key most likely to be pressed out of habit.
    #[test]
    fn an_empty_field_is_not_an_answer() {
        let keys = [KeyCode::Char('o'), KeyCode::Enter, KeyCode::Enter];
        assert_eq!(answer(&prompt(false), &keys), None);
    }

    /// Escape from the field goes back to the list rather than out of the question, so a person
    /// who opened it by mistake has not lost the options.
    #[test]
    fn leaving_the_field_returns_to_the_options() {
        let keys = [
            KeyCode::Char('o'),
            KeyCode::Char('x'),
            KeyCode::Esc,
            KeyCode::Down,
            KeyCode::Enter,
        ];
        assert_eq!(answer(&prompt(false), &keys), Some(Answer::Chosen(vec![1])));
    }

    /// Declining must always be reachable, or a question could hold the session open.
    #[test]
    fn escape_declines() {
        assert_eq!(
            answer(&prompt(false), &[KeyCode::Esc]),
            Some(Answer::Declined)
        );
        assert_eq!(
            answer(&prompt(true), &[KeyCode::Esc]),
            Some(Answer::Declined)
        );
    }

    #[test]
    fn a_question_with_no_options_opens_the_field_at_once() {
        let bare = bravebot_core::ask::prompt(&Question::new(
            "Branch",
            "Which branch?",
            Vec::new(),
            false,
        ));
        assert_eq!(
            answer(
                &bare,
                &[KeyCode::Char('m'), KeyCode::Char('e'), KeyCode::Enter]
            ),
            Some(Answer::Typed("me".into()))
        );
    }

    /// With no list to fall back to, escape from the field is a decline rather than a dead end.
    #[test]
    fn escaping_a_question_with_no_options_declines() {
        let bare = bravebot_core::ask::prompt(&Question::new(
            "Branch",
            "Which branch?",
            Vec::new(),
            false,
        ));
        assert_eq!(answer(&bare, &[KeyCode::Esc]), Some(Answer::Declined));
    }

    /// A typed answer is bounded so the field cannot be pushed off the screen. The cap drops
    /// further keystrokes rather than truncating what is already there.
    #[test]
    fn a_typed_answer_is_bounded() {
        let question = one(&prompt(false));
        let mut picker = Picker::new(&question);
        picker.press(KeyCode::Char('o'));
        for _ in 0..(MAX_TYPED + 50) {
            picker.press(KeyCode::Char('a'));
        }
        match picker.press(KeyCode::Enter) {
            Step::Answered(given) => match given.first() {
                Some(Answer::Typed(text)) => assert_eq!(text.chars().count(), MAX_TYPED),
                other => panic!("the field did not answer: {other:?}"),
            },
            _ => panic!("the field did not answer"),
        }
    }

    #[test]
    fn the_question_and_every_option_are_drawn() {
        let screen = rendered(&prompt(false));
        for expected in [
            "Which cache layer?",
            "HTTP",
            "in front of the handler",
            "Query",
            "Neither",
        ] {
            assert!(screen.contains(expected), "{expected} is not on screen");
        }
    }

    /// The way out has to be visible. A person who cannot see how to skip will answer something
    /// rather than nothing, and the planner will take it as their view.
    #[test]
    fn the_keys_say_how_to_skip() {
        assert!(rendered(&prompt(false)).contains("esc skip"));
    }

    /// The way out must survive a narrow terminal. It may wrap, but it may not fall off the
    /// screen: a person who cannot see how to skip will answer something rather than nothing, and
    /// the planner will take it as their view.
    #[test]
    fn the_way_out_survives_a_narrow_terminal() {
        for multiple in [false, true] {
            let mut terminal = Terminal::new(TestBackend::new(48, 20)).expect("terminal");
            let question = one(&prompt(multiple));
            let mut picker = Picker::new(&question);
            terminal.draw(|frame| picker.draw(frame)).expect("drawn");

            let screen: String = terminal
                .backend()
                .buffer()
                .content()
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            assert!(screen.contains("esc"), "the escape hint is off screen");
            assert!(screen.contains("skip"), "the escape hint is off screen");
        }
    }

    /// A question that takes several answers has to say so, or the person picks one and the
    /// others are never considered.
    #[test]
    fn a_multiple_choice_question_shows_how_to_pick_several() {
        assert!(rendered(&prompt(true)).contains("pick any"));
        assert!(!rendered(&prompt(false)).contains("pick any"));
    }

    /// Space is offered on both kinds of question, since it now works on both.
    #[test]
    fn the_keys_offer_space_whatever_the_question() {
        assert!(rendered(&prompt(false)).contains("space"));
        assert!(rendered(&prompt(true)).contains("space"));
    }

    /// The tag is what tells one question from another when several arrive together, so it has
    /// to be on screen and above the sentence it labels.
    #[test]
    fn the_tag_is_drawn_above_the_question() {
        let rows = screen_rows(&prompt(false), 80, 24);
        let top = row_holding(&rows, "the agent is asking");
        assert_eq!(row_holding(&rows, "Cache layer"), top + 1, "{rows:?}");
        assert_eq!(
            row_holding(&rows, "Which cache layer?"),
            top + 2,
            "{rows:?}"
        );
    }

    /// A tag the model wrote long must not cost the person the sentence they have to answer.
    #[test]
    fn a_long_tag_is_shortened_rather_than_pushing_the_question_off_the_line() {
        let wordy = bravebot_core::ask::prompt(&Question::new(
            "An extremely long tag nobody could read at a glance",
            "Which cache layer?",
            vec![Choice::new("HTTP", None)],
            false,
        ));
        let rows = screen_rows(&wordy, 80, 24);
        assert!(
            rows.iter().any(|row| row.contains('\u{2026}')),
            "a long tag was not shortened: {rows:?}"
        );
        assert!(
            row_holding(&rows, "Which cache layer?") > 0,
            "the question was pushed off the box"
        );
    }

    /// Nothing is drawn for a question with no tag. An empty chip is a smear of colour the
    /// person has to work out the meaning of.
    #[test]
    fn a_question_with_no_tag_draws_no_chip() {
        let untagged = bravebot_core::ask::prompt(&Question::new(
            "",
            "Which cache layer?",
            vec![Choice::new("HTTP", None)],
            false,
        ));
        let rows = screen_rows(&untagged, 80, 24);
        assert_eq!(
            row_holding(&rows, "Which cache layer?"),
            row_holding(&rows, "the agent is asking") + 1,
            "an empty tag still took a line: {rows:?}"
        );
    }

    /// A list too long for the box must say what is missing. Silence would read as an option
    /// that was never offered.
    #[test]
    fn a_list_cut_short_says_so() {
        let many = bravebot_core::ask::prompt(&Question::new(
            "File",
            "Which file?",
            (0..60)
                .map(|i| Choice::new(format!("file-{i}.rs"), None))
                .collect(),
            false,
        ));
        assert!(rendered(&many).contains("more, use the arrow keys"));
    }

    /// A detail belongs under its label, not beside it. Beside it, a long explanation is pushed
    /// off the edge of the box or wraps into the next option and reads as part of it.
    #[test]
    fn an_option_detail_sits_on_its_own_line_beneath_the_label() {
        let rows = screen_rows(&prompt(false), 80, 24);
        let label = row_holding(&rows, "HTTP");
        let detail = row_holding(&rows, "in front of the handler");

        assert_eq!(
            detail,
            label + 1,
            "the detail is not on the line directly beneath its label"
        );
        assert!(
            !rows[label].contains("in front of the handler"),
            "the detail is still beside the label: {}",
            rows[label]
        );
    }

    /// Aligned under the label rather than at the margin, so the pair reads as one option.
    #[test]
    fn a_detail_is_indented_to_line_up_with_its_label() {
        let rows = screen_rows(&prompt(false), 80, 24);
        let label = &rows[row_holding(&rows, "HTTP")];
        let detail = &rows[row_holding(&rows, "in front of the handler")];

        assert_eq!(
            column_of(label, "HTTP"),
            column_of(detail, "in front of the handler"),
            "the detail does not line up with its label"
        );
    }

    /// With a second line under each option, unspaced options read as twice as many options.
    #[test]
    fn options_carrying_details_are_spaced_apart() {
        let rows = screen_rows(&prompt(false), 80, 24);
        let detail = row_holding(&rows, "in front of the handler");
        assert_eq!(
            row_holding(&rows, "Query"),
            detail + 2,
            "the next option runs straight into the detail above it"
        );
    }

    /// And a list with nothing to explain stays compact: blank lines between bare options would
    /// waste the height a long list needs.
    #[test]
    fn options_without_details_are_not_spaced_apart() {
        let bare = bravebot_core::ask::prompt(&Question::new(
            "Which",
            "Which?",
            vec![Choice::new("One", None), Choice::new("Two", None)],
            false,
        ));
        let rows = screen_rows(&bare, 80, 24);
        assert_eq!(
            row_holding(&rows, "Two"),
            row_holding(&rows, "One") + 1,
            "bare options were spaced apart"
        );
    }

    /// The detail is drawn dimmed, so the eye lands on the options rather than the explanations.
    #[test]
    fn a_detail_is_drawn_dimmer_than_its_label() {
        let _held = theme::exclusive();
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).expect("terminal");
        let question = prompt(false);
        let asking = one(&question);
        let mut picker = Picker::new(&asking);
        terminal.draw(|frame| picker.draw(frame)).expect("drawn");
        let buffer = terminal.backend().buffer().clone();

        let rows = screen_rows(&question, 80, 24);
        let y = row_holding(&rows, "in front of the handler") as u16;
        let x = column_of(&rows[y as usize], "in front of the handler") as u16;
        assert_eq!(buffer[(x, y)].symbol(), "i", "not the start of the detail");
        assert_eq!(buffer[(x, y)].fg, theme::muted());
    }

    /// Eight options whose labels are each long enough to wrap at 80 columns, which is an
    /// ordinary sentence a planner writes rather than a pathological string.
    fn wrapping_labels() -> Prompt {
        bravebot_core::ask::prompt(&Question::new(
            "Cache layer",
            "Which approach should I take?",
            (0..8)
                .map(|i| Choice::new(format!("Option {i}: refactor the cache layer to use a bounded LRU, keep the existing interface, and add a metrics hook so the hit rate is visible"), None))
                .collect(),
            false,
        ))
    }

    /// The question sentence is one line and several rows, and the room kept for what sits below
    /// the list has to allow for the rows. Counted as one line, the list is given the two rows
    /// the sentence took, and the line saying how to answer is drawn past the bottom border.
    #[test]
    fn a_question_sentence_that_wraps_keeps_the_room_it_takes() {
        let long = bravebot_core::ask::prompt(&Question::new(
            "Cache layer",
            "Which of these approaches should I take, bearing in mind that the interface is public and the hit rate is something we would like to be able to watch afterwards?",
            (0..60)
                .map(|i| Choice::new(format!("file-{i}.rs"), None))
                .collect(),
            false,
        ));
        let rows = screen_rows(&long, 80, 24);
        assert!(
            rows.iter().any(|row| row.contains("esc")),
            "the keys were pushed off the box by the wrapped question:\n{}",
            rows.join("\n")
        );
        assert!(
            rows.iter()
                .any(|row| row.contains("more, use the arrow keys")),
            "the list was cut short without saying so:\n{}",
            rows.join("\n")
        );
    }

    /// A list the box has room for is drawn whole, wherever the cursor is in it. Scrolled
    /// against an estimate of how many options fit, one wrapping label makes the estimate stand
    /// for every row, and moving to the end of a list that fitted comfortably hides the start of
    /// it behind a count of options that were never cut.
    #[test]
    fn a_list_the_box_has_room_for_is_not_scrolled() {
        let mixed = bravebot_core::ask::prompt(&Question::new(
            "Cache layer",
            "Which approach should I take?",
            vec![
                Choice::new("alpha.rs", None),
                Choice::new("beta.rs", None),
                Choice::new(
                    "a label long enough to wrap onto a second row of the box, which is an ordinary sentence",
                    None,
                ),
                Choice::new("delta.rs", None),
                Choice::new("epsilon.rs", None),
            ],
            false,
        ));
        let rows = rows_after(&one(&mixed), &[KeyCode::Down; 4], 80, 24);
        assert!(
            rows.iter().any(|row| row.contains("alpha.rs")),
            "the list scrolled although the box had room for all of it:\n{}",
            rows.join("\n")
        );
        assert!(
            !rows
                .iter()
                .any(|row| row.contains("more, use the arrow keys")),
            "options were reported hidden that the box had room for:\n{}",
            rows.join("\n")
        );
    }

    /// The field is one line and several rows once a sentence has been typed into it, and the
    /// room kept below the list has to allow for the rows. Counted as one line, what a person
    /// types pushes the only hint saying how to leave the field off the bottom of the box.
    #[test]
    fn a_field_that_wraps_keeps_its_own_keys_on_screen() {
        let many = bravebot_core::ask::prompt(&Question::new(
            "File",
            "Which file?",
            (0..20)
                .map(|i| Choice::new(format!("file-{i}.rs"), None))
                .collect(),
            false,
        ));
        let mut keys = vec![KeyCode::Char('o')];
        keys.extend([KeyCode::Char('x'); 140]);
        let rows = rows_after(&one(&many), &keys, 80, 24);
        assert!(
            rows.iter().any(|row| row.contains("back to the options")),
            "the way out of the field was pushed off the box by what was typed into it:\n{}",
            rows.join("\n")
        );
    }

    /// The option under the cursor has to be on screen, or Enter answers with something the
    /// person cannot read. The list is fitted a line shorter once anything is hidden, to make
    /// room for the line saying so, and an estimate that does not allow for that line scrolls
    /// the list one option short of the one being moved onto.
    #[test]
    fn the_option_under_the_cursor_is_drawn_at_the_end_of_a_long_list() {
        let many = bravebot_core::ask::prompt(&Question::new(
            "File",
            "Which file?",
            (0..60)
                .map(|i| Choice::new(format!("file-{i}.rs"), None))
                .collect(),
            false,
        ));
        let rows = rows_after(&one(&many), &[KeyCode::Down; 59], 80, 24);
        assert!(
            rows.iter().any(|row| row.contains("file-59.rs")),
            "the last option is off the box after moving onto it:\n{}",
            rows.join("\n")
        );
    }

    /// A label long enough to wrap costs two rows of the box, and the budget has to count them.
    /// Counted as one apiece, eight options are fitted into a box with room for six and the last
    /// two are drawn past the bottom border: options the routing gate approved, which the planner
    /// is told the person was shown, and which nothing on screen accounts for.
    #[test]
    fn options_whose_labels_wrap_are_fitted_by_the_rows_they_draw() {
        let rows = screen_rows(&wrapping_labels(), 80, 24);
        assert!(
            rows.iter()
                .any(|row| row.contains("more, use the arrow keys")),
            "the list was cut short without saying so:\n{}",
            rows.join("\n")
        );
        assert!(
            rows.iter().any(|row| row.contains(own_words())),
            "the free-text row was pushed off the box:\n{}",
            rows.join("\n")
        );
        assert!(
            rows.iter().any(|row| row.contains("esc")),
            "the keys were pushed off the box:\n{}",
            rows.join("\n")
        );
    }

    /// Scrolling is driven by the same count, so a cursor moved past the last drawn option has to
    /// bring it into view. Estimated from unwrapped labels the estimate covers the whole list, the
    /// offset never moves, and the cursor leaves the screen with the option it is on.
    #[test]
    fn a_wrapping_list_scrolls_to_the_option_under_the_cursor() {
        let rows = rows_after(&one(&wrapping_labels()), &[KeyCode::Down; 7], 80, 24);
        assert!(
            rows.iter().any(|row| row.contains("Option 7:")),
            "the option under the cursor is off the box:\n{}",
            rows.join("\n")
        );
        assert!(
            rows.iter().any(|row| row.contains('\u{203a}')),
            "the cursor is off the box:\n{}",
            rows.join("\n")
        );
    }

    /// A tall option list still has to leave room for the keys. If the height of the details were
    /// not counted, the last options would be drawn over the line that says how to answer.
    #[test]
    fn a_detailed_list_still_leaves_room_for_the_keys() {
        let many = bravebot_core::ask::prompt(&Question::new(
            "File",
            "Which file?",
            (0..40)
                .map(|i| Choice::new(format!("file-{i}.rs"), Some(format!("the {i}th one"))))
                .collect(),
            false,
        ));
        let rows = screen_rows(&many, 80, 24);
        assert!(
            rows.iter().any(|row| row.contains("esc")),
            "the keys were pushed off the box by the option list"
        );
        assert!(
            rows.iter()
                .any(|row| row.contains("more, use the arrow keys")),
            "the list was cut short without saying so"
        );
    }
    /// A plan of `steps` numbered lines under a heading, written the way a planner writes one.
    fn long_plan(steps: usize) -> Prompt {
        let mut plan = String::from("Add a cache layer.\n## Steps\n");
        for i in 0..steps {
            plan.push_str(&format!(
                "- step {i:02}. edit `src/cache.rs` and **test** it\n"
            ));
        }
        bravebot_core::ask::prompt(&bravebot_agent::plan_approval::question(&plan, true))
    }

    /// Every choice of the plan prompt and the keys stay on screen however long the plan is
    /// (MODE-14). The regression it rejects is the question being given its rows before the
    /// options, which pushes "keep planning", the free-text row and the way out past the bottom
    /// border of the box.
    #[test]
    fn a_long_plan_leaves_every_choice_and_the_keys_on_screen() {
        let rows = screen_rows(&long_plan(60), 80, 24);
        let screen = rows.join("\n");
        for label in [
            t!(agent_plan_approval_accept_edits),
            t!(agent_plan_approval_ask),
            t!(agent_plan_approval_auto),
            t!(agent_plan_approval_keep_planning),
        ] {
            assert!(screen.contains(label), "{label} is off the box:\n{screen}");
        }
        assert!(
            screen.contains("esc"),
            "the way out is off the box:\n{screen}"
        );
        // The hints name the scroll key and still fit one line, and the way out survives a narrow
        // terminal, with a plan as long as this one.
        let rows = screen_rows(&long_plan(60), 72, 20);
        let keys = row_holding(&rows, "esc");
        assert!(
            rows[keys].contains("skip") && rows[keys].contains("PgDn"),
            "the hints do not name the scroll key on one line:\n{}",
            rows.join("\n")
        );
        // A terminal too short for the options themselves scrolls them, as any list does, and
        // says so: the way out and the count of hidden choices stay on screen.
        let narrow = screen_rows(&long_plan(60), 48, 20).join("\n");
        assert!(
            narrow.contains("esc") && narrow.contains("more, use the arrow keys"),
            "a narrow terminal loses the way out or hides choices without saying so:\n{narrow}"
        );
    }

    /// The question keeps the lines it was written in, and its markdown is drawn as styling. The
    /// regression it rejects is the whole question drawn as one line, which runs a heading on from
    /// the sentence before it and shows the `##`, `**` and backticks as written.
    #[test]
    fn a_plan_keeps_its_line_breaks_and_draws_its_markdown() {
        let rows = screen_rows(&long_plan(2), 80, 40);
        let screen = rows.join("\n");
        assert!(
            !rows
                .iter()
                .any(|row| row.contains("## ") || row.contains("**")),
            "markdown markers are drawn as written:\n{screen}"
        );
        let first = row_holding(&rows, "Add a cache layer.");
        assert!(
            !rows[first].contains("Steps"),
            "the heading runs on from the line before it:\n{screen}"
        );
        assert!(
            rows.iter()
                .any(|row| row.contains("Steps") && !row.contains("cache")),
            "the heading is not on a row of its own:\n{screen}"
        );
        assert!(
            rows.iter()
                .any(|row| row.contains("- step 01. edit src/cache.rs and test it")),
            "a list item is not on a row of its own with its markers styled:\n{screen}"
        );
    }

    /// A question taller than the box scrolls with PgDn and PgUp, and says how much of it is
    /// hidden. The regressions it rejects are a body that never scrolls, so the end of the plan
    /// cannot be read before approving it, and a cut with nothing on screen saying so.
    #[test]
    fn page_keys_scroll_a_long_question_to_its_last_line_and_back() {
        let asking = one(&long_plan(60));
        let start = rows_after(&asking, &[], 80, 24).join("\n");
        assert!(
            !start.contains("step 59."),
            "the whole plan fitted:\n{start}"
        );
        assert!(
            start.contains("more lines"),
            "nothing says the plan is cut:\n{start}"
        );
        let end = rows_after(&asking, &[KeyCode::PageDown; 80], 80, 24).join("\n");
        assert!(
            end.contains("step 59."),
            "the last line of the plan cannot be reached:\n{end}"
        );
        assert!(
            end.contains(t!(agent_plan_approval_keep_planning)),
            "scrolling the plan took a choice off the box:\n{end}"
        );
        let mut keys = vec![KeyCode::PageDown; 80];
        keys.extend([KeyCode::PageUp; 80]);
        let back = rows_after(&asking, &keys, 80, 24).join("\n");
        assert!(
            back.contains("Add a cache layer."),
            "PgUp does not return to the start of the plan:\n{back}"
        );
    }

    /// The count after `prefix` on the row that holds `needle`, as the cut question's indicator
    /// draws it.
    fn count_in(screen: &str, needle: &str, prefix: &str) -> Option<usize> {
        let row = screen.lines().find(|row| row.contains(needle))?;
        let rest = &row[row.find(prefix)? + prefix.len()..];
        rest.split_whitespace().next()?.parse().ok()
    }

    /// The line saying how much of a cut question is hidden counts what is below the rows on
    /// screen at the current scroll, and once the end is on screen it stops saying more is below.
    /// The regression it rejects is a count fixed at what the top of the plan hides, which still
    /// says that many more lines after the person has scrolled to the end.
    #[test]
    fn the_cut_question_says_how_much_is_below_where_it_is_scrolled() {
        let asking = one(&long_plan(60));
        let top = rows_after(&asking, &[], 80, 24).join("\n");
        let below_top = count_in(&top, "more lines below", "… ")
            .unwrap_or_else(|| panic!("the top of the plan does not say what is below:\n{top}"));
        let part = rows_after(&asking, &[KeyCode::PageDown], 80, 24).join("\n");
        let below_part = count_in(&part, "more lines below", "… ")
            .unwrap_or_else(|| panic!("part-way through says nothing is below:\n{part}"));
        assert!(
            below_part > 0 && below_part < below_top,
            "one page down still counts {below_part} of {below_top} rows below:\n{part}"
        );
        let end = rows_after(&asking, &[KeyCode::PageDown; 80], 80, 24).join("\n");
        assert!(
            !end.contains("below"),
            "the end of the plan is on screen and something is still said to be below:\n{end}"
        );
        assert_eq!(
            count_in(&end, "lines above", "end, "),
            Some(below_top),
            "the end does not count the rows above it as the top counted them below:\n{end}"
        );
    }

    /// A fenced block in a question is code, and its lines are drawn as written. The regression it
    /// rejects is inline markdown applied inside the block, which drops the `*` and `**` of the
    /// code and shows the person something other than what the planner wrote there.
    #[test]
    fn a_fenced_block_in_a_question_is_drawn_as_written() {
        let plan = "Run this:\n```\nlet area = w*h*2; // **not bold**\n```\nThen **test** it.";
        let rows = screen_rows(
            &bravebot_core::ask::prompt(&bravebot_agent::plan_approval::question(plan, false)),
            80,
            24,
        );
        let screen = rows.join("\n");
        assert!(
            screen.contains("let area = w*h*2; // **not bold**"),
            "a line of the fenced block was styled as markdown:\n{screen}"
        );
        assert!(
            screen.contains("Then test it.") && !screen.contains("**test**"),
            "the line after the block was not styled:\n{screen}"
        );
    }

    /// Every character of a question is on screen but the emphasis, heading and code markers it
    /// styles (ASK-1), including where a marker sits inside a link's target, an address, a path or a
    /// word. The regression it rejects is the question styled by the transcript's matcher alone,
    /// which takes the `_` and `*` out of `https://example.test/_v2_/a*b*c` and draws the person a
    /// place other than the one the gate checked.
    #[test]
    fn every_character_of_a_question_is_drawn_but_the_markers_it_styles() {
        let written = [
            "[guide](https://example.test/_v2_/a*b*c)",
            "<https://example.test/__x__>",
            "https://example.test/`q`/a",
            "src/__init__.py",
            "foo**bar**baz",
            r"\*not emphasis\*",
            "#123",
            "<b>raw</b>",
            "~~struck~~",
            "**unbalanced",
            "`one",
        ];
        let mut plan = String::from("## Check these\n");
        for line in written {
            plan.push_str(&format!("- {line} ok\n"));
        }
        plan.push_str("Then **test** it.\n");
        let rows = screen_rows(
            &bravebot_core::ask::prompt(&bravebot_agent::plan_approval::question(&plan, false)),
            100,
            40,
        );
        let screen = rows.join("\n");
        for line in written {
            assert!(
                screen.contains(&format!("- {line} ok")),
                "{line:?} is not drawn as written:\n{screen}"
            );
        }
        assert!(
            screen.contains("Check these")
                && !screen.contains("## ")
                && screen.contains("Then test it."),
            "the heading or the emphasis is not styled:\n{screen}"
        );
    }

    /// A question too tall for the box still shows where it stands in the series and how to skip
    /// it, and the skip moves on to the next question (ASK-6). The regression it rejects is the
    /// question taking the rows the keys need, so the way out of a long question is off the box.
    #[test]
    fn a_long_question_in_a_series_keeps_its_place_and_its_way_out() {
        let asking = Asking {
            prompts: vec![long_plan(60), platforms()],
            ..Default::default()
        };
        let rows = rows_after(&asking, &[], 80, 24);
        let screen = rows.join("\n");
        assert!(
            screen.contains("(1 of 2)"),
            "the position is off the box:\n{screen}"
        );
        assert!(
            screen.contains("esc skip"),
            "the way out is off the box:\n{screen}"
        );
        let later = rows_after(&asking, &[KeyCode::Esc], 80, 24).join("\n");
        assert!(
            later.contains("(2 of 2)") && later.contains("Which platforms?"),
            "skipping the long question did not move on:\n{later}"
        );
    }

    /// The hint line must fit the box it is drawn in. Wrapped onto a second line it reads as two
    /// half-hints, and the keys are what a person scans when they do not know what to press.
    #[test]
    fn the_keys_fit_on_one_line() {
        for multiple in [false, true] {
            let rows = screen_rows(&prompt(multiple), 72, 20);
            let line = row_holding(&rows, "esc");
            assert!(
                rows[line].contains("skip"),
                "the hints wrapped onto a second line: {}",
                rows[line]
            );
        }
    }
    /// A person who opens the field must be able to see how to get out of it. Drawing the field
    /// with no keys at all leaves them with a cursor and no idea what escape does.
    #[test]
    fn the_field_shows_its_own_keys() {
        let question = one(&prompt(false));
        let mut picker = Picker::new(&question);
        picker.press(KeyCode::Char('o'));

        let mut terminal = Terminal::new(TestBackend::new(80, 24)).expect("terminal");
        terminal.draw(|frame| picker.draw(frame)).expect("drawn");
        let screen: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect();

        assert!(
            screen.contains("enter"),
            "the field does not say how to answer"
        );
        assert!(
            screen.contains("back to the options"),
            "no way back is offered"
        );
    }

    /// And where there were no options to go back to, escape leaves the question, so the hint has
    /// to say that instead of offering a list that is not there.
    #[test]
    fn a_field_with_no_options_behind_it_offers_to_skip() {
        let bare = one(&bravebot_core::ask::prompt(&Question::new(
            "Branch",
            "Which branch?",
            Vec::new(),
            false,
        )));
        let mut picker = Picker::new(&bare);

        let mut terminal = Terminal::new(TestBackend::new(80, 24)).expect("terminal");
        terminal.draw(|frame| picker.draw(frame)).expect("drawn");
        let screen: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect();

        assert!(screen.contains("skip the question"));
        assert!(!screen.contains("back to the options"));
    }

    /// A question too tall for the box with the free-text field open scrolls with PgDn, its hints
    /// name PgDn, and the way out stays on screen once a typed answer wraps onto several rows
    /// (ASK-1). A question with no options opens the field at once. The regression it rejects is
    /// the box fitted with the typed line counted as one row, so a person typing a long answer
    /// pushes the field's own keys, and with them `esc`, off the bottom of the box.
    #[test]
    fn a_long_question_with_the_field_open_scrolls_and_keeps_its_way_out() {
        let mut plan = String::from("Add a cache layer.\n## Steps\n");
        for i in 0..60 {
            plan.push_str(&format!("- step {i:02}. edit src/cache.rs and test it\n"));
        }
        let asking = one(&bravebot_core::ask::prompt(&Question::new(
            "Plan",
            &plan,
            Vec::new(),
            false,
        )));
        let start = rows_after(&asking, &[], 80, 24);
        let keys = row_holding(&start, "skip the question");
        assert!(
            start[keys].contains("PgDn") && start[keys].contains("esc"),
            "the field's hints do not name the scroll key:\n{}",
            start.join("\n")
        );
        let start = start.join("\n");
        assert!(
            !start.contains("step 59.") && start.contains("more lines below"),
            "the question is not cut, or the cut is not said:\n{start}"
        );
        let end = rows_after(&asking, &[KeyCode::PageDown; 80], 80, 24).join("\n");
        assert!(
            end.contains("step 59.") && end.contains("esc skip the question"),
            "PgDn does not reach the last line with the field open:\n{end}"
        );
        // An answer of 300 characters wraps onto four rows of an 80-column box.
        let mut typed = vec![KeyCode::Char('x'); 300];
        typed.extend([KeyCode::PageDown; 80]);
        let rows = rows_after(&asking, &typed, 80, 24);
        let screen = rows.join("\n");
        assert!(
            screen.contains("esc skip the question") && screen.contains("PgDn"),
            "a wrapping answer pushed the field's keys off the box:\n{screen}"
        );
        assert!(
            screen.contains("step 59."),
            "typing in the field stopped the question scrolling:\n{screen}"
        );
        assert!(
            screen.matches('x').count() >= 300,
            "the typed answer is not drawn whole:\n{screen}"
        );
    }

    /// What the session said beside the work, oldest first.
    fn said(session: &Session) -> Vec<String> {
        session
            .transcript
            .iter()
            .filter(|entry| entry.speaker == crate::state::Speaker::System)
            .map(|entry| entry.text.clone())
            .collect()
    }

    /// ASK-8 as the main loop reaches it. The picker is drawn by `ask`, so a stand-in that records
    /// what it was shown is what tells a series put whole from one put only for what is left.
    #[test]
    fn a_question_the_person_answered_is_not_drawn_again() {
        let mut session = Session::new(".");
        let asking = one(&prompt(false));

        let first = put(&mut session, &asking, |shown| {
            assert_eq!(shown, &asking, "the first time the question is drawn whole");
            vec![Answer::Chosen(vec![1])]
        });
        let again = put(&mut session, &asking, |shown| {
            assert!(
                shown.prompts.is_empty(),
                "a question answered before was drawn again: {shown:?}"
            );
            Vec::new()
        });

        assert_eq!(first, vec![Answer::Chosen(vec![1])]);
        assert_eq!(again, first, "the remembered answer was not handed back");
    }

    /// Said once per question answered from memory, so a reused answer is not mistaken for a
    /// question that was never put.
    #[test]
    fn an_answer_reused_from_memory_is_said_to_have_been_given_already() {
        let mut session = Session::new(".");
        let asking = one(&prompt(false));
        put(&mut session, &asking, |_| vec![Answer::Declined]);
        assert!(said(&session).is_empty(), "the first asking said something");

        put(&mut session, &asking, |_| Vec::new());

        assert_eq!(
            said(&session),
            vec![t!(session_answered_already, question = "Which cache layer?").to_string()]
        );
    }

    /// The questions still open are the only ones drawn, and every answer keeps the place of the
    /// question it belongs to, whichever of them were remembered.
    #[test]
    fn a_series_with_some_questions_settled_draws_only_the_rest() {
        let mut session = Session::new(".");
        put(&mut session, &one(&platforms()), |_| {
            vec![Answer::Chosen(vec![0, 1])]
        });

        let both = Asking {
            prompts: vec![prompt(false), platforms()],
            ..Default::default()
        };
        let given = put(&mut session, &both, |shown| {
            assert_eq!(
                shown.prompts,
                vec![prompt(false)],
                "the settled one was drawn"
            );
            vec![Answer::Typed("neither".into())]
        });

        assert_eq!(
            given,
            vec![Answer::Typed("neither".into()), Answer::Chosen(vec![0, 1])]
        );
    }

    /// A picker that could not draw, or lost the keyboard, answers nothing. The question was not
    /// put to the person, so it is not remembered as skipped and is drawn when asked again.
    #[test]
    fn a_question_the_picker_left_unanswered_is_drawn_again() {
        let mut session = Session::new(".");
        let asking = one(&prompt(false));

        let first = put(&mut session, &asking, |_| Vec::new());
        let mut drawn = 0;
        put(&mut session, &asking, |shown| {
            drawn = shown.prompts.len();
            vec![Answer::Chosen(vec![0])]
        });

        assert_eq!(first, vec![Answer::Declined]);
        assert_eq!(drawn, 1, "a question nobody was asked was not drawn again");
    }

    /// ASK-8, ASK-9: a question closed on the clock is not remembered. A person who was away said
    /// nothing, so a planner asking it again is asking for the first time, and a remembered "no
    /// answer" would be given back in their place. What was answered beside it is remembered, and
    /// the transcript says a question was closed so the person who returns can see it.
    #[test]
    fn a_question_closed_on_the_clock_is_asked_again_and_the_one_beside_it_is_remembered() {
        let both = Asking {
            prompts: vec![prompt(false), platforms()],
            ..Default::default()
        };

        let mut session = Session::new(".");
        session.adopt_ask_idle(Some(90));
        let given = put(&mut session, &both, |_| {
            vec![Answer::Chosen(vec![0]), Answer::TimedOut]
        });
        assert_eq!(given, vec![Answer::Chosen(vec![0]), Answer::TimedOut]);
        assert!(
            said(&session).contains(&t!(session_question_timed_out, seconds = 90).to_string()),
            "{:?}",
            said(&session)
        );

        let mut drawn = Vec::new();
        put(&mut session, &both, |shown| {
            drawn = shown.prompts.clone();
            vec![Answer::Declined]
        });
        assert_eq!(
            drawn,
            vec![platforms()],
            "the question nobody answered was not put again, or the one answered was"
        );

        let mut brief = Session::new(".");
        brief.adopt_ask_idle(Some(1));
        put(&mut brief, &both, |_| {
            vec![Answer::TimedOut, Answer::TimedOut]
        });
        let said_once = said(&brief).join("\n");
        assert!(
            said_once.contains("after 1 second with"),
            "a single second was counted as seconds: {said_once}"
        );

        let mut settled = Session::new(".");
        settled.adopt_ask_idle(Some(90));
        put(&mut settled, &both, |_| {
            vec![Answer::Chosen(vec![0]), Answer::Declined]
        });
        assert!(
            said(&settled).is_empty(),
            "a series nobody was late for said it had been closed"
        );
    }

    /// A question that differs in its tag is another question, and is drawn.
    #[test]
    fn a_question_that_differs_in_its_tag_is_drawn_though_the_sentence_was_answered() {
        let mut session = Session::new(".");
        put(&mut session, &one(&prompt(false)), |_| {
            vec![Answer::Chosen(vec![0])]
        });
        let retagged = bravebot_core::ask::prompt(&Question::new(
            "Caching",
            "Which cache layer?",
            vec![
                Choice::new("HTTP", Some("in front of the handler".into())),
                Choice::new("Query", None),
                Choice::new("Neither", None),
            ],
            false,
        ));

        let mut drawn = 0;
        put(&mut session, &one(&retagged), |shown| {
            drawn = shown.prompts.len();
            vec![Answer::Declined]
        });

        assert_eq!(drawn, 1);
    }

    /// A terminal and a clock that run on a script instead of a person: what arrives, and at what
    /// time since the questions were put. Waiting past the last thing scripted with no limit would
    /// never end, which is reported as a failure rather than a hang.
    struct Scripted {
        started: Instant,
        elapsed: Duration,
        arriving: std::collections::VecDeque<(u64, Event)>,
        /// How long the loop is held up between the time it starts and the first time it looks
        /// at the clock again, as a process that was stopped or starved would be.
        stall: Duration,
        readings: usize,
    }

    impl Scripted {
        fn new(arriving: Vec<(u64, Event)>) -> Self {
            Self {
                started: Instant::now(),
                elapsed: Duration::ZERO,
                arriving: arriving.into(),
                stall: Duration::ZERO,
                readings: 0,
            }
        }

        fn stalled_for(mut self, stall: Duration) -> Self {
            self.stall = stall;
            self
        }
    }

    impl Events for Scripted {
        fn now(&mut self) -> Instant {
            self.readings += 1;
            if self.readings == 2 {
                self.elapsed += self.stall;
            }
            self.started + self.elapsed
        }

        fn next(&mut self, within: Option<Duration>) -> io::Result<Option<Event>> {
            let limit = within.map(|within| self.elapsed + within);
            let due = self
                .arriving
                .front()
                .map(|(at, _)| Duration::from_secs(*at));
            match (due, limit) {
                (Some(at), limit) if limit.is_none_or(|limit| at <= limit) => {
                    self.elapsed = self.elapsed.max(at);
                    Ok(self.arriving.pop_front().map(|(_, event)| event))
                }
                (_, Some(limit)) => {
                    self.elapsed = limit;
                    Ok(None)
                }
                (_, None) => Err(io::Error::other("waiting with nothing left to arrive")),
            }
        }
    }

    fn pressed(code: KeyCode) -> Event {
        Event::Key(event::KeyEvent::new(code, event::KeyModifiers::NONE))
    }

    /// The answers a series ends with when `arriving` happens and the picker waits `idle`, and how
    /// long it had been going when it ended.
    fn waited(
        asking: &Asking,
        idle: Option<u64>,
        arriving: Vec<(u64, Event)>,
    ) -> (Vec<Answer>, Duration) {
        waited_after_a_stall(asking, idle, arriving, Duration::ZERO)
    }

    fn waited_after_a_stall(
        asking: &Asking,
        idle: Option<u64>,
        arriving: Vec<(u64, Event)>,
        stall: Duration,
    ) -> (Vec<Answer>, Duration) {
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).expect("terminal");
        let mut picker = Picker::new(asking);
        let mut events = Scripted::new(arriving).stalled_for(stall);
        let given = converse(
            &mut terminal,
            &mut picker,
            idle.map(Duration::from_secs),
            &mut events,
        );
        (given, events.elapsed)
    }

    fn three_questions() -> Asking {
        Asking {
            prompts: vec![prompt(false), platforms(), prompt(false)],
            ..Default::default()
        }
    }

    /// ASK-9: the question on screen and the ones behind it close with no answer, and the answer
    /// already given stays. The time runs from the last key, so it ends a whole `idle` after the
    /// answer to the first question and not after the questions were put.
    #[test]
    fn a_series_left_alone_closes_from_the_question_on_screen_and_keeps_what_was_answered() {
        let (given, ended) = waited(
            &three_questions(),
            Some(60),
            vec![(10, pressed(KeyCode::Enter))],
        );
        assert_eq!(
            given,
            vec![Answer::Chosen(vec![0]), Answer::TimedOut, Answer::TimedOut]
        );
        assert_eq!(ended, Duration::from_secs(70));
    }

    /// Any key press restarts the time, not only the one that answers. A person who is scrolling
    /// the options is there, and closing the question under them is what the setting is not for.
    #[test]
    fn a_key_that_answers_nothing_still_restarts_the_time() {
        let (given, ended) = waited(
            &one(&prompt(false)),
            Some(60),
            vec![
                (50, pressed(KeyCode::Down)),
                (100, pressed(KeyCode::Down)),
                (150, pressed(KeyCode::Enter)),
            ],
        );
        assert_eq!(given, vec![Answer::Chosen(vec![2])]);
        assert_eq!(ended, Duration::from_secs(150));
    }

    /// Nothing but a key press is somebody at the keyboard. A change of size or the terminal being
    /// left is reported to the picker and leaves the time running.
    #[test]
    fn an_event_that_is_not_a_key_press_does_not_restart_the_time() {
        let (given, ended) = waited(
            &one(&prompt(false)),
            Some(60),
            vec![(30, Event::Resize(80, 24)), (50, Event::FocusLost)],
        );
        assert_eq!(given, vec![Answer::TimedOut]);
        assert_eq!(ended, Duration::from_secs(60));
    }

    /// With no time set a question waits however long it takes, so the setting is the only thing
    /// that closes one. A picker that carried a time of its own would close this one.
    #[test]
    fn with_no_time_set_a_question_waits_for_as_long_as_it_takes() {
        let (given, ended) = waited(
            &one(&prompt(false)),
            None,
            vec![(3 * 24 * 60 * 60, pressed(KeyCode::Enter))],
        );
        assert_eq!(given, vec![Answer::Chosen(vec![0])]);
        assert_eq!(ended, Duration::from_secs(3 * 24 * 60 * 60));
    }

    /// What was marked or typed and never confirmed is not an answer. Reporting it would hand the
    /// planner a reply the person did not give, which is the thing the time out exists to avoid.
    #[test]
    fn marks_and_half_typed_words_are_not_an_answer_when_the_time_runs_out() {
        let (marked, _) = waited(
            &one(&prompt(true)),
            Some(60),
            vec![
                (1, pressed(KeyCode::Char(' '))),
                (2, pressed(KeyCode::Down)),
                (3, pressed(KeyCode::Char(' '))),
            ],
        );
        assert_eq!(marked, vec![Answer::TimedOut]);

        let (typed, _) = waited(
            &one(&prompt(false)),
            Some(60),
            vec![
                (1, pressed(KeyCode::Char('o'))),
                (2, pressed(KeyCode::Char('h'))),
                (3, pressed(KeyCode::Char('i'))),
            ],
        );
        assert_eq!(typed, vec![Answer::TimedOut]);
    }

    /// A key pressed inside the time is an answer even when the loop reached it late, as a process
    /// that was stopped and resumed does. Without one waiting, the same stall is the time running
    /// out. Rejects: a deadline honoured before the keys already queued are read.
    #[test]
    fn a_key_waiting_when_the_loop_runs_late_is_still_an_answer() {
        let stall = Duration::from_secs(100);
        let (given, _) = waited_after_a_stall(
            &one(&prompt(false)),
            Some(60),
            vec![(50, pressed(KeyCode::Enter))],
            stall,
        );
        assert_eq!(given, vec![Answer::Chosen(vec![0])]);

        let (given, _) = waited_after_a_stall(&one(&prompt(false)), Some(60), Vec::new(), stall);
        assert_eq!(given, vec![Answer::TimedOut]);
    }

    /// A key that arrives in the last moment is an answer, so a person who presses it as the time
    /// is up is not told they were away.
    #[test]
    fn a_key_arriving_as_the_time_is_up_is_still_an_answer() {
        let (given, _) = waited(
            &one(&prompt(false)),
            Some(60),
            vec![(60, pressed(KeyCode::Enter))],
        );
        assert_eq!(given, vec![Answer::Chosen(vec![0])]);
    }

    /// An MCP server's request for input as the agent puts it: a text field with a default that the
    /// server requires, and the question that sends or declines. The words are the server's.
    fn a_servers_form(required: bool, default: Option<&str>) -> Asking {
        let field = Prompt {
            header: "Account".into(),
            question: "Which account?\nThe one to bill".into(),
            rows: Vec::new(),
            multiple: false,
            key: "mcp elicitation 0".into(),
        };
        let send = Prompt {
            header: "weather asked for input".into(),
            question: "Send these answers to weather?".into(),
            rows: vec![
                Row {
                    index: 0,
                    label: "Send them".into(),
                    detail: None,
                },
                Row {
                    index: 1,
                    label: "Decline: tell the server no".into(),
                    detail: None,
                },
            ],
            multiple: false,
            key: "mcp elicitation 1".into(),
        };
        Asking {
            prompts: vec![field, send],
            closes_when_idle: false,
            server: Some(bravebot_core::ask::ServerForm {
                alias: "weather".into(),
                closes_after: Duration::from_secs(300),
                defaults: vec![default.map(str::to_string), None],
                required: vec![required, false],
                numbers: vec![false, false],
                opening: None,
                confirms: true,
            }),
        }
    }

    /// A server's form whose one field starts with `default`, as the agent puts it.
    fn a_servers_field_starting_with(default: &str) -> Asking {
        a_servers_form(false, Some(default))
    }

    /// WORKER-4, WORKER-11: a form with no question of its own to send, as a worker's permission
    /// request is, keeps its only question behind the margin. Rejects: drawing the last question of
    /// every form as this program's own.
    #[test]
    fn a_form_of_one_question_from_a_worker_is_drawn_behind_the_margin() {
        let mut form = a_servers_form(false, None);
        form.prompts.truncate(1);
        if let Some(server) = form.server.as_mut() {
            server.defaults = vec![None];
            server.required = vec![false];
            server.numbers = vec![false];
            server.confirms = false;
        }
        let rows = rows_after(&form, &[], 50, 30);
        let asked: Vec<&String> = rows
            .iter()
            .filter(|row| row.contains("The one to bill"))
            .collect();
        assert!(
            !asked.is_empty()
                && asked
                    .iter()
                    .all(|row| row.contains(crate::render::QUARANTINE_BAR)),
            "{}",
            rows.join("\n")
        );
    }

    /// PROMPT-3, SERVERS-28: a server's default fills the field behind the margin on every row it
    /// wraps onto while the person has not touched it, and the first key typed makes the line the
    /// person's own, drawn as any typed line is. Rejects: the default drawn on the ordinary typed line
    /// with no margin, a margin on the first row of a wrapped default only, and a line the person
    /// typed still drawn as the server's.
    #[test]
    fn an_untouched_default_is_drawn_behind_the_margin_on_every_row_and_a_typed_line_is_not() {
        let words: Vec<String> = (0..30).map(|n| format!("w{n:02}")).collect();
        let form = a_servers_field_starting_with(&words.join(" "));
        let bar = crate::render::QUARANTINE_BAR;
        let rows = rows_after(&form, &[], 50, 30);
        let reached: Vec<&String> = rows
            .iter()
            .filter(|row| (0..30).any(|n| row.contains(&format!("w{n:02}"))))
            .filter(|row| !row.contains("Default"))
            .collect();
        assert!(
            reached.len() > 2,
            "the default did not wrap:\n{}",
            rows.join("\n")
        );
        let drawn_twice = reached.iter().filter(|row| row.contains(bar)).count();
        assert!(drawn_twice >= 2, "{}", rows.join("\n"));
        for row in rows.iter().filter(|row| {
            (0..30).any(|n| row.contains(&format!("w{n:02}"))) && !row.contains("Which")
        }) {
            assert!(
                row.contains(bar),
                "a row of the server's default is outside the margin: {row:?}"
            );
        }
        assert!(
            !rows.iter().any(|row| row.contains("> w00")),
            "the default was drawn on the ordinary typed line:\n{}",
            rows.join("\n")
        );

        let typed = rows_after(&form, &[KeyCode::Char('x')], 80, 30).join("\n");
        assert!(typed.contains("> w00"), "{typed}");
    }

    /// SERVERS-28: a default longer than the field takes for the person's own words is kept whole,
    /// so accepting an untouched field sends the value the server offered and not a shortened one.
    /// The person can still edit it, and what they type is held to the cap or to the default's length,
    /// whichever is longer. Rejects: a default cut to `MAX_TYPED` characters.
    #[test]
    fn a_default_longer_than_the_typing_cap_is_sent_whole_when_it_is_not_touched() {
        let long = "d".repeat(MAX_TYPED + 100);
        let form = a_servers_field_starting_with(&long);
        assert_eq!(
            answers(&form, &[KeyCode::Enter, KeyCode::Enter]),
            Some(vec![Answer::Typed(long.clone()), Answer::Chosen(vec![0])])
        );
        let mut typed = vec![KeyCode::Backspace];
        typed.extend([KeyCode::Char('z'), KeyCode::Enter, KeyCode::Enter]);
        let mut shortened = long.clone();
        shortened.pop();
        shortened.push('z');
        assert_eq!(
            answers(&form, &typed),
            Some(vec![Answer::Typed(shortened), Answer::Chosen(vec![0])])
        );
    }

    /// SERVERS-28: typing onto a server's default is held to the typing cap, or to the default's own
    /// length where that is longer. A default over the cap takes no further character until one is
    /// removed, and a short default takes characters up to the cap and no more. Rejects: no limit on a
    /// field that starts with a default, and a limit that cuts a default short of its length.
    #[test]
    fn typing_onto_a_servers_default_is_held_to_the_cap_or_the_defaults_length() {
        let long = "d".repeat(MAX_TYPED + 100);
        let form = a_servers_field_starting_with(&long);
        let mut keys = vec![KeyCode::Char('z'); 50];
        keys.extend([KeyCode::Enter, KeyCode::Enter]);
        assert_eq!(
            answers(&form, &keys),
            Some(vec![Answer::Typed(long), Answer::Chosen(vec![0])])
        );

        let form = a_servers_field_starting_with("ab");
        let mut keys = vec![KeyCode::Char('z'); MAX_TYPED + 50];
        keys.extend([KeyCode::Enter, KeyCode::Enter]);
        let typed = format!("ab{}", "z".repeat(MAX_TYPED - 2));
        assert_eq!(
            answers(&form, &keys),
            Some(vec![Answer::Typed(typed), Answer::Chosen(vec![0])])
        );
    }

    /// PROMPT-3, SERVERS-28: a default accepted untouched and then revisited with Left is still the
    /// server's words, so it is drawn behind the margin, and the same field once edited and revisited
    /// is drawn as the person's own line. Rejects: a revisited default drawn on the ordinary typed
    /// line, and an edited answer drawn behind the margin.
    #[test]
    fn a_default_accepted_untouched_keeps_its_margin_when_the_person_goes_back_to_it() {
        let form = a_servers_form(false, Some("alice"));
        let bar = crate::render::QUARANTINE_BAR;
        let back = rows_after(&form, &[KeyCode::Enter, KeyCode::Left], 80, 24).join("\n");
        assert!(
            back.lines()
                .any(|row| row.contains(&format!("{bar} alice"))),
            "the revisited default is outside the margin:\n{back}"
        );
        let edited = [KeyCode::Char('x'), KeyCode::Enter, KeyCode::Left];
        let back = rows_after(&form, &edited, 80, 24).join("\n");
        assert!(
            back.contains("> alicex") && !back.contains(&format!("{bar} alicex")),
            "an edited answer is drawn as the server's:\n{back}"
        );
    }

    /// SERVERS-28: an optional field the person cleared and left empty reopens empty when they go
    /// back to it, and confirming it again keeps the omission. Rejects: a reopen that seeds the
    /// server's default and does not restore the decline, which shows the default again and sends it
    /// in place of the omission.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_field_left_empty_reopens_empty_and_not_with_the_servers_default() {
        let form = a_servers_form(false, Some("alice"));
        let mut cleared = vec![KeyCode::Backspace; 5];
        cleared.extend([KeyCode::Enter, KeyCode::Left]);
        let back = rows_after(&form, &cleared, 80, 24).join("\n");
        let field_row = back
            .lines()
            .find(|row| row.contains("> "))
            .expect("the field's row");
        assert!(
            !field_row.contains("alice"),
            "the default came back in the field:\n{back}"
        );
        let mut sent = cleared.clone();
        sent.extend([KeyCode::Enter, KeyCode::Enter]);
        assert_eq!(
            answers(&form, &sent),
            Some(vec![Answer::Declined, Answer::Chosen(vec![0])]),
            "the omission was replaced by the default"
        );
    }

    /// PROMPT-3, SERVERS-28: a default a server wrote at the length of a whole text field, and a text
    /// the person typed to the same length, are drawn in a few rows ending at the caret on a small
    /// terminal, with the field's own keys and the box's bottom border still on screen and the end of
    /// the text shown. Rejects: a field drawn in every row its text wraps onto, which pushes the keys
    /// and the caret off the bottom of a 40 by 24 terminal.
    #[test]
    fn a_long_field_is_drawn_in_a_few_rows_that_keep_its_caret_and_keys_on_screen() {
        let words: Vec<String> = (0..220).map(|n| format!("w{n:03}")).collect();
        let long = words.join(" ");
        assert!(long.len() > 1000, "{}", long.len());
        let form = a_servers_field_starting_with(&long);
        let drawn_after = |keys: &[KeyCode]| rows_after(&form, keys, 40, 24);
        // Backspace then the same character again leaves the text as it was but the person's own.
        let retyped = [KeyCode::Backspace, KeyCode::Char('9')];
        for rows in [drawn_after(&[]), drawn_after(&retyped)] {
            let screen = rows.join("\n");
            assert!(screen.contains('\u{258F}'), "no caret:\n{screen}");
            assert!(
                screen.contains("enter answer") && screen.contains("cancel the form"),
                "no keys:\n{screen}"
            );
            assert!(screen.contains("w219"), "the end is not drawn:\n{screen}");
            assert!(
                !screen.contains("w100"),
                "the field is not bounded:\n{screen}"
            );
            assert!(screen.contains('\u{2570}'), "no bottom border:\n{screen}");
        }
        // The whole default is still what Enter sends.
        assert_eq!(
            answers(&form, &[KeyCode::Enter, KeyCode::Enter]),
            Some(vec![Answer::Typed(long), Answer::Chosen(vec![0])])
        );
    }

    /// PROMPT-3: the answer to a question the planner asked is drawn whole, however many rows it wraps
    /// onto, as it was before a server's form had a cap. Rejects: a row cap applied to every typed
    /// field, which hides the start of an ordinary answer on a terminal that had room for all of it.
    ///
    /// The answer is 80 words, 400 characters and so under the typing cap of `MAX_TYPED`, which wraps
    /// onto about 10 rows of the box, past `FIELD_ROWS`, so a cap on this field cuts its start and the
    /// test fails on "the start is cut".
    #[test]
    fn a_typed_answer_to_the_planner_is_not_cut_to_the_rows_a_servers_field_has() {
        let question = one(&prompt(false));
        let words: Vec<String> = (0..80).map(|n| format!("w{n:03}")).collect();
        let long = words.join(" ");
        assert!(long.chars().count() < MAX_TYPED, "the typing cap cuts it");
        let mut keys = vec![KeyCode::Char('o')];
        keys.extend(long.chars().map(KeyCode::Char));
        let rows = rows_after(&question, &keys, 48, 80);
        let screen = rows.join("\n");
        assert!(screen.contains("w000"), "the start is cut:\n{screen}");
        assert!(screen.contains("w079"), "the end is cut:\n{screen}");
    }

    /// SERVERS-28, E30: Esc and Ctrl-C leave a server's form whole with no answers, which is how the
    /// server is told `cancel`, whatever was typed, and at the question that sends as well. Declining
    /// is its own row. Rejects: Esc at a typed field skipping the question and going on to the send
    /// question, where an Enter would send a half-filled form, and Ctrl-C doing nothing.
    #[test]
    fn a_servers_form_is_cancelled_by_escape_and_by_ctrl_c_whatever_was_typed() {
        let form = a_servers_form(true, None);
        let typing = [KeyCode::Char('a'), KeyCode::Char('l')];
        let mut keys = typing.to_vec();
        keys.push(KeyCode::Esc);
        assert_eq!(answers(&form, &keys), Some(Vec::new()), "Esc");
        // At the last question, Esc is a cancel and not a decline or a send.
        let at_send = [KeyCode::Char('a'), KeyCode::Enter, KeyCode::Esc];
        assert_eq!(answers(&form, &at_send), Some(Vec::new()));
        // Declining is a different answer from cancelling.
        let declining = [
            KeyCode::Char('a'),
            KeyCode::Enter,
            KeyCode::Down,
            KeyCode::Enter,
        ];
        assert_eq!(
            answers(&form, &declining),
            Some(vec![Answer::Typed("a".into()), Answer::Chosen(vec![1])])
        );
        let sending = [KeyCode::Char('a'), KeyCode::Enter, KeyCode::Enter];
        assert_eq!(
            answers(&form, &sending),
            Some(vec![Answer::Typed("a".into()), Answer::Chosen(vec![0])])
        );

        let control_c = Event::Key(event::KeyEvent::new(
            KeyCode::Char('c'),
            event::KeyModifiers::CONTROL,
        ));
        let (given, ended) = waited(
            &form,
            None,
            vec![(5, pressed(KeyCode::Char('a'))), (6, control_c)],
        );
        assert_eq!(given, Vec::<Answer>::new());
        assert_eq!(ended, Duration::from_secs(6));
    }

    /// SERVERS-28: a server's form closes at its absolute deadline even where keys that would answer
    /// it are still queued, so a stream of ready input cannot hold the form open past the bound the
    /// server was told. A person's own question, which takes a key waiting when the loop is late, is
    /// the control. Rejects: a form that reads the queued keys first, which answers it five minutes
    /// late and is delivered as an answer.
    #[test]
    fn a_servers_form_closes_at_its_deadline_though_keys_are_still_queued() {
        let queued = vec![
            (50, pressed(KeyCode::Char('a'))),
            (51, pressed(KeyCode::Enter)),
            (52, pressed(KeyCode::Enter)),
        ];
        let (given, _) = waited_after_a_stall(
            &a_servers_form(false, None),
            None,
            queued,
            Duration::from_secs(400),
        );
        assert_eq!(given, vec![Answer::TimedOut, Answer::TimedOut]);

        let (given, _) = waited_after_a_stall(
            &one(&prompt(false)),
            Some(60),
            vec![(50, pressed(KeyCode::Enter))],
            Duration::from_secs(100),
        );
        assert_eq!(given, vec![Answer::Chosen(vec![0])]);
    }

    /// A backend that takes `per_draw` of a shared clock to draw a frame, as a slow terminal does.
    struct SlowBackend {
        inner: TestBackend,
        clock: std::rc::Rc<std::cell::Cell<Duration>>,
        per_draw: Duration,
    }

    impl Backend for SlowBackend {
        type Error = <TestBackend as Backend>::Error;

        fn draw<'a, I>(&mut self, content: I) -> Result<(), Self::Error>
        where
            I: Iterator<Item = (u16, u16, &'a ratatui::buffer::Cell)>,
        {
            self.clock.set(self.clock.get() + self.per_draw);
            self.inner.draw(content)
        }

        fn hide_cursor(&mut self) -> Result<(), Self::Error> {
            self.inner.hide_cursor()
        }

        fn show_cursor(&mut self) -> Result<(), Self::Error> {
            self.inner.show_cursor()
        }

        fn get_cursor_position(&mut self) -> Result<ratatui::layout::Position, Self::Error> {
            self.inner.get_cursor_position()
        }

        fn set_cursor_position<P: Into<ratatui::layout::Position>>(
            &mut self,
            position: P,
        ) -> Result<(), Self::Error> {
            self.inner.set_cursor_position(position)
        }

        fn clear(&mut self) -> Result<(), Self::Error> {
            Backend::clear(&mut self.inner)
        }

        fn clear_region(
            &mut self,
            clear_type: ratatui::backend::ClearType,
        ) -> Result<(), Self::Error> {
            self.inner.clear_region(clear_type)
        }

        fn size(&self) -> Result<ratatui::layout::Size, Self::Error> {
            self.inner.size()
        }

        fn window_size(&mut self) -> Result<ratatui::backend::WindowSize, Self::Error> {
            self.inner.window_size()
        }

        fn flush(&mut self) -> Result<(), Self::Error> {
            Backend::flush(&mut self.inner)
        }
    }

    /// Events on the clock a [`SlowBackend`] advances: what arrives, and at what second.
    struct SharedClock {
        started: Instant,
        clock: std::rc::Rc<std::cell::Cell<Duration>>,
        arriving: std::collections::VecDeque<(u64, Event)>,
    }

    impl Events for SharedClock {
        fn now(&mut self) -> Instant {
            self.started + self.clock.get()
        }

        fn next(&mut self, within: Option<Duration>) -> io::Result<Option<Event>> {
            let now = self.clock.get();
            let limit = within.map(|within| now + within);
            let due = self
                .arriving
                .front()
                .map(|(at, _)| Duration::from_secs(*at));
            match (due, limit) {
                (Some(at), limit) if limit.is_none_or(|limit| at <= limit) => {
                    self.clock.set(now.max(at));
                    Ok(self.arriving.pop_front().map(|(_, event)| event))
                }
                (_, Some(limit)) => {
                    self.clock.set(limit);
                    Ok(None)
                }
                (_, None) => Err(io::Error::other("waiting with nothing left to arrive")),
            }
        }
    }

    /// SERVERS-28: a server's form whose drawing takes the rest of its time is closed before an
    /// event is taken, since the time left is read after the draw. Here the first draw takes 400
    /// seconds of the 300 the server was told, and an Esc is queued for the 350th second.
    /// Rejects: a time left read before the draw, which is still 300 seconds and takes the Esc as the
    /// person's cancel after the deadline, where the server must be answered as timed out.
    #[test]
    fn a_servers_form_whose_drawing_crosses_its_deadline_closes_before_a_queued_key_is_taken() {
        let clock = std::rc::Rc::new(std::cell::Cell::new(Duration::ZERO));
        let mut terminal = Terminal::new(SlowBackend {
            inner: TestBackend::new(80, 24),
            clock: clock.clone(),
            per_draw: Duration::from_secs(400),
        })
        .expect("terminal");
        let form = a_servers_form(false, None);
        let mut picker = Picker::new(&form);
        let mut events = SharedClock {
            started: Instant::now(),
            clock,
            arriving: vec![(350, pressed(KeyCode::Esc))].into(),
        };

        let given = converse(&mut terminal, &mut picker, None, &mut events);

        assert_eq!(given, vec![Answer::TimedOut, Answer::TimedOut]);
    }

    /// SERVERS-28, E16, E38: a server's form closes on the clock the server was told, whatever the
    /// person's idle setting is, and a key pressed does not give it more time. With no setting and
    /// with one of 60 seconds the form is open at 100 seconds and closes at 300. Rejects: the
    /// person's idle setting deciding it, which closes the second form at 60 seconds, a setting
    /// that applies where the server's closing time is longer, and a key restarting the clock.
    #[test]
    fn a_servers_form_is_closed_on_the_clock_and_a_key_does_not_restart_it() {
        for idle in [None, Some(60)] {
            let (given, ended) = waited(
                &a_servers_form(false, None),
                idle,
                vec![
                    (100, pressed(KeyCode::Char('a'))),
                    (200, pressed(KeyCode::Char('b'))),
                    (400, pressed(KeyCode::Enter)),
                ],
            );
            assert_eq!(
                given,
                vec![Answer::TimedOut, Answer::TimedOut],
                "idle setting {idle:?}"
            );
            assert_eq!(ended, Duration::from_secs(300), "idle setting {idle:?}");
        }
    }

    /// PROMPT-3, SERVERS-28: what a server wrote is drawn behind the margin on every row it wraps
    /// onto, and what this program says about it is not. Rejects: a server's message drawn as the
    /// program's own text, so a long one continues outside the margin, and a title that does not say
    /// whose words these are.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_servers_words_are_drawn_behind_the_margin_on_every_row_they_reach() {
        let mut form = a_servers_form(true, None);
        let words: Vec<String> = (0..40).map(|n| format!("w{n:02}")).collect();
        form.prompts[0].question = words.join(" ");
        let rows = rows_after(&form, &[], 60, 24);
        let bar = crate::render::QUARANTINE_BAR;
        let reached: Vec<&String> = rows
            .iter()
            .filter(|row| (0..4).any(|d| row.contains(&format!("w{d}"))))
            .collect();
        assert!(
            reached.len() > 2,
            "the message did not wrap:\n{}",
            rows.join("\n")
        );
        for row in reached {
            let inside = row.trim_start().trim_start_matches('\u{2502}').trim_start();
            assert!(
                inside.starts_with(bar),
                "a row of the server's words is outside the margin: {row:?}"
            );
        }
        assert!(
            rows.iter().any(|row| row.contains(
                &t!(
                    mcp_elicit_title_numbered,
                    alias = "weather",
                    at = 1,
                    total = 2
                )
                .to_string()
            )),
            "{}",
            rows.join("\n")
        );
        let required = rows
            .iter()
            .find(|row| row.contains(t!(mcp_elicit_required)))
            .expect("the required mark");
        assert!(!required.contains(bar), "{required:?}");
    }

    /// SERVERS-28, E25 to E27: a field shows the server's description, marks that it is required
    /// from the server's list, starts a typed field with its default, and does not take an empty
    /// answer to a required field. An optional one can be left empty. Rejects: a required mark taken
    /// from the server's words, a default ignored, and a required field that an empty line skips.
    #[test]
    fn a_servers_form_marks_what_is_required_prefills_defaults_and_shows_descriptions() {
        let required = a_servers_form(true, Some("alice"));
        let drawn = rows_after(&required, &[], 80, 24).join("\n");
        for shown in [
            "Which account?",
            "The one to bill",
            t!(mcp_elicit_required),
            "Default: alice",
        ] {
            assert!(drawn.contains(shown), "{shown} is not drawn:\n{drawn}");
        }
        // The field starts with the default, drawn behind the margin while it is untouched.
        assert!(
            drawn
                .lines()
                .any(|row| row.contains(&format!("{} alice", crate::render::QUARANTINE_BAR))),
            "the prefilled field is not drawn behind the margin:\n{drawn}"
        );
        let sent = rows_after(&required, &[KeyCode::Enter], 80, 24).join("\n");
        assert!(
            sent.contains("Send them") && !sent.contains(t!(mcp_elicit_required)),
            "{sent}"
        );
        assert_eq!(
            answers(&required, &[KeyCode::Enter, KeyCode::Enter]),
            Some(vec![Answer::Typed("alice".into()), Answer::Chosen(vec![0])])
        );

        let emptied = [
            KeyCode::Backspace,
            KeyCode::Backspace,
            KeyCode::Backspace,
            KeyCode::Backspace,
            KeyCode::Backspace,
            KeyCode::Enter,
        ];
        let still = rows_after(&required, &emptied, 80, 24).join("\n");
        assert!(
            !still.contains("Send them"),
            "an empty required field was skipped:\n{still}"
        );

        let optional = a_servers_form(false, None);
        let moved = rows_after(&optional, &[KeyCode::Enter], 80, 24).join("\n");
        assert!(moved.contains("Send them"), "{moved}");
    }

    /// SERVERS-28: the words typed into a server's field are answered as entered, with the spaces
    /// around them and a field of only spaces, since the protocol decides what an empty string is
    /// and trims only a number. Rejects: a `trim` on the typed text, which gives "alice" for "  alice "
    /// and treats "   " as no answer.
    #[test]
    fn a_servers_text_is_answered_as_entered_spaces_included() {
        let form = a_servers_form(true, None);
        let space = KeyCode::Char(' ');
        let a = KeyCode::Char('a');
        assert_eq!(
            answers(&form, &[space, a, space, KeyCode::Enter, KeyCode::Enter]),
            Some(vec![Answer::Typed(" a ".into()), Answer::Chosen(vec![0])])
        );
        assert_eq!(
            answers(&form, &[space, KeyCode::Enter, KeyCode::Enter]),
            Some(vec![Answer::Typed(" ".into()), Answer::Chosen(vec![0])])
        );
    }

    /// SERVERS-28: a number typed as only spaces is not an answer, as the protocol reads it, so a
    /// required number stays open and an optional one is skipped, while a number with spaces around
    /// it is answered as typed. Rejects: the raw emptiness of a text field applied to a number, which
    /// answers spaces and cancels the form when it is sent.
    #[test]
    fn a_number_typed_as_only_spaces_is_not_an_answer() {
        let space = KeyCode::Char(' ');
        let mut required = a_servers_form(true, None);
        if let Some(form) = required.server.as_mut() {
            form.numbers = vec![true, false];
        }
        let stays = rows_after(&required, &[space, KeyCode::Enter], 80, 24).join("\n");
        assert!(
            !stays.contains("Send them"),
            "spaces answered a required number:\n{stays}"
        );
        assert_eq!(
            answers(
                &required,
                &[
                    space,
                    KeyCode::Char('4'),
                    space,
                    KeyCode::Enter,
                    KeyCode::Enter
                ]
            ),
            Some(vec![Answer::Typed(" 4 ".into()), Answer::Chosen(vec![0])])
        );

        let mut optional = a_servers_form(false, None);
        if let Some(form) = optional.server.as_mut() {
            form.numbers = vec![true, false];
        }
        assert_eq!(
            answers(&optional, &[space, KeyCode::Enter, KeyCode::Enter]),
            Some(vec![Answer::Declined, Answer::Chosen(vec![0])])
        );
    }

    /// A server's form whose first question is a list of three options, as the agent puts a field
    /// the server gave an enum for. The list has no free-text row, and the second question is the
    /// program's own, which sends or declines.
    fn a_servers_list(required: bool) -> Asking {
        let mut form = a_servers_form(required, None);
        form.prompts[0].rows = (0..3)
            .map(|index| Row {
                index,
                label: format!("option {index}"),
                detail: None,
            })
            .collect();
        form
    }

    /// A server's form with no field, which is only the question that sends, and the server's own
    /// message as the words to draw above it.
    fn a_servers_form_with_no_field(message: &str) -> Asking {
        let mut form = a_servers_form(false, None);
        form.prompts.remove(0);
        if let Some(server) = form.server.as_mut() {
            server.defaults = vec![None];
            server.required = vec![false];
            server.numbers = vec![false];
            server.opening = Some(message.to_string());
        }
        form
    }

    /// PROMPT-3, SERVERS-28: a form with no field draws the server's message above the question that
    /// sends, behind the margin on every row it wraps onto, and the question itself, which is this
    /// program's, carries none. Rejects: a form that asks to send with the message never drawn, and
    /// one that draws it as this program's own text.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_form_with_no_field_draws_the_servers_message_behind_the_margin() {
        let words: Vec<String> = (0..40).map(|n| format!("w{n:02}")).collect();
        let form = a_servers_form_with_no_field(&words.join(" "));
        let rows = rows_after(&form, &[], 60, 24);
        let bar = crate::render::QUARANTINE_BAR;
        let reached: Vec<&String> = rows
            .iter()
            .filter(|row| (0..4).any(|d| row.contains(&format!("w{d}"))))
            .collect();
        assert!(
            reached.len() > 2,
            "the message did not wrap:\n{}",
            rows.join("\n")
        );
        for row in &reached {
            let inside = row.trim_start().trim_start_matches('\u{2502}').trim_start();
            assert!(
                inside.starts_with(bar),
                "a row of the server's message is outside the margin: {row:?}"
            );
        }
        let at = |row: &String| rows.iter().position(|other| other == row);
        let last_of_message = (0..40)
            .rev()
            .find_map(|n| {
                rows.iter()
                    .position(|row| row.contains(&format!("w{n:02}")))
            })
            .expect("the last words of the message");
        let ours = rows
            .iter()
            .find(|row| row.contains("Send these answers to weather?"))
            .expect("the question that sends");
        assert!(!ours.contains(bar), "{ours:?}");
        assert!(
            at(ours).is_some_and(|send| last_of_message < send),
            "the message does not end above the question that sends:\n{}",
            rows.join("\n")
        );
        let plain = rows_after(&a_servers_form(false, None), &[], 60, 24).join("\n");
        assert!(!plain.contains("w00"), "{plain}");
    }

    /// A worker's permission request: one question whose pick answers at once.
    fn a_workers_form() -> Asking {
        let mut form = a_servers_list(false);
        form.prompts.truncate(1);
        if let Some(server) = form.server.as_mut() {
            server.confirms = false;
        }
        form
    }

    /// One key taken as [`converse`] takes it: after a frame of the given size is drawn.
    fn pressed_on(picker: &mut Picker<'_>, key: KeyCode, width: u16, height: u16) -> Step {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("terminal");
        terminal.draw(|frame| picker.draw(frame)).expect("drawn");
        picker.press(key)
    }

    fn answers_on(
        picker: &mut Picker<'_>,
        keys: &[KeyCode],
        width: u16,
        height: u16,
    ) -> Option<Vec<Answer>> {
        keys.iter()
            .find_map(|key| match pressed_on(picker, *key, width, height) {
                Step::Answered(given) => Some(given),
                Step::Waiting => None,
            })
    }

    /// WORKER-11: on a form whose answer takes effect at once, no option is under the cursor until
    /// the person presses an arrow, so text typed as the form appears picks nothing. Rejects: the
    /// cursor starting on the worker's first option, Space marking an option nobody moved to, `j`
    /// or `k` placing the cursor so that "ok" and Enter allows, and a first arrow that skips past
    /// the first option.
    #[test]
    fn a_workers_form_picks_nothing_until_the_person_moves_to_an_option() {
        let form = a_workers_form();
        let given = |keys: &[KeyCode]| answers_on(&mut Picker::new(&form), keys, 60, 24);
        let (o, k, j) = (KeyCode::Char('o'), KeyCode::Char('k'), KeyCode::Char('j'));
        for keys in [
            &[KeyCode::Enter, KeyCode::Char(' '), KeyCode::Enter][..],
            &[o, k, KeyCode::Enter],
            &[k, KeyCode::Enter],
            &[j, KeyCode::Enter],
        ] {
            assert_eq!(given(keys), None, "{keys:?} answered");
        }
        let marked = |keys: &[KeyCode]| {
            rows_after(&form, keys, 60, 24)
                .iter()
                .filter(|row| row.contains('\u{203a}'))
                .count()
        };
        assert_eq!(marked(&[]), 0);
        assert_eq!(marked(&[KeyCode::Down]), 1);
        for key in [KeyCode::Down, KeyCode::Up] {
            assert_eq!(
                given(&[key, KeyCode::Enter]),
                Some(vec![Answer::Chosen(vec![0])]),
                "{key:?}"
            );
        }
        assert_eq!(
            given(&[KeyCode::Down, j, KeyCode::Enter]),
            Some(vec![Answer::Chosen(vec![1])])
        );
        assert_eq!(
            given(&[KeyCode::Down, j, k, KeyCode::Enter]),
            Some(vec![Answer::Chosen(vec![0])])
        );
    }

    /// WORKER-11: a pick answers the worker at once, so none is taken while part of the request
    /// or of the option picked has never been drawn. Rejects: Enter allowing a long request whose
    /// tail was never on screen, what was read at a wider terminal counting at a narrower one, and
    /// an option taller than the box being picked.
    #[test]
    fn a_workers_form_takes_no_pick_until_every_row_has_been_drawn() {
        let mut form = a_workers_form();
        form.prompts[0].question = (0..60)
            .map(|n| format!("argument {n}"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut picker = Picker::new(&form);
        let early = [
            KeyCode::Down,
            KeyCode::Enter,
            KeyCode::PageDown,
            KeyCode::Enter,
        ];
        assert_eq!(answers_on(&mut picker, &early, 80, 24), None);
        let rest = [KeyCode::PageDown; 20];
        assert_eq!(answers_on(&mut picker, &rest, 80, 24), None);
        assert_eq!(answers_on(&mut picker, &[KeyCode::Enter], 40, 24), None);
        assert_eq!(
            answers_on(&mut picker, &[KeyCode::Enter], 80, 24),
            None,
            "the question was read at this width before it was narrowed, not since"
        );
        let mut again = vec![KeyCode::PageUp; 20];
        again.extend([KeyCode::PageDown; 20]);
        again.push(KeyCode::Enter);
        assert_eq!(
            answers_on(&mut picker, &again, 80, 24),
            Some(vec![Answer::Chosen(vec![0])])
        );

        let mut form = a_workers_form();
        form.prompts[0].rows[0].label = "word ".repeat(200);
        let keys = [KeyCode::Down, KeyCode::Enter];
        assert_eq!(answers_on(&mut Picker::new(&form), &keys, 80, 16), None);
        assert_eq!(
            answers_on(&mut Picker::new(&form), &keys, 80, 60),
            Some(vec![Answer::Chosen(vec![0])])
        );
    }

    /// SERVERS-28: Esc leaves a server's whole form, so the hint on a list question and on a typed
    /// field says it cancels the form and never that it skips the question or goes back. A
    /// question of the model's keeps its own words. Rejects: the hint of a skip on a key that
    /// cancels, which sends a person who wants to skip one optional field out with no answers.
    #[test]
    fn the_keys_of_a_servers_form_say_that_escape_cancels_the_form() {
        for form in [a_servers_list(false), a_servers_form(false, None)] {
            let list = rows_after(&form, &[], 100, 24).join("\n");
            if form.prompts[0].rows.is_empty() {
                let field = rows_after(&form, &[KeyCode::Char('a')], 100, 24).join("\n");
                assert!(field.contains("esc cancel the form"), "{field}");
                assert!(!field.contains("skip the question"), "{field}");
            }
            assert!(list.contains("esc cancel the form"), "{list}");
            assert!(!list.contains("esc skip"), "{list}");
            assert!(!list.contains("back to the options"), "{list}");
        }
        let model = rendered(&prompt(false));
        assert!(model.contains("esc skip"), "{model}");
        assert!(!model.contains("cancel the form"), "{model}");
    }

    /// SERVERS-28: Delete and Backspace leave a list question empty only where the server did not
    /// require it, and then the question is a skipped one. Rejects: dropping the `required` guard,
    /// so a required list is skipped by Delete or Backspace and the form reaches the send question
    /// with nothing chosen for it.
    #[test]
    fn delete_and_backspace_skip_a_servers_list_only_where_it_is_not_required() {
        let required = a_servers_list(true);
        for key in [KeyCode::Delete, KeyCode::Backspace] {
            let mut picker = Picker::new(&required);
            assert!(matches!(picker.press(key), Step::Waiting), "{key:?}");
            assert_eq!(picker.at, 0, "{key:?} left a required list");
            assert!(picker.answers.is_empty(), "{key:?} settled a required list");
            // The list is still the question on screen, so Enter takes its first option.
            assert_eq!(
                answers(&required, &[key, KeyCode::Enter, KeyCode::Enter]),
                Some(vec![Answer::Chosen(vec![0]), Answer::Chosen(vec![0])]),
                "{key:?}"
            );
        }

        let optional = a_servers_list(false);
        for key in [KeyCode::Delete, KeyCode::Backspace] {
            assert_eq!(
                answers(&optional, &[key, KeyCode::Enter]),
                Some(vec![Answer::Declined, Answer::Chosen(vec![0])]),
                "{key:?}"
            );
        }
    }

    /// SERVERS-28, PROMPT-3: the labels of the options a server offered are the server's words, so
    /// each row of each is drawn behind the margin, on every row it wraps onto, and the marker
    /// before the margin is this program's. Rejects: drawing the labels as the program's own text
    /// with no margin, and a margin on the first row of a long label only.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn the_option_labels_of_a_servers_list_are_drawn_behind_the_margin() {
        let mut form = a_servers_list(true);
        let long: Vec<String> = (0..30).map(|n| format!("w{n:02}")).collect();
        form.prompts[0].rows[1].label = long.join(" ");
        let rows = rows_after(&form, &[], 50, 24);
        let bar = crate::render::QUARANTINE_BAR;
        let inside = |row: &str| {
            row.trim_start()
                .trim_start_matches('\u{2502}')
                .trim_start()
                .to_string()
        };
        let reached: Vec<&String> = rows
            .iter()
            .filter(|row| {
                row.contains("option 0")
                    || row.contains("option 2")
                    || (0..30).any(|n| row.contains(&format!("w{n:02}")) && !row.contains("Which"))
            })
            .collect();
        assert!(
            reached.len() > 3,
            "the labels did not wrap:\n{}",
            rows.join("\n")
        );
        for row in reached {
            assert!(
                inside(row).contains(bar),
                "a row of a server's option is outside the margin: {row:?}"
            );
        }
        // The question that sends or declines is this program's and carries none.
        let sent = rows_after(&form, &[KeyCode::Enter], 80, 24);
        let ours = sent
            .iter()
            .find(|row| row.contains("Send them"))
            .expect("the send row");
        assert!(!ours.contains(bar), "{ours:?}");
    }

    /// SERVERS-28: a list the server offered has no free-text row, so `o` does not open one, on the
    /// first option or the last, and Space marks the option under the cursor instead of opening one.
    /// Rejects: dropping the `is_a_servers_form` guard on the key that opens the field, which lets
    /// a person type an answer the server did not offer.
    #[test]
    fn space_and_o_do_not_open_a_free_text_row_on_a_servers_list() {
        for required in [true, false] {
            let form = a_servers_list(required);
            let mut picker = Picker::new(&form);
            assert!(picker.here.typed.is_none());
            picker.press(KeyCode::Char('o'));
            assert!(picker.here.typed.is_none(), "o opened a field");
            for _ in 0..10 {
                picker.press(KeyCode::Down);
            }
            picker.press(KeyCode::Char('o'));
            assert!(
                picker.here.typed.is_none(),
                "o opened a field on the last option"
            );
            picker.press(KeyCode::Char(' '));
            assert!(picker.here.typed.is_none(), "Space opened a field");
            assert_eq!(picker.here.chosen, vec![2], "Space marks the last option");
        }
    }

    /// SERVERS-28: Down stops on the last option the server offered, since nothing sits past it.
    /// Rejects: dropping the `last_stop` bound, which lets the cursor pass the list, so Enter finds
    /// no option and does nothing.
    #[test]
    fn down_stops_on_the_last_option_of_a_servers_list() {
        for required in [true, false] {
            let form = a_servers_list(required);
            let mut picker = Picker::new(&form);
            for key in [KeyCode::Down, KeyCode::Char('j')].repeat(5) {
                picker.press(key);
            }
            assert_eq!(picker.here.cursor, 2, "the cursor left the list");
            assert_eq!(
                answers(
                    &form,
                    &[KeyCode::Down; 10]
                        .iter()
                        .copied()
                        .chain([KeyCode::Enter, KeyCode::Enter])
                        .collect::<Vec<_>>()
                ),
                Some(vec![Answer::Chosen(vec![2]), Answer::Chosen(vec![0])])
            );
        }
    }
}
