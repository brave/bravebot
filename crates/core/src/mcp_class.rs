//! Capability classes for MCP server tools (SERVERS-34).
//!
//! A class is a list of tools a person predeclared in their own settings, which a delegate
//! definition names to hold its delegate to. It only takes away: a call outside the list is refused
//! and a call the list marks is asked about every time. Nothing here allows a call, and nothing here
//! reads a call's arguments.

use crate::compare::same_text;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// One entry of a class: `alias` for every tool of a server, or one tool of it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(verus_keep_ghost, verus_verify)]
struct Entry {
    alias: String,
    tool: Option<String>,
}

// What a class covers and asks about, for this module's contracts and the gates' in `policy.rs`.
// Public and closed, so a public contract may name them while the fields stay private.
#[cfg(verus_keep_ghost)]
verus! {
/// An entry names the whole alias, and the whole tool word where it names one.
closed spec fn entry_names(entry: Entry, alias: Seq<char>, tool: Seq<char>) -> bool {
    entry.alias@ == alias && (entry.tool matches Some(named) ==> named@ == tool)
}

closed spec fn some_entry_names(entries: Seq<Entry>, alias: Seq<char>, tool: Seq<char>) -> bool {
    exists|i: int| 0 <= i < entries.len() && entry_names(#[trigger] entries[i], alias, tool)
}

/// What a class lets a delegate held to it call.
pub closed spec fn class_covers(class: McpClass, alias: Seq<char>, tool: Seq<char>) -> bool {
    some_entry_names(class.tools@, alias, tool)
}

/// What a class has asked about every time.
pub closed spec fn class_asks(class: McpClass, alias: Seq<char>, tool: Seq<char>) -> bool {
    some_entry_names(class.ask@, alias, tool)
}

/// A call is inside every class held, which every call is where none is held.
pub open spec fn every_class_covers(
    classes: Seq<McpClass>,
    alias: Seq<char>,
    tool: Seq<char>,
) -> bool {
    forall|i: int| 0 <= i < classes.len() ==> class_covers(#[trigger] classes[i], alias, tool)
}

pub open spec fn some_class_asks(
    classes: Seq<McpClass>,
    alias: Seq<char>,
    tool: Seq<char>,
) -> bool {
    exists|i: int| 0 <= i < classes.len() && class_asks(#[trigger] classes[i], alias, tool)
}
}

impl Entry {
    #[cfg_attr(verus_keep_ghost, verus_spec(r =>
        ensures
            r == entry_names(*self, alias@, tool@),
    ))]
    fn covers(&self, alias: &str, tool: &str) -> bool {
        if !same_text(&self.alias, alias) {
            return false;
        }
        match &self.tool {
            None => true,
            Some(named) => same_text(named, tool),
        }
    }
}

/// Whether any entry of a list names `tool` of `alias`.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == some_entry_names(entries@, alias@, tool@),
))]
fn listed(entries: &[Entry], alias: &str, tool: &str) -> bool {
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            at <= entries.len(),
            forall|i: int| 0 <= i < at ==> !entry_names(#[trigger] entries@[i], alias@, tool@),
        decreases entries.len() - at,
    ))]
    while at < entries.len() {
        if entries[at].covers(alias, tool) {
            return true;
        }
        at += 1;
    }
    false
}

/// The position of the first class held that does not list `tool` of `alias`, or `None` where
/// every one of them does, which is also the answer where none is held.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r is None <==> every_class_covers(classes@, alias@, tool@),
        r matches Some(at) ==> at < classes@.len()
            && !class_covers(classes@[at as int], alias@, tool@),
))]
pub(crate) fn first_not_covering(classes: &[McpClass], alias: &str, tool: &str) -> Option<usize> {
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            at <= classes.len(),
            forall|i: int| 0 <= i < at ==> class_covers(#[trigger] classes@[i], alias@, tool@),
        decreases classes.len() - at,
    ))]
    while at < classes.len() {
        if !classes[at].covers(alias, tool) {
            return Some(at);
        }
        at += 1;
    }
    None
}

/// Whether any class held asks about `tool` of `alias`.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r == some_class_asks(classes@, alias@, tool@),
))]
pub(crate) fn any_asks(classes: &[McpClass], alias: &str, tool: &str) -> bool {
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            at <= classes.len(),
            forall|i: int| 0 <= i < at ==> !class_asks(#[trigger] classes@[i], alias@, tool@),
        decreases classes.len() - at,
    ))]
    while at < classes.len() {
        if classes[at].asks(alias, tool) {
            return true;
        }
        at += 1;
    }
    false
}

/// A named limit on the server tools a delegate may call.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(verus_keep_ghost, verus_verify)]
pub struct McpClass {
    name: String,
    tools: Vec<Entry>,
    ask: Vec<Entry>,
}

impl McpClass {
    /// The class `name` as the settings declare it, or `None` where the name or any entry of either
    /// list is not spelled as a tool is. A class is read whole or not at all, because a dropped
    /// `ask` entry would leave a delegate asked about less than its author wrote.
    pub fn read(name: &str, tools: &[String], ask: &[String]) -> Option<Self> {
        if !crate::permissions::is_a_tool_word(name) {
            return None;
        }
        let entries = |written: &[String]| -> Option<Vec<Entry>> {
            written
                .iter()
                .map(|text| {
                    crate::permissions::server_and_tool(text.trim()).map(|(alias, tool)| Entry {
                        alias: alias.to_string(),
                        tool: tool.map(str::to_string),
                    })
                })
                .collect()
        };
        Some(Self {
            name: name.to_string(),
            tools: entries(tools)?,
            ask: entries(ask)?,
        })
    }

    /// A class that covers no tool, which is what a name the settings do not declare readably
    /// holds a delegate to.
    pub fn nothing(name: &str) -> Self {
        Self {
            name: name.to_string(),
            tools: Vec::new(),
            ask: Vec::new(),
        }
    }

    /// The name the person declared it under.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether a delegate held to this class may call `tool` of the server `alias`.
    #[cfg_attr(verus_keep_ghost, verus_spec(r =>
        ensures
            r == class_covers(*self, alias@, tool@),
    ))]
    pub fn covers(&self, alias: &str, tool: &str) -> bool {
        listed(self.tools.as_slice(), alias, tool)
    }

    /// Whether a call to `tool` of `alias` by a delegate held to this class is asked about every
    /// time, whatever a rule or an earlier answer says.
    #[cfg_attr(verus_keep_ghost, verus_spec(r =>
        ensures
            r == class_asks(*self, alias@, tool@),
    ))]
    pub fn asks(&self, alias: &str, tool: &str) -> bool {
        listed(self.ask.as_slice(), alias, tool)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(texts: &[&str]) -> Vec<String> {
        texts.iter().map(|text| text.to_string()).collect()
    }

    /// The faults this rejects: a match by prefix, which would let `weather` cover `weather2` or
    /// `get_forecast` cover `get_forecast_all`; a server entry that covers one tool only; and an
    /// `ask` entry that puts a tool on the list.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_class_covers_the_whole_names_it_lists() {
        let class = McpClass::read(
            "reading",
            &owned(&["weather:get_forecast", "docs", "news:*"]),
            &owned(&["docs:fetch", "mail:send"]),
        )
        .expect("readable");

        assert!(class.covers("weather", "get_forecast"));
        assert!(!class.covers("weather", "get_alerts"));
        assert!(!class.covers("weather", "get_forecast_all"));
        assert!(!class.covers("weather2", "get_forecast"));
        assert!(class.covers("docs", "anything"));
        assert!(class.covers("news", "anything"));
        assert!(class.asks("docs", "fetch"));
        assert!(!class.asks("docs", "search"));
        assert!(!class.covers("mail", "send"), "an ask entry listed a tool");
    }

    /// The fault this rejects: dropping the entry that cannot be read and keeping the rest, which
    /// for an `ask` entry leaves a tool asked about less than the person wrote.
    #[test]
    fn an_entry_that_names_no_tool_leaves_no_class() {
        for (tools, ask) in [
            (vec!["weather:get_*"], vec![]),
            (vec!["weather"], vec!["weather:get_*"]),
            (vec!["weather"], vec![""]),
            (vec!["mcp__weather(x)"], vec![]),
            // A class cannot say anything about a call's arguments (SERVERS-7).
            (vec!["weather:get_forecast(city=Paris)"], vec![]),
        ] {
            assert_eq!(
                McpClass::read("reading", &owned(&tools), &owned(&ask)),
                None,
                "{tools:?} {ask:?}"
            );
        }
        assert_eq!(McpClass::read("a, b", &owned(&["weather"]), &[]), None);
        assert_eq!(McpClass::read("", &owned(&["weather"]), &[]), None);
    }

    /// The fault this rejects: an empty class read as no limit.
    #[test]
    fn a_class_listing_nothing_covers_nothing() {
        let class = McpClass::nothing("reading");
        assert!(!class.covers("weather", "get_forecast"));
        assert_eq!(McpClass::read("reading", &[], &[]), Some(class));
    }
}
