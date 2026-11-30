//! Colour in a terminal that cannot draw 24-bit colour.
//!
//! Apple's Terminal does not read the `38;2;r;g;b` form: it takes pieces of it as other
//! attributes, so shades come out as the wrong colours and a picture drawn in half blocks is a
//! scatter of them. It does draw the 256-colour palette, so every shade in a frame is replaced
//! with the nearest entry of it ([`reduce`]) before the frame is written.

use std::sync::atomic::{AtomicBool, Ordering};

use ratatui::buffer::Buffer;
use ratatui::style::Color;

static REDUCED: AtomicBool = AtomicBool::new(false);

/// Read which terminal this is, once, before anything is drawn.
pub fn sense() {
    REDUCED.store(
        crate::apple_terminal(std::env::var_os("TERM_PROGRAM").as_deref()),
        Ordering::Relaxed,
    );
}

#[cfg(test)]
thread_local! {
    /// What a test on this thread has chosen for the reduction, in place of the terminal's.
    static FORCED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Whether frames are reduced to the 256-colour palette in this terminal.
fn needed() -> bool {
    #[cfg(test)]
    if let Some(forced) = FORCED.get() {
        return forced;
    }
    REDUCED.load(Ordering::Relaxed)
}

/// Run `run` with the reduction on for this thread only, so a test can draw a frame as Apple's
/// Terminal gets it without a process-wide switch under the tests running beside it.
#[cfg(test)]
pub(crate) fn reducing<R>(run: impl FnOnce() -> R) -> R {
    struct Restore(Option<bool>);
    impl Drop for Restore {
        fn drop(&mut self) {
            FORCED.set(self.0);
        }
    }
    let _restore = Restore(FORCED.replace(Some(true)));
    run()
}

/// Replace every shade in `buffer` with the nearest palette entry, where the terminal needs it.
pub fn reduce(buffer: &mut Buffer) {
    if needed() {
        reduce_always(buffer);
    }
}

fn reduce_always(buffer: &mut Buffer) {
    for cell in &mut buffer.content {
        cell.fg = nearest(cell.fg);
        cell.bg = nearest(cell.bg);
        cell.underline_color = nearest(cell.underline_color);
    }
}

fn nearest(color: Color) -> Color {
    match color {
        Color::Rgb(red, green, blue) => Color::Indexed(index_of(red, green, blue)),
        other => other,
    }
}

/// The channel values of the 6x6x6 colour cube, entries 16 to 231.
const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];

/// The palette entry nearest to a shade, among the cube and the 24 greys (entries 232 to 255).
/// The first sixteen are left alone: a terminal repaints them.
fn index_of(red: u8, green: u8, blue: u8) -> u8 {
    let step = |channel: u8| {
        (0..LEVELS.len())
            .min_by_key(|&at| LEVELS[at].abs_diff(channel))
            .unwrap_or(0)
    };
    let (r, g, b) = (step(red), step(green), step(blue));
    let cube = (
        u8::try_from(16 + 36 * r + 6 * g + b).unwrap_or(16),
        (LEVELS[r], LEVELS[g], LEVELS[b]),
    );

    let average = (u16::from(red) + u16::from(green) + u16::from(blue)) / 3;
    let grey_at = u8::try_from(average.saturating_sub(8) / 10)
        .unwrap_or(23)
        .min(23);
    let grey_level = 8 + 10 * grey_at;
    let grey = (232 + grey_at, (grey_level, grey_level, grey_level));

    let distance = |(r2, g2, b2): (u8, u8, u8)| {
        let d = |a: u8, b: u8| u32::from(a.abs_diff(b)).pow(2);
        d(red, r2) + d(green, g2) + d(blue, b2)
    };
    if distance(grey.1) < distance(cube.1) {
        grey.0
    } else {
        cube.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::layout::Rect;
    use ratatui::style::Style;

    /// Pure colours land on the cube corners, greys on the grey ramp, and nothing lands in the
    /// sixteen a terminal repaints.
    #[test]
    fn shades_map_to_the_nearest_of_the_256_palette() {
        assert_eq!(index_of(255, 0, 0), 196);
        assert_eq!(index_of(0, 0, 0), 16);
        assert_eq!(index_of(255, 255, 255), 231);
        assert_eq!(index_of(0xA0, 0xA0, 0xA0), 247);
        for red in (0..=255).step_by(15) {
            for green in (0..=255).step_by(15) {
                for blue in (0..=255).step_by(15) {
                    assert!(index_of(red, green, blue) >= 16);
                }
            }
        }
    }

    /// Named and indexed colours are the terminal's own and are left alone.
    #[test]
    fn named_colours_are_left_as_they_are() {
        for color in [Color::Reset, Color::Red, Color::Indexed(9)] {
            assert_eq!(nearest(color), color);
        }
    }

    /// Any terminal but Apple's keeps its shades: nothing in a test turns the reduction on, so
    /// `reduce` must leave a frame as it was.
    #[test]
    fn a_frame_is_left_alone_where_the_terminal_draws_24_bit_colour() {
        let mut buffer = Buffer::empty(Rect::new(0, 0, 1, 1));
        buffer.set_string(0, 0, "a", Style::default().fg(Color::Rgb(255, 86, 1)));
        reduce(&mut buffer);
        assert_eq!(buffer[(0, 0)].fg, Color::Rgb(255, 86, 1));
    }

    /// Every channel of every cell is reduced, so no shade reaches the terminal.
    #[test]
    fn a_reduced_buffer_holds_no_shades() {
        let mut buffer = Buffer::empty(Rect::new(0, 0, 2, 1));
        buffer.set_string(
            0,
            0,
            "ab",
            Style::default()
                .fg(Color::Rgb(255, 86, 1))
                .bg(Color::Rgb(0x76, 0x86, 0xEC)),
        );
        reduce_always(&mut buffer);
        for cell in &buffer.content {
            assert!(matches!(cell.fg, Color::Indexed(_)), "{:?}", cell.fg);
            assert!(matches!(cell.bg, Color::Indexed(_)), "{:?}", cell.bg);
        }
    }
}
