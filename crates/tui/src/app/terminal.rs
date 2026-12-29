//! Handing the terminal to the interface and back: the modes it draws in, and the editor and pager
//! that take the screen for a while.

use super::*;

/// Asks for motion reported only while a button is held.
///
/// Sent after [`EnableMouseCapture`], which asks for all three tracking modes at once, including
/// the one that reports a pointer merely crossing the window. Turning that one off is what a list
/// that has no use for it does, such as the list of sessions, and terminals disagree about what the
/// three modes are: some keep a flag per mode and use the highest one set, others keep a single
/// state that the last request wins. Sending the two that are wanted again, after the one that is
/// not, lands both kinds in the same place. Without that, a terminal of the second kind reads it as
/// "no tracking at all" and the wheel goes back to scrolling the window behind the session.
pub(crate) const TRACK_MOTION_ONLY_WHILE_DRAGGING: &str = "\x1b[?1003l\x1b[?1000h\x1b[?1002h";

/// Put the terminal into the state the interface draws in.
///
/// Mouse capture is what makes the wheel scroll the transcript. It costs the terminal's own text
/// selection, so it is given back on the way out. `mouse` is `tui.mouse`: where it is off, capture
/// is never asked for and the terminal keeps its own selection and wheel.
///
/// Bracketed paste is what keeps a pasted prompt from sending itself. Without it the terminal
/// delivers a paste as ordinary keystrokes, and the newline most clipboards carry at the end
/// arrives as Enter.
///
/// Disambiguated keys are what makes Shift-Enter reach the interface at all. A terminal sends the
/// same byte for Enter however it was pressed, so without this the modifier is not merely ignored,
/// it never arrives, and a newline in the prompt would be unreachable.
///
/// Asked for only where the terminal says it understands the request. Sending it blind to one that
/// does not leaves the escape sequence on the screen.
///
/// One definition rather than one per caller, because the interface gives the terminal away and
/// takes it back again whenever the prompt is edited elsewhere, and a difference between the two
/// setups would show as a mode that only survives until the first edit.
pub(super) fn take_over_terminal<W: Write>(out: &mut W, mouse: bool) -> io::Result<()> {
    take_over(
        out,
        mouse,
        enable_raw_mode,
        |out| {
            crate::theme::sense(out);
            crate::theme::restore_saved();
        },
        enhanced_keys,
    )
}

/// [`take_over_terminal`], told how to enter raw mode, how to sense the terminal's colours and whether
/// it understands disambiguated keys, so that a test can read the order they happen in.
///
/// The order is the whole of what this adds to [`ask_for_modes`] (INPUT-33). Raw mode comes first and
/// a failure to enter it ends the takeover, so a session never draws on a terminal that will hand
/// its input back as lines. The colour question comes after it, so the reply arrives as bytes rather
/// than as a line, and before the alternate screen, so the query is not painted into the session.
/// Whether the keyboard is understood is asked for last, and only here: the first answer is a query
/// written to the terminal, which has to follow raw mode and the colour question and not precede
/// them, so it is passed as something to call and not as a value to read first.
pub(super) fn take_over<W: Write>(
    out: &mut W,
    mouse: bool,
    enter_raw_mode: impl FnOnce() -> io::Result<()>,
    sense: impl FnOnce(&mut W),
    enhanced: impl FnOnce() -> bool,
) -> io::Result<()> {
    enter_raw_mode()?;
    // After raw mode, so the reply arrives as bytes rather than a line, and before the
    // alternate screen, so the query is not painted into the session.
    sense(out);
    ask_for_modes(out, enhanced(), mouse)
}

/// Ask the terminal for every mode the interface draws and reads in.
///
/// Separate from raw mode, and told rather than asked whether the terminal understands
/// disambiguated keys, because both of those are properties of a real tty: what is left here is
/// bytes, so a test can read back what was asked for and what was given up.
pub(super) fn ask_for_modes<W: Write>(out: &mut W, enhanced: bool, mouse: bool) -> io::Result<()> {
    execute!(out, EnterAlternateScreen)?;
    // Mouse capture asks for the buttons, the wheel, motion while a button is held and motion with
    // none held, which is what shows the target under the pointer (INPUT-33). The last is a stream
    // of positions, which the reader hands out as the last of a burst (INPUT-49), and a terminal that
    // sends none simply never shows a target under the pointer. Asked for last of the three tracking
    // modes, which is the one a terminal that keeps a single tracking state ends in, and it reports
    // the other two as well.
    if mouse {
        execute!(out, EnableMouseCapture)?;
    }
    execute!(
        out,
        EnableBracketedPaste,
        // Asked for so the clipboard can be looked at when the user comes back from copying
        // something, which is the moment a picture appears on it and the only cheap moment to
        // notice. Polling instead would spawn a clipboard tool every few frames forever.
        EnableFocusChange
    )?;

    if enhanced {
        execute!(
            out,
            PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
        )?;
    }

    out.flush()
}

/// Put the terminal back the way it was found.
///
/// Every way out of the interface goes through this: the end of a session, a failure, the editor a
/// prompt is written in, the viewer a transcript is read in and the stop that hands the shell the
/// terminal (INPUT-33).
pub(super) fn hand_back_terminal<W: Write>(out: &mut W) -> io::Result<()> {
    hand_back(out, enhanced_keys(), disable_raw_mode)
}

/// Leave the interface for good: hand the terminal back, then tell herdr the run has left its pane
/// ([HERDR-12](../../../../docs/specs/herdr.md#HERDR-12)).
///
/// Only the end of `run` comes here, through `end_the_run`. An editor, a viewer and a stop hand the
/// terminal back with [`hand_back_terminal`] and take it again, and the run is still in the pane
/// through all of them.
///
/// Told how to hand the terminal back, so that a test can leave without a tty. herdr is told whether
/// or not the terminal could be handed back, since the run is leaving anyway.
pub(super) fn leave<W: Write>(
    out: &mut W,
    hand_back: impl FnOnce(&mut W) -> io::Result<()>,
) -> io::Result<()> {
    let handed_back = hand_back(out);
    let left = crate::herdr::leave(out);
    handed_back.and(left)
}

/// [`hand_back_terminal`], told whether disambiguated keys were pushed and how to leave raw mode, so
/// that a test can read the order they happen in.
///
/// The modes go back before raw mode is left. Mouse reports are on until they are written off, and a
/// report that arrives in between, as one does when the pointer moves, would be read by the shell as
/// text it echoes where raw mode no longer holds it, or be handed to whatever takes the terminal. Raw
/// mode is left whether or not the modes could be written, and the first failure is the one given back.
pub(super) fn hand_back<W: Write>(
    out: &mut W,
    enhanced: bool,
    leave_raw_mode: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let given_back = give_back_screen(out, enhanced);
    leave_raw_mode()?;
    given_back
}

/// What [`hand_back_terminal`] writes, which is all of it but leaving raw mode.
///
/// Told whether disambiguated keys were pushed, and separate from raw mode, which is a property of
/// a real tty, so that a test can read what a way out of the interface leaves written.
pub(super) fn give_back_screen<W: Write>(out: &mut W, enhanced: bool) -> io::Result<()> {
    // Before the screen is left: a terminal that keeps a pointer shape for each screen applies the
    // reset to the one it is on, and the shape was asked for on this one.
    crate::pointer::give_back(out)?;
    give_back_modes(out, enhanced)?;
    crate::title::give_back(out)
}

/// Give back every mode [`ask_for_modes`] asked for.
pub(super) fn give_back_modes<W: Write>(out: &mut W, enhanced: bool) -> io::Result<()> {
    // Popped before the modes below, so the stack is unwound in the order it was built.
    if enhanced {
        execute!(out, PopKeyboardEnhancementFlags)?;
    }
    execute!(
        out,
        DisableBracketedPaste,
        DisableFocusChange,
        DisableMouseCapture,
        LeaveAlternateScreen
    )?;
    out.flush()
}

/// Whether the terminal understands the request for disambiguated keys.
///
/// Asked once and remembered, because answering means writing a query and waiting for a reply, and
/// doing that on every handover to an editor would cost a round trip each time.
pub(super) fn enhanced_keys() -> bool {
    enhanced(keyboard_reply())
}

/// Whether to ask for disambiguated keys, given what the terminal said about them: only where it said
/// it understands them (INPUT-33). A terminal that gave no answer in time is one that does not, since
/// a request it does not understand is left on the screen as text.
pub(super) fn enhanced(reply: Option<bool>) -> bool {
    reply.unwrap_or(false)
}

/// Whether the terminal answered the keyboard query at all, which ends with the primary device
/// attributes request. One that did not will not answer the graphics query either, since that ends
/// with the same request, so it is not asked and its wait is not spent (#3846).
pub(super) fn terminal_answers_queries() -> bool {
    keyboard_reply().is_some()
}

/// The keyboard query's answer, or `None` where the terminal gave none in time.
///
/// The query ends with the primary device attributes request, which a terminal answers whatever it
/// supports, and that reply ends the wait, so the bound is spent only where nothing answers: a pty
/// with nobody behind it, a driver, or an ssh link slower than the bound. Half a second covers an
/// ssh round trip across continents, and is a quarter of the two seconds crossterm waits, which were
/// before the first frame (#3846). A reply later than that is read as an internal event, never as a
/// key, and the session goes without disambiguated keys, which are asked for only where the
/// terminal said it understands (INPUT-33).
fn keyboard_reply() -> Option<bool> {
    use ratatui::crossterm::terminal::supports_keyboard_enhancement_within;
    use std::sync::OnceLock;
    static SUPPORTED: OnceLock<Option<bool>> = OnceLock::new();
    *SUPPORTED.get_or_init(|| supports_keyboard_enhancement_within(KEYBOARD_QUERY_BOUND).ok())
}

/// How long the keyboard query waits for a terminal that answers nothing.
pub(super) const KEYBOARD_QUERY_BOUND: Duration = Duration::from_millis(500);

/// Hand the terminal to the user's editor, and take back whatever they saved.
///
/// The editor gets the terminal properly rather than sharing it: raw mode off, the alternate
/// screen left, the mouse and paste modes given back. A full-screen editor drawing over an
/// interface that still believes it owns the screen is the alternative, and neither of them
/// would be legible.
///
/// The screen is cleared on the way back because the alternate screen came back empty while the
/// interface still holds the frame it drew before leaving. Without it the first redraw sends only
/// what changed, over a screen that has nothing under it.
pub(super) fn edit_prompt(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    session: &mut Session,
) -> io::Result<()> {
    let edited = handed_over(
        terminal,
        give_back_for_a_program,
        || crate::editor::edit(session.input()),
        |terminal| take_again_from_a_program(terminal, session.mouse_captured()),
    )?;

    match edited {
        Ok(line) => session.take_edited(line),
        // Said rather than swallowed: an editor that would not start looks exactly like a key
        // that does nothing, and the user has no other way to tell the two apart.
        Err(failure) => session.note(failure.to_string()),
    }
    Ok(())
}

/// Hand the terminal to the editor for the selected memory, and save what comes back.
///
/// The editor gets the terminal the way a prompt's editor does. A turn of this bot already
/// running is refused before the editor starts. A refusal is said on the bots pane.
///
/// `running` is read before the handover. The session stays borrowed across the editor, and the
/// closure that gives the terminal back cannot see it.
pub(super) fn edit_memory(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    held: &mut Held<'_>,
    shown: &crate::memory_view::Shown,
) -> io::Result<()> {
    let running = held.session.bots().memory_turn_is_running();
    let mouse = held.session.mouse_captured();
    let edited = handed_over(
        terminal,
        give_back_for_a_program,
        || crate::memory_view::save_from_editor(shown, running, crate::memory_view::edit),
        |terminal| take_again_from_a_program(terminal, mouse),
    )?;
    if let Err(refused) = edited {
        held.session.bots_mut().say(refused);
    }
    Ok(())
}

/// Hand the transcript to the user's editor, and take nothing back from it.
///
/// The terminal is given up and taken back the way it is for a prompt, since an editor needs the
/// screen. Nothing is read afterwards: the file was a look at the record, not a draft of it.
pub(super) fn show_transcript(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    session: &mut Session,
) -> io::Result<()> {
    let text = render::as_text(session);

    let shown = handed_over(
        terminal,
        give_back_for_a_program,
        || crate::editor::show(&text),
        |terminal| take_again_from_a_program(terminal, session.mouse_captured()),
    )?;

    // Said rather than swallowed, for the reason the prompt's editor says it: an editor that
    // would not start looks exactly like a key that does nothing.
    if let Err(failure) = shown {
        session.note(failure.to_string());
    }
    Ok(())
}

/// Hand the terminal to the user's editor on a file, at the line a click on its path named, and take
/// nothing back from it.
///
/// The terminal is given up and taken back the way it is for a prompt, since an editor needs the
/// screen. The file is the person's own and is neither copied nor read afterwards. A failure is said
/// rather than swallowed, for the reason the prompt's editor says it: an editor that would not start
/// looks exactly like a click that did nothing.
pub(super) fn open_file_in_editor(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    session: &mut Session,
    file: &std::path::Path,
    line: Option<u32>,
    column: Option<u32>,
) -> io::Result<()> {
    let opened = handed_over(
        terminal,
        give_back_for_a_program,
        || crate::editor::open_file(file, line, column),
        |terminal| take_again_from_a_program(terminal, session.mouse_captured()),
    )?;

    if let Err(failure) = opened {
        session.note(failure.to_string());
    }
    Ok(())
}

/// Hand the terminal to the user's editor on the body of a write that is waiting for an answer, and
/// take back what they saved.
///
/// The terminal is given up and taken back the way it is for a prompt, and for the same reason: an
/// editor needs the screen. `mouse` is whether capture was on, read by the caller because the
/// session cannot be borrowed while the prompt that called this is open. What comes back is text
/// for the write prompt to put to the person again, so a failure is returned as the sentence the
/// prompt says, rather than noted on a transcript the prompt is drawn over.
pub(super) fn edit_body(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    mouse: bool,
    body: &str,
    path: &str,
) -> Result<String, String> {
    let edited = handed_over(
        terminal,
        |terminal| {
            hand_back_terminal(terminal.backend_mut())?;
            // A cursor that cannot be shown does not stop the editor from running.
            let _ = terminal.show_cursor();
            Ok(())
        },
        || crate::editor::edit_body(body, &crate::editor::scratch_extension(path)),
        |terminal| take_again_from_a_program(terminal, mouse),
    )
    .map_err(|error| error.to_string())?;

    edited.map_err(|failure| failure.to_string())
}

/// Run `run` with the terminal given away: given back before it, taken again after it. The one place
/// the order of a handover is written, and every handover goes through it: the editor a prompt is
/// written in, the viewer a transcript is read in, the editor opened on a file, the editor a write's
/// body is changed in, and the shell a stop leaves the terminal to (INPUT-33, INPUT-47).
///
/// The order is the whole of what a handover owes the program that takes the terminal. The modes are
/// given back before it runs, because a program started over a screen of its own with mouse reporting
/// on gets reports it did not ask for, and taken again after it, because a session that does not take
/// the terminal again is a screen nobody draws on. So nothing runs when the terminal could not be
/// given back, and the terminal is taken again whatever the program did. What the program reports is
/// the caller's to say, which is why a failure of its own is carried back in `R` and not raised here.
///
/// Generic in what it holds so the order can be watched without a terminal, which a test does not
/// have.
pub(super) fn handed_over<T, R>(
    held: &mut T,
    give_back: impl FnOnce(&mut T) -> io::Result<()>,
    run: impl FnOnce() -> R,
    take_again: impl FnOnce(&mut T) -> io::Result<()>,
) -> io::Result<R> {
    give_back(held)?;
    let ran = run();
    take_again(held)?;
    Ok(ran)
}

/// What a handover to a program that draws on the terminal gives back: the modes the session asked
/// for, and then the cursor, which the session hides while it draws.
pub(super) fn give_back_for_a_program(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
) -> io::Result<()> {
    hand_back_terminal(terminal.backend_mut())?;
    terminal.show_cursor()
}

/// What a handover takes again once the program has returned: the modes, and a clear screen.
///
/// The screen is cleared because the alternate screen came back empty while the interface still holds
/// the frame it drew before leaving. Without it the first redraw sends only what changed, over a
/// screen that has nothing under it.
pub(super) fn take_again_from_a_program(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    mouse: bool,
) -> io::Result<()> {
    take_over_terminal(terminal.backend_mut(), mouse)?;
    terminal.clear()
}

/// Stop this process the way the terminal would have on Ctrl-Z, and return once it is continued.
///
/// The session holds the terminal in raw mode, so the driver never turns the key into `SIGTSTP`
/// and this sends it instead (INPUT-47). It goes to the whole process group, as the driver sends
/// it: a session started in a pipeline or by a wrapper has other members, and a shell reports a job
/// stopped only when every member of its group has, so one left running would leave the shell
/// waiting on a job it cannot tell is not done. A command a turn started leads a group of its own
/// (RUN-11) and is not reached.
///
/// Sent from the thread that reads the terminal, which leads the process, so the signal is
/// delivered before the call returns and what follows it runs only after `SIGCONT`.
#[cfg(unix)]
pub(super) fn stop_until_continued() -> io::Result<()> {
    rustix::process::kill_current_process_group(rustix::process::Signal::TSTP)
        .map_err(io::Error::from)
}

/// Make `attempt` again for as long as it reports that a signal interrupted it.
///
/// A session the shell continues with `bg` is outside the terminal's foreground group, and a
/// process there is stopped by the terminal at the first mode it sets (INPUT-47). The call that was
/// stopped reports itself interrupted when `fg` continues the session, and the same call made again
/// is the one that works. Every pass either succeeds or stops the process again, so this does not
/// spin, and any other failure is returned as it came.
#[cfg(unix)]
pub(super) fn until_not_interrupted<T>(
    mut attempt: impl FnMut() -> io::Result<T>,
) -> io::Result<T> {
    loop {
        match attempt() {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            settled => return settled,
        }
    }
}

/// Give the terminal to the shell, stop until the shell continues the session, and take it back.
///
/// The terminal is given up and taken again as it is for an editor, through the same two functions,
/// so the modes the session asks for are the ones it gives back (INPUT-33). The session is not
/// touched: the line, the caret and what is attached are where they were when the key was pressed.
///
/// The screen is cleared on the way back for the reason an editor's is. The alternate screen is
/// empty, and the interface holds the frame it drew before leaving, so a redraw that sent only what
/// changed would paint over nothing.
#[cfg(unix)]
pub(super) fn suspend_session(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    session: &mut Session,
) -> io::Result<()> {
    let mouse = session.mouse_captured();
    let mut failure = None;

    let taken_again = handed_over(
        terminal,
        give_back_for_a_program,
        || failure = stop_until_continued().err(),
        |terminal| {
            until_not_interrupted(|| take_over_terminal(terminal.backend_mut(), mouse))?;
            terminal.clear()
        },
    );

    // Said rather than swallowed, for the reason an editor that will not start is: a key that
    // does nothing and explains nothing reads as an interface that has stopped answering. Before
    // the terminal's own failure is returned, which ends the session and takes the note with it.
    if let Some(failure) = failure {
        session.note(t!(suspend_failed, reason = failure.to_string()));
    }
    taken_again
}
