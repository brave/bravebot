//! The Gmail recipe page states what `bravebot mcp add` draws, which tools the server offers and
//! which calls are refused. These tests hold the page to the code that draws and refuses, and to a
//! record of what the released server answered, which was taken from the release and not from the
//! page: `recipe_tests/workspace-v0.0.8.json`.

#![expect(clippy::expect_used, reason = "a test fails by panicking")]
#![expect(clippy::panic, reason = "a test fails by panicking")]
#![expect(
    clippy::string_slice,
    reason = "the page is searched for ASCII markers and cut at where they were found"
)]

use super::*;
use bravebot_core::permissions::{Anchors, Decision, Permissions, Ruling};
use serde_json::Value;
use std::collections::BTreeMap;

const PAGE: &str = include_str!("../../../../docs/website/docs/customize/mcp/gmail.md");
const WORKSPACE: &str = include_str!("recipe_tests/workspace-v0.0.8.json");

/// The path the page shows `node` resolving to.
const NODE: &str = "/usr/local/bin/node";

/// The override string step 2 sets, as the page writes it.
fn override_string() -> String {
    let start = PAGE.find("GMAIL_ONLY='").expect("the page sets GMAIL_ONLY") + "GMAIL_ONLY='".len();
    let length = PAGE[start..].find('\'').expect("the value is closed");
    PAGE[start..start + length].to_string()
}

/// The declaration step 3 makes, with the directory the page's summary shows.
fn recipe(directory: &str) -> Declaration {
    let mut env = BTreeMap::new();
    env.insert("BROWSER".to_string(), "www-browser".to_string());
    env.insert(
        "GEMINI_CLI_WORKSPACE_FORCE_FILE_STORAGE".to_string(),
        "true".to_string(),
    );
    env.insert("WORKSPACE_FEATURE_OVERRIDES".to_string(), override_string());
    Declaration::stdio(
        vec!["node".to_string(), format!("{directory}/dist/index.js")],
        vec!["PATH".to_string()],
        Some(directory.to_string()),
    )
    .expect("a declaration")
    .storing(env)
    .expect("stored values")
}

/// The words of a JSON array of strings under `key`.
fn words(record: &Value, key: &str) -> Vec<String> {
    record[key]
        .as_array()
        .unwrap_or_else(|| panic!("{key} is a list"))
        .iter()
        .map(|word| word.as_str().expect("a string").to_string())
        .collect()
}

/// The deny rules of the first `"deny": [` list at or after `from` in `text`.
fn deny_rules(text: &str) -> Vec<String> {
    let after = text
        .find("\"deny\": [")
        .expect("the page writes a deny list");
    let list = &text[after..];
    let list = &list[..list.find(']').expect("the list is closed")];
    list.lines()
        .filter_map(|line| line.trim().trim_end_matches(',').strip_prefix('"'))
        .filter_map(|line| line.strip_suffix('"'))
        .map(str::to_string)
        .collect()
}

/// What the released Workspace server offers and asks Google for when
/// `WORKSPACE_FEATURE_OVERRIDES` is `overrides`, worked out from the table of feature groups in
/// the release's `dist/index.js`: the tool names, and the scopes of the groups left on. An entry
/// `name:off` turns off the group or the tool of that name. A tool in no group is always offered.
fn offered(overrides: &str) -> (Vec<String>, Vec<String>) {
    let workspace: Value = serde_json::from_str(WORKSPACE).expect("the record is JSON");
    let off: Vec<&str> = overrides
        .split(',')
        .filter_map(|entry| entry.strip_suffix(":off"))
        .collect();
    let groups = workspace["groups"].as_array().expect("groups");
    let mut grouped: Vec<String> = Vec::new();
    let mut tools: Vec<String> = Vec::new();
    let mut scopes: Vec<String> = Vec::new();
    for group in groups {
        let name = group["group"].as_str().expect("a group name");
        let named = words(group, "tools");
        grouped.extend(named.iter().map(|tool| tool.replace('.', "_")));
        if !group["default_enabled"].as_bool().expect("a flag") || off.contains(&name) {
            continue;
        }
        scopes.extend(words(group, "scopes"));
        tools.extend(
            named
                .iter()
                .filter(|tool| !off.contains(&tool.as_str()))
                .map(|tool| tool.replace('.', "_")),
        );
    }
    for tool in words(&workspace, "listed_without_an_override") {
        if !grouped.contains(&tool) {
            tools.push(tool);
        }
    }
    tools.sort_unstable();
    tools.dedup();
    scopes.sort_unstable();
    scopes.dedup();
    (tools, scopes)
}

/// The page shows the summary the question draws for step 3: the same lines in the same order,
/// with the `runs` line `add` inserts under the first one, at the indentation the question
/// draws it, and the digest of a declaration made from the page's own override string. The
/// regressions it rejects are a summary that leaves out the `runs` line or shows another path
/// than the one `node` resolved to, a `runs` line drawn at another indentation than the code
/// draws it, a digest that was never printed by the code, and an override string edited on the
/// page so that the digest shown no longer belongs to the declaration the page makes.
#[test]
fn the_page_shows_the_summary_and_digest_the_declaration_is_drawn_with() {
    let declaration = recipe("/Users/you/google-workspace-mcp");
    let mut lines = drawn("gmail", &declaration, &declaration.digest().short());
    lines.insert(
        1,
        runs("gmail", &declaration, Path::new(NODE)).expect("node is not the program as written"),
    );
    let page: Vec<&str> = PAGE.lines().collect();
    let first = page
        .iter()
        .position(|line| line.trim() == lines[0].trim())
        .expect("the page shows the first line");
    let block = page[first].len() - page[first].trim_start().len();
    let drawn_at = lines[0].len() - lines[0].trim_start().len();
    for (offset, line) in lines.iter().enumerate() {
        let want = format!("{}{line}", " ".repeat(block - drawn_at));
        assert_eq!(page[first + offset], want, "line {offset}");
    }
}

/// The two deny rules the page tells the person to write refuse the two tools that send mail
/// and leave the tools that read it alone, and each tool they name is one the released server
/// lists. The regressions it rejects are a rule spelled with another tool name, which parses and
/// matches nothing, a name the server does not list (the rule would guard nothing), and a rule
/// broad enough to refuse the read tools too.
#[test]
fn the_deny_rules_on_the_page_refuse_the_send_tools_and_no_read_tool() {
    let rules = deny_rules(PAGE);
    assert_eq!(rules.len(), 2, "{rules:?}");
    let (permissions, rejected) = Permissions::parse(&rules, &[], &[], &Anchors::none());
    assert!(rejected.is_empty(), "{rejected:?}");
    let workspace: Value = serde_json::from_str(WORKSPACE).expect("the record is JSON");
    let listed = words(&workspace, "listed_without_an_override");
    for rule in &rules {
        let tool = rule
            .strip_prefix("Mcp(gmail:")
            .and_then(|rule| rule.strip_suffix(')'))
            .expect("a rule for one tool of gmail");
        assert!(
            listed.contains(&tool.to_string()),
            "the server lists {tool}"
        );
        assert_eq!(
            permissions.for_mcp("gmail", tool),
            Decision::Ruled(Ruling::Deny),
            "{tool}"
        );
    }
    let (read, _) = offered(&override_string());
    for tool in read {
        assert_eq!(
            permissions.for_mcp("gmail", &tool),
            Decision::Unmatched,
            "{tool}"
        );
    }
}

/// The page's override string is worked through the table of feature groups the release carries,
/// and the answer is held to three things that did not come from the page: the names the running
/// server listed under that string, the one scope it asks Google for, and the names the page says
/// the session is offered. The same working applied to no override gives what the server listed
/// with none, which is what shows the working is the server's. The regressions it rejects are a
/// group left on, an entry that does not name a group or a tool of the release (a typo leaves its
/// tools on), a page that offers a tool the server does not list under the string, and a page
/// that leaves one out.
#[test]
fn the_override_string_offers_the_tools_the_page_names_and_asks_google_for_gmail_read_only() {
    let workspace: Value = serde_json::from_str(WORKSPACE).expect("the record is JSON");
    assert_eq!(
        offered("").0,
        words(&workspace, "listed_without_an_override")
    );
    let (tools, scopes) = offered(&override_string());
    assert_eq!(tools, words(&workspace, "listed_with_the_pages_override"));
    assert_eq!(scopes, ["gmail.readonly"]);
    let paragraph = &PAGE[PAGE
        .find("The session then offers")
        .expect("the page says what the session is offered")..];
    let paragraph = &paragraph[..paragraph.find("\n\n").expect("the paragraph ends")];
    let mut said: Vec<String> = paragraph
        .split("`gmail:")
        .skip(1)
        .map(|rest| rest[..rest.find('`').expect("a closing quote")].to_string())
        .collect();
    said.sort_unstable();
    assert_eq!(said, tools);
    let groups: Vec<String> = workspace["groups"]
        .as_array()
        .expect("groups")
        .iter()
        .map(|group| group["group"].as_str().expect("a name").to_string())
        .collect();
    let known: Vec<String> = groups
        .iter()
        .cloned()
        .chain(
            workspace["groups"]
                .as_array()
                .expect("groups")
                .iter()
                .flat_map(|group| words(group, "tools")),
        )
        .collect();
    for entry in override_string().split(',') {
        let name = entry
            .strip_suffix(":off")
            .expect("every entry turns one off");
        assert!(
            known.contains(&name.to_string()),
            "{name} is in the release"
        );
    }
}
