// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! The phone's messages, said in a language: the words of each `phone-` message with the holes
//! filled and a plural formed by the language's rules.
//!
//! The build script writes a table of the `phone-` messages and no others, one entry for each
//! catalog, so the phone's library holds the phone's words and not the terminal's. Nothing is
//! parsed while the program runs: [`say`] walks finished data. A message is chosen by a [`Phone`],
//! a name the build writes for each message, and not by text, so a message that does not exist is a
//! compile error and nothing the agent or the outside world wrote can choose one.
//!
//! A hole for words that come from the agent or from outside is not filled here. It comes back as
//! [`Piece::Hole`], the position of the value in the arguments, so the caller puts the content
//! there with its marks and the catalog's own text never holds it.

use crate::{Locale, plural};

pub use crate::messages::Phone;

/// A part of a message's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Node {
    /// Words the catalog wrote.
    Text(&'static str),
    /// The argument at this position, in the order the reference first reads them.
    Hole(usize),
}

/// Which case of a message that counts a form is said for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Match {
    /// An exact number, which wins over a category.
    Exact(i64),
    /// The language's plural category: `one`, `few`, `other` and so on.
    Category(&'static str),
}

/// One form of a message that counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Form {
    pub when: Match,
    pub nodes: &'static [Node],
}

/// What a message says in one language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Words {
    /// The same words whatever the arguments.
    Plain(&'static [Node]),
    /// Words chosen by the number at argument `hole`: the first form it matches, or `otherwise`.
    Counts {
        hole: usize,
        forms: &'static [Form],
        otherwise: &'static [Node],
    },
}

/// A message in one language: the words, and the language whose plural rules form them. A message a
/// translation leaves out is the reference's words with the reference's language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Said {
    pub language: &'static str,
    pub words: Words,
}

/// A message of the phone, said in each catalog in the order of [`crate::LOCALES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Message {
    pub id: &'static str,
    pub said: &'static [Said],
}

/// A value for a hole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arg {
    /// A number, said as digits, and what a message that counts selects on.
    Count(u64),
    /// Words from the agent or from outside, which the caller places.
    Runs,
}

/// A part of what a message says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    /// Words of the catalog, with every number already written into them.
    Text(String),
    /// Where the caller puts the content of the argument at this position.
    Hole(usize),
}

/// The words of the form that answers `count`: an exact number wins over a category, whatever the
/// order the catalog wrote them in.
fn choose(forms: &'static [Form], count: i64, category: &str) -> Option<&'static [Node]> {
    let exact = forms
        .iter()
        .find(|form| matches!(form.when, Match::Exact(number) if number == count));
    exact
        .or_else(|| {
            forms
                .iter()
                .find(|form| matches!(form.when, Match::Category(name) if name == category))
        })
        .map(|form| form.nodes)
}

/// The message `phone`, said in `locale` with `args` for its holes, or `None` where `args` has none
/// for a hole the message reads.
pub fn say(locale: Locale, phone: Phone, args: &[Arg]) -> Option<Vec<Piece>> {
    let message = crate::messages::PHONE.get(phone as usize)?;
    let said = message.said.get(locale as usize)?;
    let nodes = match said.words {
        Words::Plain(nodes) => nodes,
        Words::Counts {
            hole,
            forms,
            otherwise,
        } => {
            let Some(Arg::Count(value)) = args.get(hole) else {
                return None;
            };
            let count = i64::try_from(*value).unwrap_or(i64::MAX);
            choose(forms, count, plural::category(said.language, count)).unwrap_or(otherwise)
        }
    };
    let mut pieces: Vec<Piece> = Vec::new();
    let text = |pieces: &mut Vec<Piece>, words: &str| match pieces.last_mut() {
        Some(Piece::Text(last)) => last.push_str(words),
        _ => pieces.push(Piece::Text(words.to_string())),
    };
    for node in nodes {
        match *node {
            Node::Text(words) => text(&mut pieces, words),
            Node::Hole(position) => match args.get(position) {
                Some(Arg::Count(value)) => text(&mut pieces, &value.to_string()),
                Some(Arg::Runs) => pieces.push(Piece::Hole(position)),
                None => return None,
            },
        }
    }
    Some(pieces)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LOCALES;
    use bravebot_session_presenter::messages::{ALL, Hole};

    fn fills(holes: &[(&str, Hole)]) -> Vec<Arg> {
        holes
            .iter()
            .map(|(_, hole)| match hole {
                Hole::Count => Arg::Count(2),
                Hole::Runs => Arg::Runs,
            })
            .collect()
    }

    fn words(pieces: &[Piece]) -> String {
        pieces
            .iter()
            .map(|piece| match piece {
                Piece::Text(text) => text.clone(),
                Piece::Hole(position) => format!("<{position}>"),
            })
            .collect()
    }

    /// The name the build gives the message with `id`.
    fn named(id: &str) -> Phone {
        let Some(phone) = Phone::ALL.iter().copied().find(|phone| phone.id() == id) else {
            unreachable!("the build names no message `{id}`")
        };
        phone
    }

    fn locale(tag: &str) -> Locale {
        let Some(found) = crate::find(tag) else {
            unreachable!("locales/{tag}.ftl is a catalog")
        };
        found
    }

    /// Every message the presenter names is said in every catalog, so no state is drawn blank.
    #[test]
    fn every_message_the_presenter_names_is_said_in_every_catalog() {
        for locale in LOCALES {
            for spec in ALL {
                let said = say(*locale, named(spec.id), &fills(spec.holes));
                assert!(
                    said.as_ref().is_some_and(|pieces| !pieces.is_empty()),
                    "{} in {} said {said:?}",
                    spec.id,
                    locale.tag()
                );
            }
        }
    }

    /// A message that counts forms its words by the rules of its language: English tells one from
    /// two, and French says zero and one alike.
    #[test]
    fn a_message_that_counts_is_formed_by_the_rules_of_its_language() {
        let said = |tag: &str, count: u64| {
            say(locale(tag), Phone::ChatOmitted, &[Arg::Count(count)]).map(|p| words(&p))
        };
        assert_eq!(
            said("en-US", 1).as_deref(),
            Some("1 earlier item is no longer kept, so it is not shown.")
        );
        assert_eq!(
            said("en-US", 0).as_deref(),
            Some("0 earlier items are no longer kept, so they are not shown.")
        );
        assert_eq!(
            said("fr", 0).as_deref(),
            Some("0 élément précédent n'est plus conservé, il n'est donc pas affiché.")
        );
        assert_eq!(
            said("fr", 2).as_deref(),
            Some("2 éléments précédents ne sont plus conservés, ils ne sont donc pas affichés.")
        );
    }

    /// A number that is not counted on is its digits, in the place the catalog reads it.
    #[test]
    fn a_number_is_written_into_the_words_around_it() {
        let said = say(
            locale("en-US"),
            Phone::QuarantinePreview,
            &[Arg::Count(3), Arg::Count(40)],
        );
        assert_eq!(
            said.map(|p| words(&p)).as_deref(),
            Some("Preview, lines shown: 3 of 40")
        );
    }

    /// Words from outside are not placed here: the message says where, and the caller puts them.
    #[test]
    fn words_from_outside_are_left_for_the_caller_to_place() {
        let said = say(locale("en-US"), Phone::ChatReadyIn, &[Arg::Runs]);
        assert_eq!(
            said,
            Some(vec![Piece::Text("Ready in ".into()), Piece::Hole(0)])
        );
    }

    /// An exact number wins over the category the number is in, whichever the catalog wrote first.
    #[test]
    fn an_exact_number_wins_over_a_category_written_before_it() {
        static ONE: &[Node] = &[Node::Text("one")];
        static EXACTLY_ONE: &[Node] = &[Node::Text("exactly one")];
        static FORMS: &[Form] = &[
            Form {
                when: Match::Category("one"),
                nodes: ONE,
            },
            Form {
                when: Match::Exact(1),
                nodes: EXACTLY_ONE,
            },
        ];
        assert_eq!(choose(FORMS, 1, "one"), Some(EXACTLY_ONE));
        assert_eq!(choose(FORMS, 0, "one"), Some(ONE));
        assert_eq!(choose(FORMS, 2, "other"), None);
    }

    /// A message that counts says nothing where the number it counts on is missing or is words, so a
    /// call that left it out is found and not drawn with the wrong form.
    #[test]
    fn a_message_that_counts_says_nothing_without_a_number_to_count() {
        assert_eq!(say(locale("en-US"), Phone::ChatOmitted, &[]), None);
        assert_eq!(say(locale("en-US"), Phone::ChatOmitted, &[Arg::Runs]), None);
    }

    /// A message says nothing where it is given no value for a hole it reads, so a call that left
    /// one out is found and not drawn with a gap.
    #[test]
    fn a_message_given_no_value_for_a_hole_says_nothing() {
        assert_eq!(say(locale("en-US"), Phone::ChatReadyIn, &[]), None);
    }

    /// The table holds the phone's messages and no others, each where its name says, so the library
    /// the phone links does not carry the terminal's words and a name reaches its own message.
    #[test]
    fn the_table_holds_the_phone_s_messages_and_no_others_each_where_its_name_says() {
        assert!(!Phone::ALL.is_empty());
        assert_eq!(crate::messages::PHONE.len(), Phone::ALL.len());
        for (position, phone) in Phone::ALL.iter().enumerate() {
            assert_eq!(*phone as usize, position, "{}", phone.id());
            let message = &crate::messages::PHONE[position];
            assert_eq!(message.id, phone.id());
            assert!(message.id.starts_with("phone-"), "{}", message.id);
            assert_eq!(message.said.len(), LOCALES.len(), "{}", message.id);
        }
    }
}
