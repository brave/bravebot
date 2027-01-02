//! What the box has drawn of the words a `bravebot://open` link put in it (LINK-4).
//!
//! The box shows a window of a tall line, so a person can press Enter on rows that were never in
//! front of them. Which bytes of the line have been drawn is kept here, and Enter sends the line
//! only once none is left.

use super::Session;
use crate::wrap;
use std::ops::Range;

/// The part of the line one frame drew in the box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoxShown {
    /// The bytes of the line on the rows drawn.
    pub bytes: Range<usize>,
    /// The width the line was wrapped to.
    pub width: usize,
    /// How many rows of text the box had room for.
    pub rows: usize,
}

#[derive(Debug, Clone)]
pub(super) struct Link {
    /// How many characters the link's text was.
    pub(super) characters: usize,
    /// The line as the box last drew it.
    line: String,
    /// The bytes of `line` no frame has drawn.
    unshown: Vec<Range<usize>>,
    /// The frame that last drew the box, which is what a page is measured against.
    drawn: Option<BoxShown>,
    /// Whether the box holds the line. Cleared while it is put aside, and set again only by that
    /// same line coming back.
    pub(super) held: bool,
}

impl Link {
    pub(super) fn new(characters: usize, line: &str) -> Self {
        Self {
            characters,
            line: line.to_string(),
            unshown: std::iter::once(0..line.len()).collect(),
            drawn: None,
            held: true,
        }
    }

    /// Whether `line` in the box is this link's: what the box has held since the link wrote it, or
    /// that line put back by yank or undo while some of it is still to be drawn. Once all of it has
    /// been, there is nothing to hold, and the same letters typed again are the person's.
    pub(super) fn holds(&self, line: &str) -> bool {
        self.held || (!self.unshown.is_empty() && self.is_of(line))
    }

    /// Whether `line` is the one put aside, alone or under the queued lines taken back above it.
    pub(super) fn is_of(&self, line: &str) -> bool {
        line.strip_suffix(self.line.as_str())
            .is_some_and(|above| above.is_empty() || above.ends_with('\n'))
    }

    /// The bytes of `line` still to be drawn, once `shown` has been. What was changed since the
    /// last frame counts as not drawn, whoever changed it.
    fn unshown_after(&self, line: &str, shown: Option<&BoxShown>) -> Vec<Range<usize>> {
        let mut unshown = carried(&self.line, line, &self.unshown);
        if let Some(shown) = shown {
            unshown = without(&unshown, &shown.bytes);
        }
        unshown
    }
}

/// `ranges` of `old` as ranges of `new`, with what differs between the two added.
fn carried(old: &str, new: &str, ranges: &[Range<usize>]) -> Vec<Range<usize>> {
    if old == new {
        return ranges.to_vec();
    }
    let head: usize = old
        .chars()
        .zip(new.chars())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum();
    // Past the shared head only, so that the head and the tail never count a character twice.
    let (old_rest, new_rest) = (
        old.get(head..).unwrap_or_default(),
        new.get(head..).unwrap_or_default(),
    );
    let tail: usize = old_rest
        .chars()
        .rev()
        .zip(new_rest.chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum();
    let (old_end, new_end) = (old.len() - tail, new.len() - tail);
    let mut carried = Vec::new();
    for range in ranges {
        carried.push(range.start..range.end.min(head));
        carried.push(
            range.start.max(old_end) - old_end + new_end
                ..range.end.max(old_end) - old_end + new_end,
        );
    }
    carried.push(head..new_end);
    carried.retain(|range| !range.is_empty());
    carried.sort_by_key(|range| range.start);
    carried
}

/// `ranges` with `taken` cut out of them.
fn without(ranges: &[Range<usize>], taken: &Range<usize>) -> Vec<Range<usize>> {
    ranges
        .iter()
        .flat_map(|range| {
            [
                range.start..range.end.min(taken.start),
                range.start.max(taken.end)..range.end,
            ]
        })
        .filter(|range| !range.is_empty())
        .collect()
}

impl Session {
    /// Keep what a frame drew of a link's line.
    pub(super) fn box_drew(&mut self, shown: Option<&BoxShown>) {
        let Some(link) = self.link.as_mut().filter(|link| link.holds(&self.input)) else {
            return;
        };
        // Put back by yank or undo, and from here on edits to it are edits to the link's line.
        link.held = true;
        // An emptied box shows none of the line, and the line put aside may yet come back.
        let Some(shown) = shown.filter(|_| !self.input.trim().is_empty()) else {
            return;
        };
        link.unshown = link.unshown_after(&self.input, Some(shown));
        link.line.clone_from(&self.input);
        link.drawn = Some(shown.clone());
    }

    /// Whether part of a link's line will still not have been drawn once `shown` is on screen, which
    /// is what the line under the box says (LINK-4).
    pub(crate) fn link_left_after(&self, shown: Option<&BoxShown>) -> bool {
        self.link_prompt().is_some()
            && self
                .link
                .as_ref()
                .is_some_and(|link| !link.unshown_after(&self.input, shown).is_empty())
    }

    /// Where part of a link's line has never been drawn, put the caret so that the next frame draws
    /// the first rows of it, and answer that the line is not to be sent (LINK-4).
    pub fn show_the_rest_of_the_link(&mut self) -> bool {
        if self.link_prompt().is_none() {
            return false;
        }
        let Some(link) = self.link.as_ref() else {
            return false;
        };
        let Some(first) = link.unshown_after(&self.input, None).first().cloned() else {
            return false;
        };
        // No frame has drawn the box, so there is no page to turn and still nothing to send.
        if let Some(drawn) = &link.drawn {
            let wrapped = wrap::wrap(&self.input, drawn.width, 0);
            let row = wrapped
                .starts
                .partition_point(|&start| start <= first.start)
                .saturating_sub(1);
            // The window ends on the caret's row, so the caret goes at the foot of the page.
            let foot = (row + drawn.rows.max(1) - 1).min(wrapped.starts.len() - 1);
            self.caret = wrapped.starts[foot];
        }
        true
    }
}
