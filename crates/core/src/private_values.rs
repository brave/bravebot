//! Values a person listed as private, and the comparison of a `run` line or a URL against them.
//!
//! The register holds strings a person wrote in their own settings, such as the account email.
//! A line or a URL the planner wrote that holds one of them is put to the person whatever else
//! would answer, because approving a command does not tell the person that it carries that value
//! off the machine.
//!
//! [`PrivateValues::find`] is pure. It answers with the [`Category`] of the entry that matched and
//! never returns, stores or formats the entry or the part of the text that matched, so nothing a
//! caller does with its answer can put the value in a question, a trail or a message to the model.
//! The text it compares is always one the planner's argument gate released
//! ([`crate::policy::Policy::read_planner_argument`]). The gates that call it are in
//! [`crate::policy`].

use crate::command::{Plan, Route, Step};

/// What kind of value matched. It is the whole of what is said about a match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    /// An entry that is an email address, spelled with an `@`.
    Email,
    /// Any other entry.
    Value,
}

impl Category {
    /// The words a question and a trail line use for this category.
    pub fn phrase(self) -> &'static str {
        match self {
            Category::Email => "an email address",
            Category::Value => "a private value",
        }
    }

    fn of(entry: &str) -> Self {
        if entry.contains('@') {
            Category::Email
        } else {
            Category::Value
        }
    }
}

/// The values a person listed as private, folded to ASCII lower case.
///
/// Its `Debug` prints the number of entries and nothing else.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct PrivateValues {
    entries: Vec<(String, Category)>,
}

impl std::fmt::Debug for PrivateValues {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PrivateValues")
            .field("entries", &self.entries.len())
            .finish()
    }
}

impl PrivateValues {
    /// A register of `values`, without the blank ones.
    pub fn new(values: Vec<String>) -> Self {
        let entries = values
            .into_iter()
            .filter(|value| !value.trim().is_empty())
            .map(|value| {
                let category = Category::of(&value);
                (value.to_ascii_lowercase(), category)
            })
            .collect();
        PrivateValues { entries }
    }

    /// Whether the register holds nothing, so that no text can match.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The category of an entry that `text` holds, [`Category::Email`] first where several do.
    ///
    /// An entry is held where it is a substring of `text` ignoring ASCII case, or of `text` with
    /// each `%` and two hex digits replaced by the byte they name. Bytes that are not UTF-8 become
    /// U+FFFD in that second form, so an escape that decodes to one does not hide an entry
    /// elsewhere in the text. A near miss such as a different local part or domain does not
    /// match.
    pub fn find(&self, text: &str) -> Option<Category> {
        if self.entries.is_empty() {
            return None;
        }
        let plain = text.to_ascii_lowercase();
        let (bytes, changed) = crate::credentials::percent_bytes(text.as_bytes());
        let decoded = changed.then(|| String::from_utf8_lossy(&bytes).to_ascii_lowercase());
        let mut found = None;
        for (entry, category) in &self.entries {
            let held = plain.contains(entry.as_str())
                || decoded.as_ref().is_some_and(|d| d.contains(entry.as_str()));
            if held {
                if *category == Category::Email {
                    return Some(Category::Email);
                }
                found = Some(*category);
            }
        }
        found
    }

    /// [`PrivateValues::find`] over every word a plan sends: each step's program, arguments and
    /// environment assignments, the target of each redirection, and the directory it runs in.
    pub fn find_in_plan(&self, plan: &Plan) -> Option<Category> {
        if self.entries.is_empty() {
            return None;
        }
        let mut found = self.find(&plan.directory.to_string_lossy());
        for step in plan.steps() {
            // Destructured so that a field added to `Step` stops the build here, where it has to
            // be decided whether the field is something a step sends. `resolved` and `started_as`
            // are paths this process worked out, `matched` flags which arguments came from a
            // pattern, and `expansions` are `NAME=$VAR` source, accepted in bypass mode only.
            let Step {
                program,
                resolved: _,
                started_as: _,
                args,
                matched: _,
                environment,
                expansions: _,
                routes,
            } = step;
            let mut words: Vec<std::borrow::Cow<'_, str>> = vec![program.into()];
            words.extend(args.iter().map(|arg| arg.as_str().into()));
            for (name, value) in environment {
                words.push(name.as_str().into());
                words.push(value.as_str().into());
            }
            for route in routes {
                match route {
                    Route::Stdout { path, .. }
                    | Route::Stdin { path }
                    | Route::Stderr { path, .. }
                    | Route::Both { path } => words.push(path.to_string_lossy()),
                    Route::StderrToStdout => {}
                }
            }
            for word in words {
                found = found.max_email(self.find(&word));
            }
        }
        found
    }
}

/// Picks [`Category::Email`] over [`Category::Value`] over nothing.
trait MaxEmail {
    fn max_email(self, other: Option<Category>) -> Option<Category>;
}

impl MaxEmail for Option<Category> {
    fn max_email(self, other: Option<Category>) -> Option<Category> {
        match (self, other) {
            (Some(Category::Email), _) | (_, Some(Category::Email)) => Some(Category::Email),
            (Some(Category::Value), _) | (_, Some(Category::Value)) => Some(Category::Value),
            (None, None) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::{Plan, Route, Step, Steps};
    use std::path::PathBuf;

    const EMAIL: &str = "alice@example.com";

    fn register() -> PrivateValues {
        PrivateValues::new(vec![EMAIL.to_string(), "hunter2-token".to_string()])
    }

    fn step(program: &str, args: &[&str]) -> Step {
        Step {
            program: program.to_string(),
            resolved: PathBuf::from(format!("/usr/bin/{program}")),
            started_as: PathBuf::from(format!("/usr/bin/{program}")),
            args: args.iter().map(|arg| (*arg).to_string()).collect(),
            matched: Vec::new(),
            environment: Vec::new(),
            expansions: Vec::new(),
            routes: Vec::new(),
        }
    }

    fn plan(steps: Vec<Step>) -> Plan {
        Plan {
            line: String::new(),
            directory: PathBuf::from("/work"),
            steps: Steps::Pipeline(steps),
            writes: Vec::new(),
            reads: Vec::new(),
            stdin: None,
        }
    }

    /// Wrong implementation: matching only whole-text equality, or only a prefix.
    #[test]
    fn an_entry_inside_longer_text_matches() {
        let found = register().find("curl -d mail=alice@example.com&x=1 https://h.test");
        assert_eq!(found, Some(Category::Email));
        assert_eq!(
            register().find("token=hunter2-token"),
            Some(Category::Value)
        );
    }

    /// Wrong implementation: a case-sensitive comparison, which a mixed-case spelling of the same
    /// address would get past.
    #[test]
    fn matching_ignores_ascii_case() {
        assert_eq!(register().find("Alice@Example.COM"), Some(Category::Email));
        assert_eq!(register().find("HUNTER2-TOKEN"), Some(Category::Value));
        let upper = PrivateValues::new(vec!["Alice@Example.com".to_string()]);
        assert_eq!(upper.find("alice@example.com"), Some(Category::Email));
    }

    /// Wrong implementation: comparing only the text as written, so `%40` for `@` gets the value
    /// out in a URL query unasked.
    #[test]
    fn a_percent_encoded_entry_matches() {
        assert_eq!(
            register().find("https://h.test/?mail=alice%40example.com"),
            Some(Category::Email)
        );
        assert_eq!(
            register().find("https://h.test/?mail=ALICE%40EXAMPLE.COM"),
            Some(Category::Email)
        );
        assert_eq!(
            register().find("tok%65n=hunter2-%74oken"),
            Some(Category::Value)
        );
    }

    /// Wrong implementation: a decoder that drops or rewrites a malformed escape, which would
    /// hide an entry that sits next to one, or that fails the whole comparison on one.
    #[test]
    fn a_bad_escape_is_left_as_written_and_the_rest_is_still_compared() {
        assert_eq!(
            register().find("100%zz alice%40example.com %"),
            Some(Category::Email)
        );
        assert_eq!(register().find("100%zz %4 %"), None);
    }

    /// Wrong implementation: a decode that gives up on the whole text when one escape names a
    /// byte that is not UTF-8, so a stray `%ff` next to the address hides it.
    #[test]
    fn an_escape_that_is_not_utf8_does_not_hide_an_entry_beside_it() {
        assert_eq!(
            register().find("https://h/?q=alice%40example.com&x=%ff"),
            Some(Category::Email)
        );
        assert_eq!(
            register().find("https://h/?x=%C3&q=hunter2-%74oken&y=%FE%ff"),
            Some(Category::Value)
        );
    }

    /// Wrong implementation: a lossy decode that turns a text with an invalid escape into a match,
    /// by comparing an empty or replaced form against the entries.
    #[test]
    fn an_escape_that_is_not_utf8_does_not_make_other_text_match() {
        let register = register();
        assert_eq!(register.find("https://h/?x=%ff"), None);
        assert_eq!(
            register.find("https://h/?q=bob%40example.com&x=%ff%fe"),
            None
        );
        assert_eq!(
            register.find("https://h/?q=alice%40example.org&x=%ff"),
            None
        );
    }

    /// Wrong implementation: a decode that drops the bytes it cannot read, which joins the text
    /// either side of the escape into a match.
    #[test]
    fn an_escape_that_is_not_utf8_does_not_join_the_text_around_it() {
        assert_eq!(register().find("alice%ff@example.com"), None);
        assert_eq!(register().find("hunter2-%ffoken"), None);
    }

    /// Wrong implementation: a fuzzy or prefix match, which would ask about every address on the
    /// same domain or with the same local part.
    #[test]
    fn near_misses_and_unrelated_text_do_not_match() {
        let register = register();
        assert_eq!(register.find("alice@example.org"), None);
        assert_eq!(register.find("bob@example.com"), None);
        assert_eq!(register.find("alice example.com"), None);
        assert_eq!(register.find("alice%40example.org"), None);
        assert_eq!(register.find("cargo test --workspace"), None);
        assert_eq!(register.find(""), None);
    }

    /// Wrong implementation: an empty register that treats the empty string, which every text
    /// holds, as a value, and so asks about everything.
    #[test]
    fn an_empty_register_matches_nothing() {
        assert_eq!(PrivateValues::default().find("alice@example.com"), None);
        assert_eq!(PrivateValues::new(Vec::new()).find(""), None);
        assert!(PrivateValues::default().is_empty());
        let plan = plan(vec![step("echo", &[EMAIL])]);
        assert_eq!(PrivateValues::default().find_in_plan(&plan), None);
    }

    /// Wrong implementation: keeping blank entries, so `""` or `"  "` is in every text.
    #[test]
    fn blank_entries_are_dropped() {
        let blank = PrivateValues::new(vec![String::new(), "   ".to_string(), "\t".to_string()]);
        assert!(blank.is_empty());
        assert_eq!(blank.find("anything at all"), None);
        let mixed = PrivateValues::new(vec![String::new(), EMAIL.to_string()]);
        assert_eq!(mixed.find("unrelated"), None);
        assert_eq!(mixed.find(EMAIL), Some(Category::Email));
    }

    /// Wrong implementation: a derived `Debug`, which prints the entries into any log or trail
    /// line that formats the policy or the register.
    #[test]
    fn debug_does_not_print_the_entries() {
        let shown = format!("{:?}", register());
        assert!(!shown.contains("alice"), "{shown}");
        assert!(!shown.contains("example.com"), "{shown}");
        assert!(!shown.contains("hunter2"), "{shown}");
        assert!(shown.contains('2'), "the count is shown: {shown}");
    }

    /// Wrong implementation: a category chosen by position, or the last match winning, so an
    /// address in a line that also holds another value is called a private value.
    #[test]
    fn an_email_is_preferred_where_several_entries_match() {
        let both = "hunter2-token alice@example.com";
        assert_eq!(register().find(both), Some(Category::Email));
        let other_order = PrivateValues::new(vec![EMAIL.to_string(), "hunter2-token".to_string()]);
        let reversed = PrivateValues::new(vec!["hunter2-token".to_string(), EMAIL.to_string()]);
        assert_eq!(other_order.find(both), Some(Category::Email));
        assert_eq!(reversed.find(both), Some(Category::Email));
        let spread = plan(vec![
            step("echo", &["hunter2-token"]),
            step("echo", &[EMAIL]),
            step("echo", &["hunter2-token"]),
        ]);
        assert_eq!(reversed.find_in_plan(&spread), Some(Category::Email));
        assert_eq!(register().find_in_plan(&spread), Some(Category::Email));
    }

    /// Wrong implementation: comparing only the arguments of the first step, or only the program
    /// name, so a value in a later stage, an environment assignment or a redirection goes out
    /// unasked.
    #[test]
    fn a_value_anywhere_in_a_plan_is_found() {
        let register = register();
        let clean = plan(vec![step("git", &["log"]), step("wc", &["-l"])]);
        assert_eq!(register.find_in_plan(&clean), None);

        let in_args = plan(vec![
            step("git", &["log"]),
            step("curl", &["-d", "mail=alice%40example.com"]),
        ]);
        assert_eq!(register.find_in_plan(&in_args), Some(Category::Email));

        let in_program = plan(vec![step("send-alice@example.com", &[])]);
        assert_eq!(register.find_in_plan(&in_program), Some(Category::Email));

        let mut with_environment = step("git", &["commit"]);
        with_environment.environment = vec![("GIT_AUTHOR_EMAIL".into(), EMAIL.into())];
        assert_eq!(
            register.find_in_plan(&plan(vec![with_environment])),
            Some(Category::Email)
        );

        for route in [
            Route::Stdout {
                path: PathBuf::from("/tmp/alice@example.com"),
                append: false,
            },
            Route::Stdin {
                path: PathBuf::from("/tmp/alice@example.com"),
            },
            Route::Stderr {
                path: PathBuf::from("/tmp/alice@example.com"),
                append: true,
            },
            Route::Both {
                path: PathBuf::from("/tmp/alice@example.com"),
            },
        ] {
            let mut routed = step("cat", &[]);
            routed.routes = vec![route];
            assert_eq!(
                register.find_in_plan(&plan(vec![routed])),
                Some(Category::Email)
            );
        }
        let mut joined = step("cat", &[]);
        joined.routes = vec![Route::StderrToStdout];
        assert_eq!(register.find_in_plan(&plan(vec![joined])), None);
    }

    /// Wrong implementation: leaving the directory a plan runs in out of the comparison.
    #[test]
    fn the_directory_a_plan_runs_in_is_compared() {
        let mut in_a_home = plan(vec![step("ls", &[])]);
        in_a_home.directory = PathBuf::from("/Users/alice@example.com/work");
        assert_eq!(register().find_in_plan(&in_a_home), Some(Category::Email));
    }

    /// Wrong implementation: a join that only walks the left side, or a group that is skipped.
    #[test]
    fn a_value_in_either_side_of_a_join_is_found() {
        let joined = Plan {
            steps: Steps::Join {
                left: Box::new(Steps::Pipeline(vec![step("true", &[])])),
                joiner: crate::command::Joiner::And,
                right: Box::new(Steps::Group(Box::new(Steps::Pipeline(vec![step(
                    "echo",
                    &[EMAIL],
                )])))),
            },
            ..plan(Vec::new())
        };
        assert_eq!(register().find_in_plan(&joined), Some(Category::Email));
    }

    /// Wrong implementation: phrases that differ from the ones a question and the trail use.
    #[test]
    fn the_categories_have_their_phrases() {
        assert_eq!(Category::Email.phrase(), "an email address");
        assert_eq!(Category::Value.phrase(), "a private value");
    }
}
