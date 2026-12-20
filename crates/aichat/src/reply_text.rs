//! The words of one reply, put together from the text blocks it arrived in.
//!
//! A reply on a block wire is a list of blocks, and the model may write text, make a call and write
//! text again in one reply. Laid end to end the two pieces of text run together, so a sentence of the
//! first is read as continuing into the second. This is the one place that decides where a break
//! goes, so the Messages, Converse, `generateContent` and Responses readers, whole and streamed,
//! agree.
//!
//! The break follows the kinds of the blocks and their order and nothing in the words: a text block
//! that comes after a block of another kind, and after text, starts on a new paragraph. Two text
//! blocks with nothing between them are left joined, because a service splits one sentence across
//! blocks where it attaches a citation to part of it.

/// What separates the text either side of a block that is not text.
pub const BREAK: &str = "\n\n";

/// Where a reply being put together stands, for the next piece of text to be placed.
///
/// The words live in a `String` the caller holds, since a reply is read out of it while it grows.
#[derive(Debug, Default, Clone, Copy)]
pub struct TextBlocks {
    /// Whether any text has been written.
    written: bool,
    /// Whether a block that is not text came after the last text.
    apart: bool,
}

impl TextBlocks {
    /// Add a piece of text to `into`, on a new paragraph where a block of another kind lay between
    /// it and the text before it.
    ///
    /// A piece with nothing in it adds nothing and moves nothing, so a block the service left empty
    /// neither leaves a break on the end of the reply nor hides the one a later piece needs.
    pub fn push(&mut self, into: &mut String, piece: &str) {
        if piece.is_empty() {
            return;
        }
        if self.written && self.apart {
            into.push_str(BREAK);
        }
        into.push_str(piece);
        self.written = true;
        self.apart = false;
    }

    /// Note that a block that is not text came here: a tool call, reasoning, or a kind this does not
    /// model.
    pub fn other_block(&mut self) {
        self.apart = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn joined(steps: &[Option<&str>]) -> String {
        let mut into = String::new();
        let mut blocks = TextBlocks::default();
        for step in steps {
            match step {
                Some(piece) => blocks.push(&mut into, piece),
                None => blocks.other_block(),
            }
        }
        into
    }

    /// Text on either side of a block of another kind is two paragraphs, and text with nothing
    /// between is one sentence. A break between every pair of text blocks would split the sentence
    /// a service cut to attach a citation, and none at all is the run-on this exists to prevent.
    #[test]
    fn text_is_broken_only_where_a_block_of_another_kind_lay_between() {
        assert_eq!(
            joined(&[Some("I will "), Some("read it.")]),
            "I will read it."
        );
        assert_eq!(
            joined(&[Some("I will read it."), None, Some("It says hello.")]),
            "I will read it.\n\nIt says hello."
        );
        assert_eq!(
            joined(&[Some("a"), None, None, Some("b"), Some("c"), None, Some("d")]),
            "a\n\nbc\n\nd"
        );
    }

    /// A block of another kind before any text, or after the last of it, leaves nothing to
    /// separate, and one that wrote nothing is not text.
    #[test]
    fn a_break_goes_between_two_pieces_of_text_and_never_at_either_end() {
        assert_eq!(joined(&[None, Some("a"), None]), "a");
        assert_eq!(joined(&[Some("a"), None, Some("")]), "a");
        assert_eq!(joined(&[Some(""), None, Some("b")]), "b");
        assert_eq!(joined(&[Some("a"), None, Some(""), Some("b")]), "a\n\nb");
    }

    /// Where the break goes does not depend on what the words are: whitespace, a paragraph already
    /// ending the first piece, or markup get the same one.
    #[test]
    fn the_break_is_the_same_whatever_the_words_are() {
        for (first, second) in [
            ("done.", "next"),
            ("done.\n", "next"),
            ("done ", " next"),
            ("[a](b)", "[c](d)"),
        ] {
            assert_eq!(
                joined(&[Some(first), None, Some(second)]),
                format!("{first}\n\n{second}")
            );
        }
    }
}
