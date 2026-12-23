//! The inks the interface draws itself in.
//!
//! Under the `brave` theme, meaning-bearing shades are mixed rather than taken from the sixteen
//! named slots a terminal repaints, and green for finished, red for failed and yellow for running
//! stay named so they read against whatever palette the person chose for their terminal. A named
//! theme chosen with `/theme` paints every role from that table, including the background, so two
//! roles cannot collapse because the terminal remapped a slot.
//!
//! `NO_COLOR` in the environment outranks both: every role takes the terminal's own ink, and this
//! program adds none of its own.

use bravebot_i18n::t;
use ratatui::style::{Color, Modifier, Style};
use serde::Deserialize;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

/// A colour as the three channels it is mixed from, for the one place that interpolates between
/// two of them, and for the inks that change with the terminal's background.
pub type Rgb = (u8, u8, u8);

/// Brave orange, which opens the wordmark.
///
/// A literal because the sixteen named colours have nothing near it.
pub const BRAND: Rgb = (255, 86, 1);

/// The deeper orange the wordmark passes through halfway along its gradient.
pub const BRAND_DEEP: Rgb = (255, 64, 0);

/// The red-orange the wordmark's gradient ends in.
pub const BRAND_RED: Rgb = (255, 31, 1);

/// The three colours the wordmark and the face beside it are drawn through under `brave`.
pub const BRAND_STOPS: [Rgb; 3] = [BRAND, BRAND_DEEP, BRAND_RED];

/// Brand primary on a dark background: the line being typed, the echo of it, and the chrome
/// that belongs to the person at the keyboard.
pub const BRAND_PRIMARY_DARK: Rgb = (0x76, 0x86, 0xEC);

/// Brand primary on a light background. The dark-background shade washes out there, so this
/// one is deeper rather than the same colour hoped to work on both.
pub const BRAND_PRIMARY_LIGHT: Rgb = (0x43, 0x4F, 0xCF);

/// What an aside is drawn in on a dark terminal background.
///
/// Bright black is the slot a terminal offers for this, and it is the one slot schemes disagree
/// about most: measured across the 606 schemes in the iTerm2 collection, it falls below 4.5:1
/// against its own background in 88% of the dark ones and bottoms out near 1.8:1. A shade holds
/// the contrast where it was put while still receding behind the scheme's own foreground.
pub const MUTED_ON_DARK: Rgb = (0xA0, 0xA0, 0xA0);

/// The same ink on a light background, deeper for the reason brand primary is.
pub const MUTED_ON_LIGHT: Rgb = (0x50, 0x50, 0x50);

/// What accent draws on a dark terminal background: a line bound for a shell rather than for the
/// model, and a directory rather than a file.
///
/// Magenta is the slot this took, and none of what it distinguishes is a meaning the terminal
/// owns, so it is not one of the three that stay named. Slot 5 is also the slot a scheme is free
/// to paint anywhere, including next to its own brand primary, which is the ink accent is read
/// against in the `@` list and in the input box. A shade holds the distinction where it was put.
pub const ACCENT_ON_DARK: Rgb = (0xC9, 0x7B, 0xE0);

/// The same ink on a light background, deeper for the reason brand primary is: the
/// dark-background shade washes out against a pale page.
pub const ACCENT_ON_LIGHT: Rgb = (0x8A, 0x2B, 0xA5);

/// What the session says in its own voice under `brave`, on a dark terminal background: the trust
/// answer, the auto-vetting and compaction notes, an unavailable confinement, a status report.
///
/// A teal, so that a note which reports nothing wrong does not read as an error. Orange and red
/// are left to the refusals. Yellow is spoken for twice over: a call still running, and the margin
/// down every block of content the planner may not read. A note from the interface itself is
/// neither of those, and drawing it in the same ink said it was.
pub const NOTE_ON_DARK: Rgb = (0x7F, 0xC4, 0xD4);

/// The same ink on a light background, deeper for the reason brand primary is.
pub const NOTE_ON_LIGHT: Rgb = (0x2E, 0x7D, 0x8C);

/// A keyword of a fenced block or a write's hunk, coloured by the tokenizer in
/// [`crate::syntax`], on a dark terminal background.
///
/// A shade of its own rather than a reuse of accent or primary: both already carry a meaning on
/// this same screen (shell mode against ordinary mode, a directory against a file, the line being
/// typed), and a token this program coloured for an unrelated reason would read as that meaning.
pub const SYNTAX_KEYWORD_ON_DARK: Rgb = (0x4F, 0xA8, 0xE0);

/// The same ink on a light background, deeper for the reason brand primary is.
pub const SYNTAX_KEYWORD_ON_LIGHT: Rgb = (0x1D, 0x5E, 0x8C);

/// A string literal of a fenced block or a write's hunk, on a dark terminal background.
pub const SYNTAX_STRING_ON_DARK: Rgb = (0x8D, 0xC3, 0x6B);

/// The same ink on a light background, deeper for the reason brand primary is.
pub const SYNTAX_STRING_ON_LIGHT: Rgb = (0x4B, 0x80, 0x2E);

/// A numeric literal of a fenced block or a write's hunk, on a dark terminal background.
pub const SYNTAX_NUMBER_ON_DARK: Rgb = (0xD9, 0xA6, 0x66);

/// The same ink on a light background, deeper for the reason brand primary is.
pub const SYNTAX_NUMBER_ON_LIGHT: Rgb = (0x8A, 0x5E, 0x1E);

/// The name of the default theme: follow the terminal, mix only the inks that have to be a shade.
pub const BRAVE: &str = "brave";

/// The theme a stored or typed name means, resolving the names the default has been called before.
///
/// `system` was the earlier name for it, and that is what a file an older version wrote still says.
fn canonical(name: &str) -> &str {
    match name {
        "system" => BRAVE,
        other => other,
    }
}

/// What a theme does that its name does not say, drawn under the list in `/theme`.
///
/// Whether the inks came from the background sensed at startup is the one property no name on the
/// list carries: `brave` names who it is from, and a family names a scheme without saying it has
/// two halves. Everything else about a theme is the same table of shades wherever it is opened.
pub fn hint(theme: &Theme) -> Option<&'static str> {
    theme.adapts.then_some(t!(theme_follows_terminal))
}

/// Every semantic ink the interface draws itself in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette {
    pub background: Color,
    pub text: Color,
    pub muted: Color,
    pub ok: Color,
    pub fail: Color,
    pub running: Color,
    pub accent: Color,
    pub note: Color,
    pub primary: Color,
    /// A keyword a fenced block or a write's hunk is tokenized into, by [`crate::syntax`].
    pub syntax_keyword: Color,
    /// A string literal a fenced block or a write's hunk is tokenized into.
    pub syntax_string: Color,
    /// A numeric literal a fenced block or a write's hunk is tokenized into.
    pub syntax_number: Color,
    /// Whether the session frame fills with [`Self::background`] before chrome is drawn.
    pub paints_background: bool,
}

/// A theme on offer: its name and how it looks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    pub name: String,
    pub palette: Palette,
    /// Whether these inks were picked for the background sensed at startup, which is the one
    /// thing about a theme that a person cannot read off its name.
    pub adapts: bool,
    /// Whether the picker lists this theme, as against only resolving it by name.
    pub listed: bool,
}

impl Theme {
    fn builtin(name: &'static str, palette: Palette) -> Self {
        Self {
            name: name.to_string(),
            palette,
            adapts: false,
            listed: true,
        }
    }

    fn adapting(mut self) -> Self {
        self.adapts = true;
        self
    }

    fn pinned(mut self) -> Self {
        self.listed = false;
        self
    }
}

static LIGHT: AtomicBool = AtomicBool::new(false);
static SENSED: AtomicBool = AtomicBool::new(false);

/// Whether the interface adds no colour of its own, from `NO_COLOR` in the environment.
static PLAIN: AtomicBool = AtomicBool::new(false);

/// Claim the theme for one test, until the returned guard is dropped.
///
/// The theme in force is one per process and every test in a binary shares it, so a test that puts
/// one in force otherwise decides what a test running beside it draws in. Held by the tests that
/// read a colour as well as the ones that change it: the reader is the half that fails.
#[cfg(test)]
pub(crate) fn exclusive() -> std::sync::MutexGuard<'static, ()> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn current() -> &'static Mutex<(String, Palette)> {
    static CURRENT: OnceLock<Mutex<(String, Palette)>> = OnceLock::new();
    CURRENT.get_or_init(|| Mutex::new((BRAVE.to_string(), brave_palette(false))))
}

/// The palette in force right now.
pub fn palette() -> Palette {
    let chosen = current()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .1
        .clone();
    drawn_from(chosen, no_color())
}

/// The palette actually drawn from, given the one chosen and whether any colour is wanted.
///
/// The answer about colour is taken as an argument rather than read here so that the rule can be
/// checked without putting a process-wide switch in force under every other test in this binary.
fn drawn_from(chosen: Palette, no_color: bool) -> Palette {
    match no_color {
        true => plain_palette(),
        false => chosen,
    }
}

/// The three colours the wordmark and the face beside it are drawn through, given the theme in
/// force.
///
/// Brave's oranges under `brave`. Under any other theme, the theme's note ink, the shade halfway
/// to its fail ink, and the fail ink. In most built-in schemes those are its orange and its red,
/// so the gradient runs the way the oranges do.
pub fn mark() -> [Rgb; 3] {
    let guard = current()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    mark_of(&guard.0, &guard.1)
}

/// [`mark`] for a named theme and its palette.
///
/// A theme whose note or fail ink is a terminal slot or `none` rather than a shade keeps the
/// oranges, since there is no shade to mix a gradient from.
fn mark_of(name: &str, palette: &Palette) -> [Rgb; 3] {
    match (name, palette.note, palette.fail) {
        (BRAVE, ..) => BRAND_STOPS,
        (_, Color::Rgb(r, g, b), Color::Rgb(fr, fg, fb)) => {
            let half = |from: u8, to: u8| ((u16::from(from) + u16::from(to)) / 2) as u8;
            [
                (r, g, b),
                (half(r, fr), half(g, fg), half(b, fb)),
                (fr, fg, fb),
            ]
        }
        _ => BRAND_STOPS,
    }
}

/// The name of the theme in force right now.
pub fn name() -> String {
    current()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .0
        .clone()
}

/// Put a theme in force. Does not write to disk.
pub fn apply(theme: &Theme) {
    let mut guard = current()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *guard = (theme.name.clone(), theme.palette.clone());
}

/// Put `brave` back, with primary matched to the background last sensed.
pub fn apply_brave() {
    apply(&Theme::builtin(BRAVE, brave_palette(LIGHT.load(Ordering::Relaxed))).adapting());
}

fn with_palette<R>(f: impl FnOnce(&Palette) -> R) -> R {
    f(&palette())
}

pub fn background() -> Color {
    with_palette(|p| p.background)
}

pub fn text() -> Color {
    with_palette(|p| p.text)
}

pub fn muted() -> Color {
    with_palette(|p| p.muted)
}

pub fn ok() -> Color {
    with_palette(|p| p.ok)
}

pub fn fail() -> Color {
    with_palette(|p| p.fail)
}

pub fn running() -> Color {
    with_palette(|p| p.running)
}

pub fn accent() -> Color {
    with_palette(|p| p.accent)
}

pub fn note() -> Color {
    with_palette(|p| p.note)
}

/// A keyword of a fenced block or a write's hunk, where the tokenizer in [`crate::syntax`]
/// recognised one.
pub fn syntax_keyword() -> Color {
    with_palette(|p| p.syntax_keyword)
}

/// A string literal of a fenced block or a write's hunk.
pub fn syntax_string() -> Color {
    with_palette(|p| p.syntax_string)
}

/// A numeric literal of a fenced block or a write's hunk.
pub fn syntax_number() -> Color {
    with_palette(|p| p.syntax_number)
}

/// A comment of a fenced block or a write's hunk.
///
/// Shares the muted ink rather than taking a fourth mixed shade of its own: a comment is text to
/// read past rather than text to act on, which is exactly what muted already draws, everywhere
/// else this interface draws it. [`markdown::code`](crate::markdown::code) reuses a role the same
/// way, for inline code.
pub fn syntax_comment() -> Color {
    muted()
}

/// Brand primary, given the theme in force.
///
/// Under `brave`, named Cyan is a slot the terminal repaints, and it was the same slot on a light
/// theme and a dark one. These two shades are mixed so each stays distinct against the background
/// it is for. Under a named theme, the theme's own primary is used.
pub fn brand_primary() -> Color {
    with_palette(|p| p.primary)
}

/// The ink to draw on top of a fill of brand primary.
///
/// A row filled with the accent colour needs its text picked for that fill rather than for the
/// background it covers: the palette's own text ink is chosen to contrast with the page, which is
/// the one thing that colour is no longer behind. Black or white, by how light the fill is, so the
/// same rule holds for a theme whose primary is pale and one whose primary is nearly black.
///
/// A primary that is a named slot rather than a shade is drawn on in black, since the terminal is
/// free to paint that slot anything and the brighter half of the sixteen is the usual choice.
pub fn on_primary() -> Color {
    ink_on(brand_primary())
}

/// The ink for text over a fill of that colour.
///
/// A fill of the terminal's own background is not a fill: the row is the page it sits on, so what
/// goes over it is the page's own ink. That is the case under `NO_COLOR`, where every role is the
/// terminal's own, and also under a theme whose primary is given as `none`. Black over either one
/// is this program painting the row after all, in the one colour it was told not to on a dark
/// terminal.
fn ink_on(fill: Color) -> Color {
    match fill {
        Color::Reset => Color::Reset,
        Color::Rgb(red, green, blue) if !is_light(red, green, blue) => Color::White,
        _ => Color::Black,
    }
}

/// Whether a shade is light enough to want dark text on it.
///
/// The usual weighting of the channels by how much each contributes to perceived brightness, which
/// is what decides legibility rather than the arithmetic mean of three numbers.
fn is_light(red: u8, green: u8, blue: u8) -> bool {
    let luminance = 0.299 * f32::from(red) + 0.587 * f32::from(green) + 0.114 * f32::from(blue);
    luminance > 128.0
}

/// How a row the cursor is on is told apart from the rows around it.
///
/// A fill of brand primary, and reverse video where no colour is drawn. A cursor is not a
/// decoration: a list nobody can see their place in cannot be walked at all, so this is the one
/// distinction `NO_COLOR` does not take away. Reverse video is available because it is not a
/// colour, and it asks the terminal to swap the two inks the person already chose.
pub fn picked_out() -> Style {
    picked_out_in(brand_primary(), no_color())
}

/// The same, given the fill and whether any colour is wanted, so the rule can be checked without
/// a process-wide switch in force under every other test in this binary.
fn picked_out_in(fill: Color, no_color: bool) -> Style {
    match no_color {
        true => Style::default().add_modifier(Modifier::REVERSED),
        false => Style::default().bg(fill),
    }
}

pub fn paints_background() -> bool {
    with_palette(|p| p.paints_background)
}

/// Every role in the terminal's own ink, for a person who asked for no colour.
///
/// Reset rather than a black and white pair, because what was asked for is that this program add
/// no colour, not that it choose two. A terminal already has a foreground and a background its
/// user configured, and those are what every role takes.
///
/// Distinctions this interface draws in colour alone are lost here, and that is the request. The
/// margin down a block of untrusted content, the bar, the glyphs and the words are all still
/// drawn, because none of them is a colour.
pub(crate) fn plain_palette() -> Palette {
    Palette {
        background: Color::Reset,
        text: Color::Reset,
        muted: Color::Reset,
        ok: Color::Reset,
        fail: Color::Reset,
        running: Color::Reset,
        accent: Color::Reset,
        note: Color::Reset,
        primary: Color::Reset,
        syntax_keyword: Color::Reset,
        syntax_string: Color::Reset,
        syntax_number: Color::Reset,
        paints_background: false,
    }
}

/// The `brave` palette for a light or dark terminal background.
pub fn brave_palette(light: bool) -> Palette {
    Palette {
        background: Color::Reset,
        text: Color::Reset,
        muted: muted_on(light),
        ok: Color::Green,
        fail: Color::Red,
        running: Color::Yellow,
        accent: accent_on(light),
        note: note_on(light),
        primary: brand_primary_on(light),
        syntax_keyword: syntax_keyword_on(light),
        syntax_string: syntax_string_on(light),
        syntax_number: syntax_number_on(light),
        paints_background: false,
    }
}

fn muted_on(light: bool) -> Color {
    rgb(if light { MUTED_ON_LIGHT } else { MUTED_ON_DARK })
}

fn note_on(light: bool) -> Color {
    rgb(if light { NOTE_ON_LIGHT } else { NOTE_ON_DARK })
}

fn brand_primary_on(light: bool) -> Color {
    rgb(if light {
        BRAND_PRIMARY_LIGHT
    } else {
        BRAND_PRIMARY_DARK
    })
}

fn accent_on(light: bool) -> Color {
    rgb(if light {
        ACCENT_ON_LIGHT
    } else {
        ACCENT_ON_DARK
    })
}

fn syntax_keyword_on(light: bool) -> Color {
    rgb(if light {
        SYNTAX_KEYWORD_ON_LIGHT
    } else {
        SYNTAX_KEYWORD_ON_DARK
    })
}

fn syntax_string_on(light: bool) -> Color {
    rgb(if light {
        SYNTAX_STRING_ON_LIGHT
    } else {
        SYNTAX_STRING_ON_DARK
    })
}

fn syntax_number_on(light: bool) -> Color {
    rgb(if light {
        SYNTAX_NUMBER_ON_LIGHT
    } else {
        SYNTAX_NUMBER_ON_DARK
    })
}

/// Read whether the person asked for no colour, once, before anything is drawn.
///
/// Held in a static rather than asked of the environment per ink, because every span the
/// interface draws reads a colour, and a lookup that locks the environment and allocates would be
/// paid thousands of times a frame.
pub fn sense_no_color() {
    PLAIN.store(
        crate::asked_for(std::env::var_os("NO_COLOR").as_deref()),
        Ordering::Relaxed,
    );
}

/// Whether the interface adds no colour of its own.
pub fn no_color() -> bool {
    PLAIN.load(Ordering::Relaxed)
}

/// Read whether the terminal is light, once, before anything is drawn in brand primary.
///
/// Later handovers of the tty (an editor, then back) must not query again: a round trip on every
/// return would delay the first frame after an edit, and the background does not change for it.
///
/// After sensing, rebuilds the `brave` palette if that is what is in force, so primary matches.
pub fn sense(out: &mut impl Write) {
    // Nothing is drawn in a shade picked for the background when nothing is drawn in a shade at
    // all, and the question costs a round trip that holds whatever was typed into it until the
    // first frame (INPUT-52).
    if no_color() {
        return;
    }
    if SENSED.swap(true, Ordering::Relaxed) {
        return;
    }
    let light = light_background(out);
    LIGHT.store(light, Ordering::Relaxed);
    let mut guard = current()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if guard.0 == BRAVE {
        guard.1 = brave_palette(light);
    }
}

/// Load the stored theme name, or `brave` when nothing was chosen or the name is unknown.
pub fn restore_saved() {
    let chosen = bravebot_session::store::load_theme().unwrap_or_else(|| BRAVE.to_string());
    if let Some(theme) = find(&chosen) {
        apply(&theme);
    } else {
        apply_brave();
    }
}

/// Every theme on offer: built-ins first, then user JSON from `~/.bravebot/themes`.
///
/// `brave` stays at the top; every other name is alphabetical so a growing list stays scannable.
pub fn offered() -> Vec<Theme> {
    let mut themes = builtins();
    for theme in load_user_themes() {
        if let Some(existing) = themes.iter_mut().find(|t| t.name == theme.name) {
            *existing = theme;
        } else {
            themes.push(theme);
        }
    }
    sort_brave_first(&mut themes);
    themes
}

/// The themes the picker lists.
///
/// Everything on offer but the polarity-pinned half of a family, which would double three rows
/// into six for a choice almost nobody makes. The half in use is listed even so, since a picker
/// that cannot show what is already in force has nothing to open on.
pub fn listed(current: &str) -> Vec<Theme> {
    let current = canonical(current);
    offered()
        .into_iter()
        .filter(|theme| theme.listed || theme.name == current)
        .collect()
}

/// Find a theme by name among those on offer.
pub fn find(name: &str) -> Option<Theme> {
    let name = canonical(name);
    offered().into_iter().find(|theme| theme.name == name)
}

/// Built-in themes. Hex values are from each scheme's published terminal / palette ports
/// (Catppuccin, Tokyo Night, Gruvbox, Dracula, Nord, Rosé Pine, Kanagawa, Everforest, Ayu,
/// One Dark, Solarized, GitHub Primer, Monokai, Flexoki, Oxocarbon, Cobalt2).
pub fn builtins() -> Vec<Theme> {
    let light = LIGHT.load(Ordering::Relaxed);
    let mut themes = vec![
        Theme::builtin(BRAVE, brave_palette(light)).adapting(),
        named(
            "catppuccin-macchiato",
            (0x24, 0x27, 0x3a),
            (0xca, 0xd3, 0xf5),
            (0x6e, 0x73, 0x8d),
            (0xa6, 0xda, 0x95),
            (0xed, 0x87, 0x96),
            (0xee, 0xd4, 0x9f),
            (0xc6, 0xa0, 0xf6),
            (0xf5, 0xa9, 0x7f),
            (0x8a, 0xad, 0xf4),
        ),
        named(
            "tokyonight",
            (0x1a, 0x1b, 0x26),
            (0xa9, 0xb1, 0xd6),
            (0x56, 0x5f, 0x89),
            (0x9e, 0xce, 0x6a),
            (0xf7, 0x76, 0x8e),
            (0xe0, 0xaf, 0x68),
            (0xbb, 0x9a, 0xf7),
            (0xff, 0x9e, 0x64),
            (0x7a, 0xa2, 0xf7),
        ),
        named(
            "tokyonight-storm",
            (0x24, 0x28, 0x3b),
            (0xc0, 0xca, 0xf5),
            (0x56, 0x5f, 0x89),
            (0x9e, 0xce, 0x6a),
            (0xf7, 0x76, 0x8e),
            (0xe0, 0xaf, 0x68),
            (0xbb, 0x9a, 0xf7),
            (0xff, 0x9e, 0x64),
            (0x7a, 0xa2, 0xf7),
        ),
        named(
            "dracula",
            (0x28, 0x2a, 0x36),
            (0xf8, 0xf8, 0xf2),
            (0x62, 0x72, 0xa4),
            (0x50, 0xfa, 0x7b),
            (0xff, 0x55, 0x55),
            (0xf1, 0xfa, 0x8c),
            (0xbd, 0x93, 0xf9),
            (0xff, 0xb8, 0x6c),
            (0x8b, 0xe9, 0xfd),
        ),
        named(
            "nord",
            (0x2e, 0x34, 0x40),
            (0xd8, 0xde, 0xe9),
            (0x4c, 0x56, 0x6a),
            (0xa3, 0xbe, 0x8c),
            (0xbf, 0x61, 0x6a),
            (0xeb, 0xcb, 0x8b),
            (0xb4, 0x8e, 0xad),
            (0xd0, 0x87, 0x70),
            (0x88, 0xc0, 0xd0),
        ),
        named(
            "rose-pine",
            (0x19, 0x17, 0x24),
            (0xe0, 0xde, 0xf4),
            (0x6e, 0x6a, 0x86),
            (0x31, 0x74, 0x8f),
            (0xeb, 0x6f, 0x92),
            (0xf6, 0xc1, 0x77),
            (0xc4, 0xa7, 0xe7),
            (0xeb, 0xbc, 0xba),
            (0x9c, 0xcf, 0xd8),
        ),
        named(
            "kanagawa",
            (0x1f, 0x1f, 0x28),
            (0xdc, 0xd7, 0xba),
            (0x72, 0x71, 0x69),
            (0x98, 0xbb, 0x6c),
            (0xc3, 0x40, 0x43),
            (0xe6, 0xc3, 0x84),
            (0x95, 0x7f, 0xb8),
            (0xff, 0xa0, 0x66),
            (0x7e, 0x9c, 0xd8),
        ),
        named(
            "everforest",
            (0x2d, 0x35, 0x3b),
            (0xd3, 0xc6, 0xaa),
            (0x85, 0x92, 0x89),
            (0xa7, 0xc0, 0x80),
            (0xe6, 0x7e, 0x80),
            (0xdb, 0xbc, 0x7f),
            (0xd6, 0x99, 0xb6),
            (0xe6, 0x98, 0x75),
            (0x7f, 0xbb, 0xb3),
        ),
        named(
            "ayu-dark",
            (0x0b, 0x0e, 0x14),
            (0xbf, 0xbd, 0xb6),
            (0x56, 0x5b, 0x66),
            (0xaa, 0xd9, 0x4c),
            (0xd9, 0x57, 0x57),
            (0xff, 0xb4, 0x54),
            (0xd2, 0xa6, 0xff),
            (0xff, 0x8f, 0x40),
            (0x59, 0xc2, 0xff),
        ),
        named(
            "one-dark",
            (0x28, 0x2c, 0x34),
            (0xab, 0xb2, 0xbf),
            (0x5c, 0x63, 0x70),
            (0x98, 0xc3, 0x79),
            (0xe0, 0x6c, 0x75),
            (0xe5, 0xc0, 0x7b),
            (0xc6, 0x78, 0xdd),
            (0xd1, 0x9a, 0x66),
            (0x61, 0xaf, 0xef),
        ),
        named(
            "github-dark",
            (0x0d, 0x11, 0x17),
            (0xe6, 0xed, 0xf3),
            (0x84, 0x8d, 0x97),
            (0x3f, 0xb9, 0x50),
            (0xf8, 0x51, 0x49),
            (0xd2, 0x99, 0x22),
            (0xa3, 0x71, 0xf7),
            (0xdb, 0x6d, 0x28),
            (0x44, 0x93, 0xf8),
        ),
        named(
            "monokai",
            (0x27, 0x28, 0x22),
            (0xf8, 0xf8, 0xf2),
            (0x75, 0x71, 0x5e),
            (0xa6, 0xe2, 0x2e),
            (0xf9, 0x26, 0x72),
            (0xe6, 0xdb, 0x74),
            (0xae, 0x81, 0xff),
            (0xfd, 0x97, 0x1f),
            (0x66, 0xd9, 0xef),
        ),
        named(
            "flexoki-dark",
            (0x10, 0x0f, 0x0f),
            (0xce, 0xcd, 0xc3),
            (0x87, 0x85, 0x80),
            (0x87, 0x9a, 0x39),
            (0xd1, 0x4d, 0x41),
            (0xd0, 0xa2, 0x15),
            (0xa0, 0x2f, 0x6f),
            (0xda, 0x70, 0x2c),
            (0x43, 0x85, 0xbe),
        ),
        named(
            "oxocarbon",
            (0x16, 0x16, 0x16),
            (0xf2, 0xf4, 0xf8),
            (0x52, 0x52, 0x52),
            (0x42, 0xbe, 0x65),
            (0xee, 0x53, 0x96),
            (0xff, 0x7e, 0xb6),
            (0xbe, 0x95, 0xff),
            (0x3d, 0xdb, 0xd9),
            (0x78, 0xa9, 0xff),
        ),
        // Wes Bos Cobalt2: https://github.com/wesbos/cobalt2-vscode
        named(
            "cobalt2",
            (0x19, 0x35, 0x49),
            (0xff, 0xff, 0xff),
            (0x5a, 0x7b, 0x92),
            (0x3a, 0xd9, 0x00),
            (0xff, 0x62, 0x8c),
            (0xff, 0xc6, 0x00),
            (0xff, 0x00, 0x88),
            (0xff, 0x9d, 0x00),
            (0x00, 0x88, 0xff),
        ),
    ];
    themes.extend(family(
        "catppuccin",
        named(
            "catppuccin-mocha",
            (0x1e, 0x1e, 0x2e),
            (0xcd, 0xd6, 0xf4),
            (0x6c, 0x70, 0x86),
            (0xa6, 0xe3, 0xa1),
            (0xf3, 0x8b, 0xa8),
            (0xf9, 0xe2, 0xaf),
            (0xcb, 0xa6, 0xf7),
            (0xfa, 0xb3, 0x87),
            (0x89, 0xb4, 0xfa),
        ),
        named(
            "catppuccin-latte",
            (0xef, 0xf1, 0xf5),
            (0x4c, 0x4f, 0x69),
            (0x9c, 0xa0, 0xb0),
            (0x40, 0xa0, 0x2b),
            (0xd2, 0x0f, 0x39),
            (0xdf, 0x8e, 0x1d),
            (0x88, 0x39, 0xef),
            (0xfe, 0x64, 0x0b),
            (0x1e, 0x66, 0xf5),
        ),
        light,
    ));
    themes.extend(family(
        "gruvbox",
        named(
            "gruvbox-dark",
            (0x28, 0x28, 0x28),
            (0xeb, 0xdb, 0xb2),
            (0x92, 0x83, 0x74),
            (0xb8, 0xbb, 0x26),
            (0xfb, 0x49, 0x34),
            (0xfa, 0xbd, 0x2f),
            (0xd3, 0x86, 0x9b),
            (0xfe, 0x80, 0x19),
            (0x83, 0xa5, 0x98),
        ),
        named(
            "gruvbox-light",
            (0xfb, 0xf1, 0xc7),
            (0x3c, 0x38, 0x36),
            (0x92, 0x83, 0x74),
            (0x79, 0x74, 0x0e),
            (0x9d, 0x00, 0x06),
            (0xb5, 0x76, 0x14),
            (0x8f, 0x3f, 0x71),
            (0xaf, 0x3a, 0x03),
            (0x07, 0x66, 0x78),
        ),
        light,
    ));
    themes.extend(family(
        "solarized",
        named(
            "solarized-dark",
            (0x00, 0x2b, 0x36),
            (0x83, 0x94, 0x96),
            (0x58, 0x6e, 0x75),
            (0x85, 0x99, 0x00),
            (0xdc, 0x32, 0x2f),
            (0xb5, 0x89, 0x00),
            (0xd3, 0x36, 0x82),
            (0xcb, 0x4b, 0x16),
            (0x26, 0x8b, 0xd2),
        ),
        named(
            "solarized-light",
            (0xfd, 0xf6, 0xe3),
            (0x65, 0x7b, 0x83),
            (0x93, 0xa1, 0xa1),
            (0x85, 0x99, 0x00),
            (0xdc, 0x32, 0x2f),
            (0xb5, 0x89, 0x00),
            (0xd3, 0x36, 0x82),
            (0xcb, 0x4b, 0x16),
            (0x26, 0x8b, 0xd2),
        ),
        light,
    ));
    sort_brave_first(&mut themes);
    themes
}

/// A scheme its authors published in both polarities: one row that follows the terminal, and the
/// two fixed palettes.
///
/// The fixed halves stay reachable by name rather than being folded away, because sensing the
/// background is a guess on a terminal that will not answer, and a person who has been guessed
/// wrong about needs a way to say so that outlives the session.
fn family(name: &'static str, dark: Theme, pale: Theme, light: bool) -> [Theme; 3] {
    let following = Theme {
        name: name.to_string(),
        palette: if light {
            pale.palette.clone()
        } else {
            dark.palette.clone()
        },
        adapts: true,
        listed: true,
    };
    [following, dark.pinned(), pale.pinned()]
}

/// `brave` first, every other name alphabetical. Used for both the compiled-in set and the list
/// after user JSON is merged in.
fn sort_brave_first(themes: &mut [Theme]) {
    themes.sort_by(
        |a, b| match (a.name.as_str() == BRAVE, b.name.as_str() == BRAVE) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            _ => a.name.cmp(&b.name),
        },
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "a theme name and the nine palette colours, each passed by position from one of the built-in themes"
)]
fn named(
    name: &'static str,
    background: Rgb,
    text: Rgb,
    muted: Rgb,
    ok: Rgb,
    fail: Rgb,
    running: Rgb,
    accent: Rgb,
    note: Rgb,
    primary: Rgb,
) -> Theme {
    // A named scheme already gives every role its own shade, so a keyword borrows the role its
    // colour already belongs to by convention, accent, rather than taking a tenth hand-picked
    // value per scheme. A string or a number cannot borrow ok, fail or running the same way: VIEW-47
    // colours a hunk's own sign in ok or fail and the quarantine bar in running, so a token drawn in
    // either would read as that mark instead of as itself. Each mixes accent with the role closest
    // to it in convention instead, landing on neither.
    let syntax_string = mix(ok, accent);
    let syntax_number = mix(running, accent);
    Theme::builtin(
        name,
        Palette {
            background: rgb(background),
            text: rgb(text),
            muted: rgb(muted),
            ok: rgb(ok),
            fail: rgb(fail),
            running: rgb(running),
            accent: rgb(accent),
            note: rgb(note),
            primary: rgb(primary),
            syntax_keyword: rgb(accent),
            syntax_string: rgb(syntax_string),
            syntax_number: rgb(syntax_number),
            paints_background: true,
        },
    )
}

/// The midpoint of two colours, channel by channel, rounded down: a shade that belongs to neither
/// input's own role, used where a named scheme's nine author-chosen colours leave no free role for
/// a string or a number to borrow without colliding with ok, fail or running.
#[expect(
    clippy::cast_possible_truncation,
    reason = "each sum is of two u8 channels widened to u16, so halving it always fits back in a u8"
)]
fn mix(a: Rgb, b: Rgb) -> Rgb {
    (
        ((a.0 as u16 + b.0 as u16) / 2) as u8,
        ((a.1 as u16 + b.1 as u16) / 2) as u8,
        ((a.2 as u16 + b.2 as u16) / 2) as u8,
    )
}

/// Directory holding user theme JSON files, inside `~/.bravebot`.
pub fn user_themes_directory() -> Option<PathBuf> {
    bravebot_session::store::directory().map(|dir| dir.join("themes"))
}

fn load_user_themes() -> Vec<Theme> {
    let Some(dir) = user_themes_directory() else {
        return Vec::new();
    };
    load_user_themes_from(&dir)
}

/// Load themes from a directory. Separate so tests need no home directory.
pub fn load_user_themes_from(dir: &Path) -> Vec<Theme> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut themes = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if stem.is_empty() || canonical(stem) == BRAVE {
            continue;
        }
        let Ok(contents) = std::fs::read_to_string(&path) else {
            continue;
        };
        if let Some(theme) = parse_user_theme(stem, &contents) {
            themes.push(theme);
        }
    }
    themes.sort_by(|a, b| a.name.cmp(&b.name));
    themes
}

#[derive(Debug, Deserialize)]
struct UserThemeFile {
    #[serde(default)]
    defs: std::collections::BTreeMap<String, String>,
    background: Option<ColourValue>,
    text: Option<ColourValue>,
    muted: Option<ColourValue>,
    ok: Option<ColourValue>,
    fail: Option<ColourValue>,
    running: Option<ColourValue>,
    accent: Option<ColourValue>,
    note: Option<ColourValue>,
    primary: Option<ColourValue>,
    syntax_keyword: Option<ColourValue>,
    syntax_string: Option<ColourValue>,
    syntax_number: Option<ColourValue>,
}

/// One ink in a theme file: a single value, or one value for each terminal background.
///
/// Neither arm of a pair is special. Both are ordinary values, so a pair composes with `defs` and
/// with `none` the way a lone value does.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum ColourValue {
    Both { dark: String, light: String },
    One(String),
}

impl ColourValue {
    fn for_background(&self, light_background: bool) -> &str {
        match self {
            Self::One(value) => value,
            Self::Both { dark, light } => {
                if light_background {
                    light
                } else {
                    dark
                }
            }
        }
    }
}

/// Parse one user theme JSON. Missing keys inherit from `brave`. A broken file yields `None`.
pub fn parse_user_theme(name: &str, contents: &str) -> Option<Theme> {
    let file: UserThemeFile = serde_json::from_str(contents).ok()?;
    let light = LIGHT.load(Ordering::Relaxed);
    let base = brave_palette(light);
    let resolve = |value: Option<&ColourValue>, fallback: Color| -> Option<Color> {
        match value {
            None => Some(fallback),
            Some(raw) => resolve_colour(raw.for_background(light), &file.defs),
        }
    };
    let background = resolve(file.background.as_ref(), base.background)?;
    let text = resolve(file.text.as_ref(), base.text)?;
    let muted = resolve(file.muted.as_ref(), base.muted)?;
    let ok = resolve(file.ok.as_ref(), base.ok)?;
    let fail = resolve(file.fail.as_ref(), base.fail)?;
    let running = resolve(file.running.as_ref(), base.running)?;
    let accent = resolve(file.accent.as_ref(), base.accent)?;
    let note = resolve(file.note.as_ref(), base.note)?;
    let primary = resolve(file.primary.as_ref(), base.primary)?;
    let syntax_keyword = resolve(file.syntax_keyword.as_ref(), base.syntax_keyword)?;
    let syntax_string = resolve(file.syntax_string.as_ref(), base.syntax_string)?;
    let syntax_number = resolve(file.syntax_number.as_ref(), base.syntax_number)?;
    let paints_background = !matches!(background, Color::Reset);
    let adapts = [
        &file.background,
        &file.text,
        &file.muted,
        &file.ok,
        &file.fail,
        &file.running,
        &file.accent,
        &file.note,
        &file.primary,
        &file.syntax_keyword,
        &file.syntax_string,
        &file.syntax_number,
    ]
    .iter()
    .any(|ink| matches!(ink, Some(ColourValue::Both { .. })));
    Some(Theme {
        name: name.to_string(),
        adapts,
        listed: true,
        palette: Palette {
            background,
            text,
            muted,
            ok,
            fail,
            running,
            accent,
            note,
            primary,
            syntax_keyword,
            syntax_string,
            syntax_number,
            paints_background,
        },
    })
}

fn resolve_colour(value: &str, defs: &std::collections::BTreeMap<String, String>) -> Option<Color> {
    let value = value.trim();
    if value == "none" {
        return Some(Color::Reset);
    }
    if let Some(hex) = value.strip_prefix('#') {
        return channel6(hex).map(rgb);
    }
    if let Some(def) = defs.get(value) {
        // One level only: a def that names another def is refused rather than chasing a cycle.
        if def == "none" {
            return Some(Color::Reset);
        }
        return def.strip_prefix('#').and_then(channel6).map(rgb);
    }
    None
}

fn rgb(channels: Rgb) -> Color {
    Color::Rgb(channels.0, channels.1, channels.2)
}

fn light_background(out: &mut impl Write) -> bool {
    #[cfg(not(unix))]
    let _ = out;
    light_from(colorfgbg(), || {
        #[cfg(unix)]
        {
            query_osc11(out)
        }
        #[cfg(not(unix))]
        {
            None
        }
    })
}

/// Whether the terminal is light, from what it said. `COLORFGBG` is taken first and the query of
/// the terminal is made only when it said nothing. A terminal that said nothing either way gets the
/// shade for a dark background.
fn light_from(colorfgbg: Option<bool>, osc11: impl FnOnce() -> Option<bool>) -> bool {
    colorfgbg.or_else(osc11).unwrap_or(false)
}

/// `COLORFGBG` is `foreground;background`, each an ANSI colour index. 7 and 15 are white.
fn colorfgbg() -> Option<bool> {
    light_from_colorfgbg(&std::env::var("COLORFGBG").ok()?)
}

fn light_from_colorfgbg(value: &str) -> Option<bool> {
    let bg = value.rsplit(';').next()?.split(':').next()?;
    let index: u8 = bg.parse().ok()?;
    Some(index == 7 || index == 15)
}

/// Rec. 709 luma. Integer so a threshold is a comparison and not a float that two call sites
/// could round differently.
///
/// This, `parse_osc11`, `channels_slash` and `channel` read the reply to the OSC 11 query, which
/// only the Unix arm of `light_background` sends, so on Windows the tests that pin the parsing are
/// all that reach them. Compiled for those rather than allowed as dead code, so a Windows binary
/// carries no parser nothing calls.
#[cfg(any(unix, test))]
fn light_from_rgb((r, g, b): Rgb) -> bool {
    2126u32 * u32::from(r) + 7152 * u32::from(g) + 722 * u32::from(b) > 1_270_000
}

#[cfg(unix)]
fn query_osc11(out: &mut impl Write) -> Option<bool> {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    use std::time::{Duration, Instant};

    write!(out, "\x1b]11;?\x07").ok()?;
    out.flush().ok()?;

    let stdin = std::io::stdin();
    let deadline = Instant::now() + Duration::from_millis(80);
    // poll/read on the tty itself, because crossterm drops OSC replies and a blocking read would
    // hang on a terminal that never answers. What else is read is a key typed meanwhile, and it
    // is handed to the event reader rather than dropped.
    let read_some = |tmp: &mut [u8]| {
        let remain = deadline.checked_duration_since(Instant::now())?;
        let timeout = Timespec::try_from(remain).ok()?;
        let mut fds = [PollFd::new(&stdin, PollFlags::IN)];
        if poll(&mut fds, Some(&timeout)).ok()? == 0 {
            return None;
        }
        rustix::io::read(&stdin, tmp).ok()
    };
    let mut typed = Vec::new();
    let rgb = read_osc11_reply(read_some, &mut typed);
    crate::input::hand_back(&typed);
    rgb.map(light_from_rgb)
}

/// Read until the reply to the background query has arrived or `read_some` gives up, and parse
/// it. Every byte read that is not part of the reply is appended to `typed`, in the order read.
///
/// `read_some` fills the slice it is given and says how much it read, or `None` once the wait is
/// over. Separated from the terminal so a test can hand it keys around a reply.
#[cfg(unix)]
fn read_osc11_reply(
    mut read_some: impl FnMut(&mut [u8]) -> Option<usize>,
    typed: &mut Vec<u8>,
) -> Option<Rgb> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 64];
    let reply = loop {
        if let Some(reply) = osc11_reply(&buf) {
            break Some(reply);
        }
        // A reply is well under this, so past it what is waiting is a paste and not an answer.
        if buf.len() > 4096 {
            break None;
        }
        match read_some(&mut tmp) {
            Some(n) if n > 0 => buf.extend_from_slice(&tmp[..n]),
            _ => break None,
        }
    };
    let Some(reply) = reply else {
        typed.extend_from_slice(&buf);
        return None;
    };
    typed.extend_from_slice(&buf[..reply.start]);
    typed.extend_from_slice(&buf[reply.end..]);
    parse_osc11(&buf[reply])
}

/// Where the reply to the background query is in `buf`, from its `ESC ] 11 ;` to the end of its
/// terminator, once all of it has arrived.
///
/// Unix alone, unlike the parsing around it: this is the framing of a reply nothing on Windows
/// asks for, so not even a test reaches it there.
#[cfg(unix)]
fn osc11_reply(buf: &[u8]) -> Option<std::ops::Range<usize>> {
    let start = buf.windows(5).position(|w| w == b"\x1b]11;")?;
    let body = &buf[start..];
    let end = body.iter().enumerate().find_map(|(i, b)| match b {
        0x07 => Some(i + 1),
        b'\\' if i > 0 && body[i - 1] == 0x1b => Some(i + 1),
        _ => None,
    })?;
    Some(start..start + end)
}

#[cfg(any(unix, test))]
fn parse_osc11(buf: &[u8]) -> Option<Rgb> {
    let text = std::str::from_utf8(buf).ok()?;
    let rest = text.split("11;").nth(1)?;
    let rest = rest.trim_end_matches(['\u{7}', '\u{1b}', '\\', '\r', '\n']);
    if let Some(hex) = rest.strip_prefix('#') {
        channel6(hex)
    } else if let Some(spec) = rest.strip_prefix("rgb:") {
        channels_slash(spec)
    } else if let Some(spec) = rest.strip_prefix("rgba:") {
        channels_slash(spec)
    } else {
        None
    }
}

fn channel6(hex: &str) -> Option<Rgb> {
    let hex = hex.get(..6)?;
    let n = u32::from_str_radix(hex, 16).ok()?;
    Some((
        u8::try_from(n >> 16).ok()?,
        u8::try_from((n >> 8) & 0xff).ok()?,
        u8::try_from(n & 0xff).ok()?,
    ))
}

#[cfg(any(unix, test))]
fn channels_slash(spec: &str) -> Option<Rgb> {
    let mut parts = spec.split('/');
    let r = channel(parts.next()?)?;
    let g = channel(parts.next()?)?;
    let b = channel(parts.next()?)?;
    Some((r, g, b))
}

#[cfg(any(unix, test))]
fn channel(hex: &str) -> Option<u8> {
    let v = u32::from_str_radix(hex, 16).ok()?;
    match hex.len() {
        1 => u8::try_from(v * 17).ok(),
        2 => u8::try_from(v).ok(),
        3 => u8::try_from(v >> 4).ok(),
        4 => u8::try_from(v >> 8).ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A person who asked for no colour gets the ink their terminal is set to, for every role.
    /// Two roles collapsing into one is the request rather than a fault: what told them apart was
    /// a colour, and a colour is what was declined.
    #[test]
    fn no_colour_draws_every_role_in_the_terminals_own_ink() {
        let drawn = drawn_from(brave_palette(false), true);

        for ink in [
            drawn.background,
            drawn.text,
            drawn.muted,
            drawn.ok,
            drawn.fail,
            drawn.running,
            drawn.accent,
            drawn.note,
            drawn.primary,
            drawn.syntax_keyword,
            drawn.syntax_string,
            drawn.syntax_number,
        ] {
            assert_eq!(ink, Color::Reset, "an ink was chosen: {drawn:?}");
        }
        assert!(!drawn.paints_background, "the frame is filled: {drawn:?}");
    }

    /// The request outranks a theme somebody picked, including one whose whole point is painting
    /// the background. The choice is still recorded, so unsetting the variable brings it back:
    /// what is declined is the drawing, not the preference.
    #[test]
    fn a_chosen_theme_paints_nothing_where_no_colour_is_asked_for() {
        let painted = find("tokyonight").expect("a builtin theme");
        assert!(
            painted.palette.paints_background,
            "the theme under test no longer paints a background"
        );

        let drawn = drawn_from(painted.palette, true);
        assert_eq!(drawn.background, Color::Reset);
        assert_eq!(drawn.text, Color::Reset);
        assert!(!drawn.paints_background);
    }

    /// A cursor has to stay visible: a list nobody can see their place in cannot be walked, so
    /// reverse video stands in for the fill rather than the row losing its marking with the rest of
    /// the colour.
    #[test]
    fn a_row_the_cursor_is_on_is_marked_where_no_colour_is_drawn() {
        let plain = picked_out_in(Color::Reset, true);
        assert!(plain.add_modifier.contains(Modifier::REVERSED));
        assert_eq!(
            plain.bg, None,
            "a colour was filled in after all: {plain:?}"
        );

        let painted = picked_out_in(rgb(BRAND_PRIMARY_DARK), false);
        assert_eq!(painted.bg, Some(rgb(BRAND_PRIMARY_DARK)));
        assert!(!painted.add_modifier.contains(Modifier::REVERSED));
    }

    /// The variable that makes a run of this test binary the child of
    /// `the_live_path_reads_no_color_from_the_environment_by_presence`. Its value says whether the
    /// child was started with `NO_COLOR` set.
    #[cfg(unix)]
    const LIVE_CHILD: &str = "BRAVEBOT_TEST_NO_COLOR_LIVE_CHILD";

    /// The functions the running program calls, in a process whose environment has `NO_COLOR` set
    /// or does not: `sense_no_color` stores the answer, and the palette in force, the row a cursor
    /// is on and the question put to the terminal read it.
    ///
    /// The statics those read are one per process and every test in this binary shares them, and
    /// the crate forbids the unsafe code that setting a variable in process takes. The test
    /// therefore starts this binary again with the variable set on that command alone, and the
    /// child makes the assertions. A child with the variable unset or empty is the control: the
    /// same assertions have to say colour is drawn. A wrong variable name, `NO_COLOR=0` read as a
    /// switch that is off, or an answer that never reaches the palette, the cursor row or the
    /// query passes every test that hands the flag in as an argument and fails here.
    #[cfg(unix)]
    #[test]
    fn the_live_path_reads_no_color_from_the_environment_by_presence() {
        const THIS: &str =
            "theme::tests::the_live_path_reads_no_color_from_the_environment_by_presence";
        const CHECKED: &str = "live path checked:";

        if let Ok(expectation) = std::env::var(LIVE_CHILD) {
            let asked = expectation == "asked";
            sense_no_color();
            assert_eq!(no_color(), asked, "no_color() after sense_no_color()");
            assert_eq!(
                palette() == plain_palette(),
                asked,
                "the palette in force: {:?}",
                palette()
            );
            let cursor = picked_out();
            assert_eq!(
                cursor.add_modifier.contains(Modifier::REVERSED),
                asked,
                "the cursor row: {cursor:?}"
            );
            assert_eq!(cursor.bg.is_none(), asked, "the cursor row: {cursor:?}");
            let mut out = Vec::new();
            sense(&mut out);
            let query: &[u8] = b"\x1b]11;?\x07";
            match asked {
                true => assert!(out.is_empty(), "the terminal was asked: {out:?}"),
                false => assert_eq!(out, query, "the terminal was not asked its background"),
            }
            println!("{CHECKED} {expectation}");
            return;
        }

        for (value, expectation) in [
            (Some("1"), "asked"),
            (Some("0"), "asked"),
            (Some(""), "declined"),
            (None, "declined"),
        ] {
            // nosemgrep: rust.lang.security.current-exe.current-exe
            let mut command = std::process::Command::new(std::env::current_exe().unwrap());
            command
                .args(["--exact", THIS, "--test-threads=1", "--nocapture"])
                .env(LIVE_CHILD, expectation)
                .env_remove("NO_COLOR")
                .env_remove("NO_MOTION")
                .env_remove("COLORFGBG");
            if let Some(value) = value {
                command.env("NO_COLOR", value);
            }
            let what = format!("the child run with NO_COLOR {value:?}");
            let output = crate::testutil::output_within(
                &mut command,
                std::time::Duration::from_secs(60),
                &what,
            );
            let said = String::from_utf8_lossy(&output.stdout);
            let failed = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success(), "{what} failed:\n{said}\n{failed}");
            assert!(
                said.contains(&format!("{CHECKED} {expectation}")),
                "{what} did not reach its assertions:\n{said}\n{failed}"
            );
        }
    }

    /// A row filled with brand primary needs text picked for the fill, and a fill of the
    /// terminal's own background is not a fill: the row is the page it sits on, so black over it
    /// would be this program painting it after all.
    #[test]
    fn text_over_a_fill_that_is_not_painted_takes_no_ink() {
        assert_eq!(
            ink_on(Color::Reset),
            Color::Reset,
            "a fill nothing painted was drawn on in a colour"
        );
        assert_eq!(ink_on(rgb(BRAND_PRIMARY_LIGHT)), Color::White);
    }

    /// The shade here is mixed rather than named, which is the whole reason the module exists.
    /// One of the sixteen names is a slot the terminal repaints: yellow is the most likely
    /// substitution for a note, and it already means a call still running and the margin down
    /// every block of content the planner may not read.
    ///
    /// Pins the kind and not the value, so the shade stays somebody's to choose.
    #[test]
    fn a_note_is_a_shade_and_not_a_slot_a_terminal_repaints() {
        let _held = exclusive();
        apply_brave();
        assert!(
            matches!(note(), Color::Rgb(..)),
            "a note took a named colour, which the terminal chooses: {:?}",
            note()
        );
        for light in [false, true] {
            assert!(
                matches!(note_on(light), Color::Rgb(..)),
                "a note took a named colour, which the terminal chooses (light background: {light})"
            );
        }
    }

    /// Cyan is the slot that used to carry brand primary, and terminals disagree about what it
    /// looks like. Pinning the kind keeps a named colour from returning under a different spelling.
    #[test]
    fn brand_primary_is_a_shade_and_not_a_slot_a_terminal_repaints() {
        let _held = exclusive();
        apply_brave();
        assert!(
            matches!(brand_primary(), Color::Rgb(..)),
            "brand primary took a named colour, which the terminal chooses: {:?}",
            brand_primary()
        );
    }

    #[test]
    fn a_dark_background_takes_the_brighter_brand_primary() {
        assert_eq!(brand_primary_on(false), Color::Rgb(0x76, 0x86, 0xEC));
    }

    #[test]
    fn a_light_background_takes_the_deeper_brand_primary() {
        assert_eq!(brand_primary_on(true), Color::Rgb(0x43, 0x4F, 0xCF));
    }

    /// The three syntax roles are mixed shades under `brave`, like a note or an aside, and not
    /// one of the sixteen names a terminal repaints: a token coloured for its own reason must not
    /// read as whatever meaning the terminal's own scheme put behind that slot.
    #[test]
    fn syntax_roles_are_shades_and_not_slots_a_terminal_repaints() {
        let _held = exclusive();
        apply_brave();
        for (name, ink) in [
            ("keyword", syntax_keyword()),
            ("string", syntax_string()),
            ("number", syntax_number()),
        ] {
            assert!(
                matches!(ink, Color::Rgb(..)),
                "a syntax {name} took a named colour, which the terminal chooses: {ink:?}"
            );
        }
    }

    /// The syntax roles follow the sensed background, as muted, accent, note and primary do: the
    /// shade picked for a dark page washes out on a light one.
    #[test]
    fn a_light_background_takes_the_deeper_syntax_roles() {
        assert_eq!(syntax_keyword_on(false), rgb(SYNTAX_KEYWORD_ON_DARK));
        assert_eq!(syntax_keyword_on(true), rgb(SYNTAX_KEYWORD_ON_LIGHT));
        assert_eq!(syntax_string_on(false), rgb(SYNTAX_STRING_ON_DARK));
        assert_eq!(syntax_string_on(true), rgb(SYNTAX_STRING_ON_LIGHT));
        assert_eq!(syntax_number_on(false), rgb(SYNTAX_NUMBER_ON_DARK));
        assert_eq!(syntax_number_on(true), rgb(SYNTAX_NUMBER_ON_LIGHT));
    }

    /// A named scheme gives every role its own shade already, so a keyword takes the role already
    /// closest in convention rather than a tenth hand-picked value: accent. A string or a number
    /// cannot borrow ok, fail or running the same way, since those are the inks a hunk's own sign
    /// and the quarantine bar already draw in: a string drawn in ok on an added line would make the
    /// line's own ink and the token's look like the same mark. Every built-in named theme is
    /// checked, not just one, since the collision this guards is in the shared formula every one of
    /// them runs through.
    #[test]
    fn a_named_schemes_syntax_roles_borrow_accent_and_never_collide_with_oks_fails_or_runnings_ink()
    {
        for theme in builtins() {
            if theme.name == BRAVE {
                continue;
            }
            let palette = &theme.palette;
            assert_eq!(
                palette.syntax_keyword, palette.accent,
                "{}: a keyword did not borrow accent",
                theme.name
            );
            for (role_name, role) in [
                ("string", palette.syntax_string),
                ("number", palette.syntax_number),
            ] {
                assert_ne!(
                    role, palette.ok,
                    "{}: a {role_name} matched ok, the ink an added line's sign draws in",
                    theme.name
                );
                assert_ne!(
                    role, palette.fail,
                    "{}: a {role_name} matched fail, the ink a removed line's sign draws in",
                    theme.name
                );
                assert_ne!(
                    role, palette.running,
                    "{}: a {role_name} matched running, the quarantine bar's ink",
                    theme.name
                );
            }
            assert_ne!(
                palette.syntax_string, palette.syntax_number,
                "{}: a string and a number took the same ink",
                theme.name
            );
        }
    }

    /// A row filled with brand primary is the one place the palette's text ink is wrong: it was
    /// chosen against the page, which that fill covers. Both shades are in the tree, one for a light
    /// terminal and one for a dark one, and the same text on both leaves one of them unreadable.
    #[test]
    fn text_drawn_on_a_brand_primary_fill_contrasts_with_the_fill() {
        let _guard = exclusive();

        apply(&Theme::builtin("pale", {
            let mut palette = brave_palette(false);
            palette.primary = Color::Rgb(0x76, 0x86, 0xEC);
            palette
        }));
        assert_eq!(on_primary(), Color::Black);

        apply(&Theme::builtin("deep", {
            let mut palette = brave_palette(false);
            palette.primary = Color::Rgb(0x43, 0x4F, 0xCF);
            palette
        }));
        assert_eq!(on_primary(), Color::White);
    }

    #[test]
    fn colorfgbg_with_a_black_background_is_dark() {
        assert_eq!(light_from_colorfgbg("15;0"), Some(false));
        assert_eq!(light_from_colorfgbg("7;8"), Some(false));
    }

    #[test]
    fn colorfgbg_with_a_white_background_is_light() {
        assert_eq!(light_from_colorfgbg("0;15"), Some(true));
        assert_eq!(light_from_colorfgbg("0;7"), Some(true));
    }

    #[test]
    fn an_osc_reply_with_a_pale_background_is_light() {
        assert!(light_from_rgb(
            parse_osc11(b"\x1b]11;rgb:ffff/ffff/ffff\x07").expect("pale")
        ));
        assert!(light_from_rgb(
            parse_osc11(b"\x1b]11;#f8f8f8\x07").expect("hash")
        ));
    }

    #[test]
    fn an_osc_reply_with_a_dark_background_is_dark() {
        assert!(!light_from_rgb(
            parse_osc11(b"\x1b]11;rgb:1e1e/1e1e/1e1e\x07").expect("dark")
        ));
    }

    /// A terminal that sets no `COLORFGBG` and does not answer the background query must get the
    /// shades picked for a dark background. An implementation that answers light for silence draws
    /// the deeper shades on a dark screen. What either source says outranks silence, `COLORFGBG`
    /// outranks the query, and the query is not made once `COLORFGBG` has answered.
    #[test]
    fn a_terminal_that_will_not_say_gets_the_dark_shade() {
        let silent = light_from(None, || None);
        assert!(!silent, "a terminal that said nothing was taken for light");
        assert_eq!(
            brave_palette(silent).primary,
            Color::Rgb(0x76, 0x86, 0xEC),
            "a terminal that said nothing did not get the brand primary for a dark background"
        );

        assert!(light_from(None, || Some(true)));
        assert!(!light_from(None, || Some(false)));
        assert!(light_from(Some(true), || panic!("COLORFGBG had answered")));
        assert!(!light_from(Some(false), || panic!(
            "COLORFGBG had answered"
        )));
    }

    /// Keys typed while the background query waits are read with its reply. They are kept, in the
    /// order typed, and the reply is still parsed, whether they come before it, after it in the
    /// same read, or split across reads with it.
    #[cfg(unix)]
    #[test]
    fn keys_read_around_the_background_reply_are_kept_in_order() {
        let mut reads: Vec<&[u8]> = vec![b"ab\x1b]11;rgb:1e1e/", b"1e1e/1e1e\x1b\\c\x1b[A"];
        reads.reverse();
        let mut typed = Vec::new();
        let rgb = read_osc11_reply(
            |tmp| {
                let next = reads.pop()?;
                tmp[..next.len()].copy_from_slice(next);
                Some(next.len())
            },
            &mut typed,
        );
        assert!(!light_from_rgb(rgb.expect("the reply is still read")));
        assert_eq!(typed, b"abc\x1b[A");
    }

    /// A terminal that never answers: everything read is a key and kept.
    #[cfg(unix)]
    #[test]
    fn keys_read_while_no_background_reply_comes_are_kept() {
        let mut reads: Vec<&[u8]> = vec![b"hello\r"];
        let mut typed = Vec::new();
        let rgb = read_osc11_reply(
            |tmp| {
                let next = reads.pop()?;
                tmp[..next.len()].copy_from_slice(next);
                Some(next.len())
            },
            &mut typed,
        );
        assert!(rgb.is_none());
        assert_eq!(typed, b"hello\r");
    }

    /// Under `brave`, finished stays a named slot so it reads against the person's terminal.
    #[test]
    fn brave_keeps_named_slots_for_the_terminals_own_meanings() {
        let _held = exclusive();
        apply_brave();
        assert_eq!(ok(), Color::Green);
        assert_eq!(fail(), Color::Red);
        assert_eq!(running(), Color::Yellow);
        assert!(!paints_background());
    }

    /// Bright black is the one slot terminals disagree about badly enough to make an aside
    /// unreadable, so it is mixed here and picked for the background, the way brand primary is.
    #[test]
    fn an_aside_is_a_shade_picked_for_the_background_rather_than_a_slot() {
        let _held = exclusive();
        for sensed in [false, true] {
            let _background = Background::sensed_as_light(sensed);
            apply_brave();
            assert!(
                matches!(muted(), Color::Rgb(..)),
                "an aside took a named colour, which the terminal chooses: {:?}",
                muted()
            );
        }
        assert_ne!(muted_on(false), muted_on(true));
    }

    /// Magenta is the slot accent took, and it is not one of the three whose meaning belongs to
    /// the terminal. What accent tells apart is this interface's own: a line bound for a shell
    /// rather than for the model, and a directory rather than a file. A scheme that paints slot 5
    /// near its brand primary or near the background collapses that distinction, so the shade is
    /// mixed here and picked for the background, the way brand primary and an aside are.
    #[test]
    fn an_accent_is_a_shade_picked_for_the_background_rather_than_a_slot() {
        let _held = exclusive();
        for sensed in [false, true] {
            let _background = Background::sensed_as_light(sensed);
            apply_brave();
            assert!(
                matches!(accent(), Color::Rgb(..)),
                "accent took a named colour, which the terminal chooses: {:?}",
                accent()
            );
        }
        assert_ne!(accent_on(false), accent_on(true));
    }

    /// A named theme mixes every role, including the background, so a remapped ANSI slot cannot
    /// collapse finished into failed.
    #[test]
    fn a_named_theme_paints_its_own_background_and_inks() {
        let _held = exclusive();
        let theme = find("nord").expect("nord is built in");
        apply(&theme);
        assert!(paints_background());
        assert!(matches!(background(), Color::Rgb(..)));
        assert!(matches!(ok(), Color::Rgb(..)));
        assert_ne!(ok(), Color::Green);
        apply_brave();
    }

    /// The wordmark is drawn through Brave's oranges under `brave`, and under a named theme from
    /// that theme's note ink to its fail ink with the shade halfway between them in the middle.
    #[test]
    fn the_mark_takes_the_oranges_under_brave_and_the_schemes_inks_under_a_named_theme() {
        let _held = exclusive();
        apply_brave();
        assert_eq!(mark(), BRAND_STOPS);

        let nord = find("nord").expect("nord is built in");
        apply(&nord);
        let drawn = mark();
        apply_brave();
        assert_eq!(rgb(drawn[0]), nord.palette.note);
        assert_eq!(rgb(drawn[2]), nord.palette.fail);
        let (Color::Rgb(nr, ng, nb), Color::Rgb(fr, fg, fb)) =
            (nord.palette.note, nord.palette.fail)
        else {
            panic!("nord's inks are shades");
        };
        let half = |a: u8, b: u8| ((u16::from(a) + u16::from(b)) / 2) as u8;
        assert_eq!(drawn[1], (half(nr, fr), half(ng, fg), half(nb, fb)));
    }

    /// A theme whose note or fail ink is a terminal slot or `none` has no shade to mix from, so the
    /// wordmark keeps the oranges rather than mixing a gradient from a placeholder.
    #[test]
    fn a_theme_without_shades_for_the_mark_keeps_the_oranges() {
        let shades = parse_user_theme("shades", r##"{"note": "#102030", "fail": "#405060"}"##)
            .expect("parses");
        assert_eq!(
            mark_of(&shades.name, &shades.palette),
            [(0x10, 0x20, 0x30), (0x28, 0x38, 0x48), (0x40, 0x50, 0x60)]
        );
        let unset =
            parse_user_theme("unset", r##"{"note": "#102030", "fail": "none"}"##).expect("parses");
        assert_eq!(mark_of(&unset.name, &unset.palette), BRAND_STOPS);
        let inherited = parse_user_theme("inherited", r##"{"note": "#102030"}"##).expect("parses");
        assert_eq!(mark_of(&inherited.name, &inherited.palette), BRAND_STOPS);
    }

    /// A file named for the alias would otherwise load and then be unreachable, since that name
    /// resolves to the built-in before the list is ever searched.
    #[test]
    fn a_user_file_cannot_take_a_name_that_reaches_the_default_theme() {
        let root = crate::testutil::scratch_dir("bravebot-themes-reserved-names");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("dir");
        for stem in [BRAVE, "system"] {
            std::fs::write(root.join(format!("{stem}.json")), "{\"ok\": \"#00ff00\"}")
                .expect("write");
        }

        assert!(load_user_themes_from(&root).is_empty());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_old_system_name_still_finds_brave() {
        let theme = find("system").expect("alias");
        assert_eq!(theme.name, BRAVE);
        assert!(!theme.palette.paints_background);
    }

    #[test]
    fn none_in_json_inherits_the_terminal_default() {
        let theme = parse_user_theme(
            "plain",
            "{\"background\": \"none\", \"text\": \"none\", \"ok\": \"#00ff00\"}",
        )
        .expect("valid");
        assert_eq!(theme.palette.background, Color::Reset);
        assert_eq!(theme.palette.text, Color::Reset);
        assert_eq!(theme.palette.ok, Color::Rgb(0, 255, 0));
        assert!(!theme.palette.paints_background);
        // Missing keys inherit system.
        assert_eq!(theme.palette.fail, Color::Red);
    }

    /// VIEW-16: the three syntax roles are an ink like any other, so a pair composes with `defs`
    /// and resolves by the sensed background exactly as the nine roles that came before them do,
    /// and a key a file leaves out inherits `brave`'s own mixed shade rather than `none`.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_user_theme_sets_its_syntax_roles_and_they_pair_by_background() {
        let _held = exclusive();
        let file = concat!(
            "{",
            "\"syntax_keyword\": \"#112233\",",
            "\"syntax_string\": { \"dark\": \"#223344\", \"light\": \"#334455\" }",
            "}"
        );

        let _background = Background::sensed_as_light(false);
        let theme = parse_user_theme("mine", file).expect("valid");
        assert_eq!(theme.palette.syntax_keyword, Color::Rgb(0x11, 0x22, 0x33));
        assert_eq!(theme.palette.syntax_string, Color::Rgb(0x22, 0x33, 0x44));
        assert_eq!(
            theme.palette.syntax_number,
            brave_palette(false).syntax_number,
            "a key the file left out took brave's own shade rather than none"
        );
        assert!(theme.adapts, "a pair did not mark the theme as adapting");

        let _background = Background::sensed_as_light(true);
        let on_light = parse_user_theme("mine", file).expect("valid");
        assert_eq!(on_light.palette.syntax_string, Color::Rgb(0x33, 0x44, 0x55));
    }

    #[test]
    fn defs_are_resolved_once() {
        let theme = parse_user_theme(
            "mine",
            concat!(
                "{",
                "\"defs\": { \"base\": \"#112233\", \"ink\": \"#aabbcc\" },",
                "\"background\": \"base\",",
                "\"text\": \"ink\"",
                "}"
            ),
        )
        .expect("valid");
        assert_eq!(theme.palette.background, Color::Rgb(0x11, 0x22, 0x33));
        assert_eq!(theme.palette.text, Color::Rgb(0xaa, 0xbb, 0xcc));
    }

    /// The sensed background is one flag for the whole process, so a test that moves it has to put
    /// it back or it decides what the next test resolves against.
    struct Background(bool);

    impl Background {
        fn sensed_as_light(light: bool) -> Self {
            Self(LIGHT.swap(light, Ordering::Relaxed))
        }
    }

    impl Drop for Background {
        fn drop(&mut self) {
            LIGHT.store(self.0, Ordering::Relaxed);
        }
    }

    /// A scheme published for both terminals is one theme, and which arm reaches the screen is the
    /// whole point of writing a pair. Both polarities are checked because a test that only ever
    /// runs on one of them passes just as happily against an implementation that ignores the flag.
    #[test]
    fn a_colour_given_for_each_background_takes_the_arm_the_terminal_asked_for() {
        let _held = exclusive();
        let file = "{\"ok\": {\"dark\": \"#00ff00\", \"light\": \"#006600\"}}";

        {
            let _background = Background::sensed_as_light(false);
            let theme = parse_user_theme("mine", file).expect("valid");
            assert_eq!(theme.palette.ok, Color::Rgb(0x00, 0xff, 0x00));
        }
        {
            let _background = Background::sensed_as_light(true);
            let theme = parse_user_theme("mine", file).expect("valid");
            assert_eq!(theme.palette.ok, Color::Rgb(0x00, 0x66, 0x00));
        }
    }

    /// Neither arm is a special kind of value, so everything a lone value may be, an arm may be.
    #[test]
    fn an_arm_of_a_pair_resolves_through_defs_and_none() {
        let _held = exclusive();
        let _background = Background::sensed_as_light(true);
        let theme = parse_user_theme(
            "mine",
            concat!(
                "{",
                "\"defs\": { \"pale\": \"#fbf1c7\" },",
                "\"background\": { \"dark\": \"none\", \"light\": \"pale\" },",
                "\"ok\": { \"dark\": \"#b8bb26\", \"light\": \"pale\" }",
                "}"
            ),
        )
        .expect("valid");
        assert_eq!(theme.palette.background, Color::Rgb(0xfb, 0xf1, 0xc7));
        assert_eq!(theme.palette.ok, Color::Rgb(0xfb, 0xf1, 0xc7));
    }

    /// A pair composes with `none` as a lone value does: the arm sensed as `none`, spelled out or
    /// through a def, leaves the terminal's own background showing, and the other arm still paints.
    /// The test above only senses the arm that is a colour, so an arm of `none` would never be
    /// resolved by it.
    #[test]
    fn a_pair_arm_of_none_leaves_the_terminals_background_showing() {
        let _held = exclusive();
        let spelled = concat!(
            "{",
            "\"defs\": { \"clear\": \"none\", \"pale\": \"#fbf1c7\" },",
            "\"background\": { \"dark\": \"none\", \"light\": \"pale\" },",
            "\"text\": { \"dark\": \"#ebdbb2\", \"light\": \"clear\" }",
            "}"
        );
        for (light, background, paints, text) in [
            (false, Color::Reset, false, Color::Rgb(0xeb, 0xdb, 0xb2)),
            (true, Color::Rgb(0xfb, 0xf1, 0xc7), true, Color::Reset),
        ] {
            let _background = Background::sensed_as_light(light);
            let theme = parse_user_theme("mine", spelled).expect("valid");

            assert_eq!(theme.palette.background, background, "light: {light}");
            assert_eq!(theme.palette.paints_background, paints, "light: {light}");
            assert_eq!(theme.palette.text, text, "light: {light}");
        }
    }

    /// VIEW-8: the ink a note is drawn in belongs to no other meaning, on either background. The
    /// render test only compares a note with the running ink, so a note ink that the palette shares
    /// with the background, text, muted, accent, ok, fail, primary or a syntax role would pass it.
    #[test]
    fn the_note_ink_is_shared_with_no_other_ink_of_the_brave_palette() {
        for light in [false, true] {
            let palette = brave_palette(light);
            for (name, other) in [
                ("background", palette.background),
                ("text", palette.text),
                ("muted", palette.muted),
                ("ok", palette.ok),
                ("fail", palette.fail),
                ("running", palette.running),
                ("accent", palette.accent),
                ("primary", palette.primary),
                ("syntax_keyword", palette.syntax_keyword),
                ("syntax_string", palette.syntax_string),
                ("syntax_number", palette.syntax_number),
            ] {
                assert_ne!(
                    palette.note, other,
                    "the note ink is also the {name} ink (light background: {light})"
                );
            }
        }
    }

    /// VIEW-8: a note that reports nothing wrong is not drawn in a warm shade, which reads as an
    /// error beside the refusals around it. The note ink of `brave` has less red than green and
    /// blue by a clear margin, on either background, so it is neither Brave orange nor the red
    /// that fail is drawn in.
    #[test]
    fn the_brave_note_ink_is_not_orange_or_red_on_either_background() {
        for light in [false, true] {
            let Color::Rgb(red, green, blue) = brave_palette(light).note else {
                panic!("the note ink is not a shade (light background: {light})");
            };
            assert!(
                u16::from(red) + 32 <= u16::from(green.min(blue)),
                "the note ink ({red}, {green}, {blue}) is warm (light background: {light})"
            );
            assert_ne!(
                (red, green, blue),
                BRAND,
                "the note ink is Brave orange (light background: {light})"
            );
        }
    }

    /// The ink follows the background the terminal was sensed to have, as muted and accent do:
    /// the shade for a dark page washes out on a light one.
    #[test]
    fn the_brave_note_ink_has_a_deeper_shade_for_a_light_background() {
        let (Color::Rgb(dr, dg, db), Color::Rgb(lr, lg, lb)) =
            (brave_palette(false).note, brave_palette(true).note)
        else {
            panic!("a note ink is not a shade");
        };
        assert_ne!(brave_palette(false).note, brave_palette(true).note);
        assert!(
            is_light(dr, dg, db) && !is_light(lr, lg, lb),
            "the light-background note ink is not the deeper of the two"
        );
    }

    /// Guessing the missing arm would paint half a palette from a typo, and the half that is wrong
    /// is the half the author never sees.
    #[test]
    fn a_pair_missing_an_arm_is_not_a_theme() {
        assert!(parse_user_theme("x", "{\"ok\": {\"dark\": \"#00ff00\"}}").is_none());
        assert!(parse_user_theme("x", "{\"ok\": {\"light\": \"#006600\"}}").is_none());
    }

    /// What the picker says under the list is read off this, so a file that adapts has to claim it
    /// and a file that does not must not.
    #[test]
    fn a_theme_says_whether_any_of_its_inks_came_from_the_sensed_background() {
        let _held = exclusive();
        let paired = parse_user_theme(
            "paired",
            "{\"primary\": {\"dark\": \"#000000\", \"light\": \"#ffffff\"}}",
        )
        .expect("valid");
        assert!(paired.adapts);

        let fixed = parse_user_theme("fixed", "{\"primary\": \"#000000\"}").expect("valid");
        assert!(!fixed.adapts);
    }

    #[test]
    fn a_broken_json_file_is_not_a_theme() {
        assert!(parse_user_theme("x", "{ not json").is_none());
        assert!(parse_user_theme("x", "{\"ok\": \"not-a-colour\"}").is_none());
    }

    #[test]
    fn user_themes_come_from_a_directory_of_json_files() {
        let root = crate::testutil::scratch_dir("bravebot-themes-user-json");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("dir");
        std::fs::write(root.join("mine.json"), "{\"primary\": \"#123456\"}").expect("write");
        std::fs::write(root.join("broken.json"), "{").expect("write");
        std::fs::write(root.join("readme.txt"), "ignore").expect("write");

        let themes = load_user_themes_from(&root);
        assert_eq!(themes.len(), 1);
        assert_eq!(themes[0].name, "mine");
        assert_eq!(themes[0].palette.primary, Color::Rgb(0x12, 0x34, 0x56));

        let _ = std::fs::remove_dir_all(&root);
    }

    /// Eighteen named schemes plus `brave` in the list, `brave` first and the rest alphabetical.
    /// Three of those eighteen are families, so more themes are on offer than are listed, and the
    /// gap is exactly the six pinned halves.
    #[test]
    fn the_list_is_brave_and_eighteen_named_schemes() {
        let names: Vec<_> = listed(BRAVE).into_iter().map(|t| t.name).collect();
        assert_eq!(names[0], BRAVE);
        assert_eq!(names.len(), 19);
        assert!(names.contains(&"nord".to_string()));
        assert!(names.contains(&"catppuccin".to_string()));
        assert!(names.contains(&"catppuccin-macchiato".to_string()));
        let rest = &names[1..];
        let mut sorted = rest.to_vec();
        sorted.sort();
        assert_eq!(rest, sorted.as_slice(), "named themes are not alphabetical");

        assert_eq!(builtins().len(), names.len() + 6);
    }

    /// A scheme published for both terminals is one row, not two, and the halves are the rows that
    /// stop being listed.
    #[test]
    fn a_family_replaces_the_two_rows_it_was_published_as() {
        let names: Vec<_> = listed(BRAVE).into_iter().map(|t| t.name).collect();
        for half in [
            "catppuccin-mocha",
            "catppuccin-latte",
            "gruvbox-dark",
            "gruvbox-light",
            "solarized-dark",
            "solarized-light",
        ] {
            assert!(!names.contains(&half.to_string()), "{half} is still listed");
            assert!(find(half).is_some(), "{half} stopped resolving");
        }
    }

    /// Sensing the background is a guess on a terminal that will not answer, so the fixed halves
    /// have to stay reachable, and reaching one has to actually pin the palette rather than land
    /// back on the row that follows the terminal.
    #[test]
    fn a_pinned_half_keeps_its_own_palette_whichever_background_was_sensed() {
        let _held = exclusive();
        for sensed in [false, true] {
            let _background = Background::sensed_as_light(sensed);
            let dark = find("gruvbox-dark").expect("gruvbox-dark");
            let pale = find("gruvbox-light").expect("gruvbox-light");
            assert_eq!(dark.palette.background, Color::Rgb(0x28, 0x28, 0x28));
            assert_eq!(pale.palette.background, Color::Rgb(0xfb, 0xf1, 0xc7));
            assert!(!dark.adapts);
            assert!(!pale.adapts);
        }
    }

    /// The family row is the one that moves with the terminal.
    #[test]
    fn a_family_takes_the_half_for_the_background_sensed() {
        let _held = exclusive();
        {
            let _background = Background::sensed_as_light(false);
            let theme = find("gruvbox").expect("gruvbox");
            assert_eq!(theme.palette.background, Color::Rgb(0x28, 0x28, 0x28));
            assert!(theme.adapts);
        }
        {
            let _background = Background::sensed_as_light(true);
            let theme = find("gruvbox").expect("gruvbox");
            assert_eq!(theme.palette.background, Color::Rgb(0xfb, 0xf1, 0xc7));
            assert!(theme.adapts);
        }
    }

    /// A picker that cannot show what is already in force has nothing to open on, so the one
    /// pinned half a person is actually using is listed even though its siblings are not.
    #[test]
    fn the_pinned_half_in_use_is_listed() {
        let names: Vec<_> = listed("solarized-light")
            .into_iter()
            .map(|t| t.name)
            .collect();
        assert!(names.contains(&"solarized-light".to_string()));
        assert!(!names.contains(&"solarized-dark".to_string()));
    }
}
