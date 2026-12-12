//! The Gmail recipe page states what `bravebot mcp add` draws, which tools the servers offer and
//! which calls are refused. These tests hold the page to the code that draws and refuses, and to
//! two records of what Google's servers answered, which were taken from the servers and not from
//! the page: `recipe_tests/workspace-v0.0.8.json` and `recipe_tests/gmail-remote-tools.json`.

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
const REMOTE: &str = include_str!("recipe_tests/gmail-remote-tools.json");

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

/// The remote server's own answer to `tools/list`, as recorded.
fn remote_tools() -> Vec<Value> {
    let remote: Value = serde_json::from_str(REMOTE).expect("the record is JSON");
    remote["tools"].as_array().expect("tools").clone()
}

/// The part of the page about Google's remote Gmail server.
fn remote_section() -> &'static str {
    &PAGE[PAGE
        .find("## Google's remote Gmail server")
        .expect("the page has the section")..]
}

/// The page names every tool of the remote server that reaches outside the mailbox (its own
/// annotation, `openWorldHint`, which is what sending is) and `create_filter`, and it makes no
/// claim that the server lacks them. The regressions it rejects are the sentence the page
/// carried before, that the server has no send tool, and a send tool the server lists that the
/// page does not name, which a person writing the deny rules from the page would miss.
#[test]
fn the_remote_server_section_names_every_tool_that_sends_mail_and_claims_no_absence() {
    let section = remote_section();
    let tools = remote_tools();
    let sending: Vec<&str> = tools
        .iter()
        .filter(|tool| tool["open_world"].as_bool().expect("a flag"))
        .map(|tool| tool["name"].as_str().expect("a name"))
        .collect();
    assert_eq!(sending, ["forward", "reply", "send_message"]);
    for tool in sending.iter().copied().chain(["create_filter"]) {
        assert!(section.contains(&format!("`{tool}`")), "{tool}");
    }
    assert!(!section.contains("no send tool"), "{section}");
    assert!(
        section.contains(&format!("{} tools", tools.len())),
        "the page says how many tools the server lists"
    );
}

/// The declaration the page gives for the remote server offers exactly the tools the server
/// marks read-only, and the deny rules beside it refuse every tool that sends mail and
/// `create_filter` by name. The declaration is built as the command builds it, and the rules are
/// read as the permission rules are, so a tool of the server that is offered and neither
/// read-only nor refused fails here. The regressions it rejects are a read tool left off the
/// list, a tool that changes the mailbox added to it, a name the server does not list, and a
/// deny rule for another alias than the one the declaration uses.
#[test]
fn the_remote_declaration_offers_only_the_read_tools_and_refuses_the_rest_that_send() {
    let section = remote_section();
    let command = &section[section
        .find("bravebot mcp add")
        .expect("the page declares it")..];
    let command = &command[..command.find("```").expect("the block ends")];
    let command = command.replace("\\\n", " ");
    let mut parts = command.split_whitespace().skip(3);
    let alias = parts.next().expect("an alias");
    let mut url = None;
    let mut allowed: Vec<String> = Vec::new();
    let mut scopes: Vec<String> = Vec::new();
    let mut other_flags: Vec<String> = Vec::new();
    while let Some(part) = parts.next() {
        match part {
            "--http" => url = parts.next().map(str::to_string),
            "--oauth-scope" => scopes.push(parts.next().expect("a scope").to_string()),
            "--tools" => {
                allowed = parts
                    .next()
                    .expect("a list")
                    .split(',')
                    .map(str::to_string)
                    .collect();
            }
            flag if flag.starts_with('-') && flag != "-s" => other_flags.push(flag.to_string()),
            _ => {}
        }
    }
    // The page signs in with OAuth and sends no header of its own: a `--bearer-env` beside the
    // scope would be two answers to `Authorization`, and one without it the hour-long token.
    assert!(other_flags.is_empty(), "{other_flags:?}");
    let declaration = Declaration::http(url.expect("a url"))
        .expect("a declaration")
        .signing_in(scopes.clone())
        .expect("scopes")
        .filtering(allowed.clone(), Vec::new())
        .expect("tool names");
    assert_eq!(declaration.tools(), allowed.as_slice());
    // The one read-only scope the server lists, and no other: the page asks for no more than the
    // seven read tools need, and a wider scope (`gmail.modify`, `mail.google.com`) would let a
    // tool of the server that the deny rules do not name change the mailbox.
    assert_eq!(
        declaration.oauth_scopes(),
        ["https://www.googleapis.com/auth/gmail.readonly"]
    );

    let tools = remote_tools();
    let mut read_only: Vec<String> = tools
        .iter()
        .filter(|tool| tool["read_only"].as_bool().expect("a flag"))
        .map(|tool| tool["name"].as_str().expect("a name").to_string())
        .collect();
    read_only.sort_unstable();
    let mut offered = allowed;
    offered.sort_unstable();
    assert_eq!(offered, read_only);

    let rules = deny_rules(section);
    let (permissions, rejected) = Permissions::parse(&rules, &[], &[], &Anchors::none());
    assert!(rejected.is_empty(), "{rejected:?}");
    for tool in tools
        .iter()
        .filter(|tool| tool["open_world"].as_bool().expect("a flag"))
        .map(|tool| tool["name"].as_str().expect("a name"))
        .chain(["create_filter"])
    {
        assert_eq!(
            permissions.for_mcp(alias, tool),
            Decision::Ruled(Ruling::Deny),
            "{tool}"
        );
    }
    for tool in &offered {
        assert_eq!(
            permissions.for_mcp(alias, tool),
            Decision::Unmatched,
            "{tool}"
        );
    }
}
