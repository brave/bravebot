//! A recipe: a plan the person wrote and kept in their state directory, run the way a manifest run
//! runs the plan its planner wrote ([recipes.md](../../../docs/specs/recipes.md)).
//!
//! Only the source of the plan differs. The file is read as the person's own configuration, parsed
//! here, its inputs put into the steps' values, and the steps handed to
//! [`bravebot_core::policy::Policy::adopt_manifest`] as a planner's proposal is. No model call makes
//! the plan.
//!
//! Nothing here reads anything a run observed. The file is one the person wrote, which
//! [`read`] holds it to before its text is looked at, and the input values come from the person:
//! typed on the command line, on a `/workflow run` line, or at the question a session puts for an
//! input its line left out. The one thing asked about the workspace is whether a `file` input names
//! a regular file, which opens no file.

use crate::Workspace;
use bravebot_core::ask::{Asking, Question, Series};
use bravebot_core::manifest::{Block, Join};
use bravebot_i18n::t;
use serde::Deserialize;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The directory under the state directory that holds recipes (RECIPE-2). The file tools refuse it
/// ([`Workspace::refused_in`](crate::Workspace)).
pub(crate) const DIRECTORY: &str = "recipes";

/// The most steps a recipe may hold (RECIPE-4).
const MAX_STEPS: usize = 50;

/// The largest recipe file read, in bytes.
const MAX_BYTES: u64 = 256 * 1024;

/// One run of one recipe: its name, and the input values the person gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    name: String,
    inputs: Vec<(String, String)>,
    /// Whether the run asks the person for an input it was not given (RECIPE-14).
    asks: bool,
}

impl Request {
    /// A run of `name` with the `name=value` words the person gave it (RECIPE-7). A word is split at
    /// its first `=`, so a value may hold one.
    ///
    /// The words are the person's own, typed on a command line or in the input box. A caller must
    /// not build them from a pipe, a file or anything a run observed.
    pub fn parse(name: &str, words: &[String]) -> Result<Self, RecipeError> {
        if !is_name(name) {
            return Err(RecipeError::BadName(name.to_string()));
        }
        let mut inputs: Vec<(String, String)> = Vec::with_capacity(words.len());
        for word in words {
            let Some((input, value)) = word.split_once('=') else {
                return Err(RecipeError::NotAnInputWord(word.clone()));
            };
            if !is_input_name(input) {
                return Err(RecipeError::NotAnInputWord(word.clone()));
            }
            if inputs.iter().any(|(given, _)| given == input) {
                return Err(RecipeError::GivenTwice(input.to_string()));
            }
            inputs.push((input.to_string(), value.to_string()));
        }
        Ok(Self {
            name: name.to_string(),
            inputs,
            asks: false,
        })
    }

    /// A run of `name` with the `name=value` words of a line typed in a session (RECIPE-14). A
    /// value is the characters up to the next space, or what is between double quotes, read as a
    /// prompt line's is.
    ///
    /// As for [`Request::parse`], the line must be the person's own.
    pub fn parse_line(name: &str, typed: &str) -> Result<Self, RecipeError> {
        let mut words = Vec::new();
        let mut rest = typed.trim_start();
        while !rest.is_empty() {
            // An opening quote counts only straight after the first `=` of the next word.
            let quoted = rest
                .split_once("=\"")
                .filter(|(input, _)| !input.contains(|c: char| c == '=' || c.is_whitespace()));
            let tail = match quoted {
                Some((input, opened)) => {
                    let unended = || RecipeError::BadQuote(input.to_string());
                    let (value, tail) = crate::mcp::quoted_value(opened).ok_or_else(unended)?;
                    if !tail.is_empty() && !tail.starts_with(char::is_whitespace) {
                        return Err(unended());
                    }
                    words.push(format!("{input}={value}"));
                    tail
                }
                None => {
                    let (word, tail) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                    words.push(word.to_string());
                    tail
                }
            };
            rest = tail.trim_start();
        }
        Self::parse(name, &words)
    }

    /// The same run, asking the person for each input the words did not give. Only a client with a
    /// person at it says this; without it a missing input is refused.
    pub fn asking_for_missing(mut self) -> Self {
        self.asks = true;
        self
    }

    pub(crate) fn asks_for_missing(&self) -> bool {
        self.asks
    }

    /// Add a value the person typed when asked for `input`.
    pub(crate) fn answered(&mut self, input: String, value: String) {
        self.inputs.push((input, value));
    }

    /// The recipe's name, which is its file's name without `.json`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The run in one line, which is what the plan approval shows as the task.
    pub fn line(&self) -> String {
        let mut line = format!("recipe {}", self.name);
        for (input, value) in &self.inputs {
            line.push_str(&format!(" {input}={value}"));
        }
        line
    }
}

/// Why a recipe did not run. Nothing has run when any of these is returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecipeError {
    BadName(String),
    NotAnInputWord(String),
    /// A quoted value on a session's line that does not end, or goes on past its closing quote.
    BadQuote(String),
    GivenTwice(String),
    NoStateDirectory,
    NotFound {
        name: String,
        directory: PathBuf,
        /// The recipes the directory does hold, as [`names`] lists them.
        stored: Vec<String>,
    },
    /// The file is reached through the workspace, where the file tools could have written it.
    ReachedThroughWorkspace(PathBuf),
    Unreadable {
        path: PathBuf,
        why: String,
    },
    TooLarge(PathBuf),
    Malformed(String),
    TooManySteps,
    BadInputName(String),
    Undeclared(String),
    Missing(Vec<String>),
    UnknownPlaceholder(String),
    NotAWorkspaceFile {
        input: String,
        value: String,
    },
}

impl std::fmt::Display for RecipeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let said = match self {
            Self::BadName(name) => t!(recipe_bad_name, name = name),
            Self::NotAnInputWord(word) => t!(recipe_not_an_input_word, word = word),
            Self::BadQuote(input) => t!(recipe_input_quote, input = input),
            Self::GivenTwice(input) => t!(recipe_input_given_twice, input = input),
            Self::NoStateDirectory => t!(recipe_no_state_directory).to_string(),
            Self::NotFound {
                name,
                directory,
                stored,
            } => with_names(
                t!(
                    recipe_not_found,
                    name = name,
                    directory = directory.display().to_string()
                ),
                stored,
            ),
            Self::ReachedThroughWorkspace(path) => t!(
                recipe_reached_through_the_workspace,
                path = path.display().to_string()
            ),
            Self::Unreadable { path, why } => t!(
                recipe_unreadable,
                path = path.display().to_string(),
                why = why
            ),
            Self::TooLarge(path) => t!(recipe_too_large, path = path.display().to_string()),
            Self::Malformed(detail) => t!(recipe_malformed, detail = detail),
            Self::TooManySteps => t!(recipe_too_many_steps, most = MAX_STEPS),
            Self::BadInputName(input) => t!(recipe_bad_input_name, input = input),
            Self::Undeclared(input) => t!(recipe_input_undeclared, input = input),
            Self::Missing(inputs) => t!(recipe_inputs_missing, inputs = inputs.join(", ")),
            Self::UnknownPlaceholder(input) => t!(recipe_placeholder_unknown, input = input),
            Self::NotAWorkspaceFile { input, value } => {
                t!(recipe_input_not_a_file, input = input, value = value)
            }
        };
        write!(f, "{said}")
    }
}

impl std::error::Error for RecipeError {}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    inputs: BTreeMap<String, Input>,
    steps: Vec<Value>,
}

/// `{"parallel": {...}}` in the list of steps (RECIPE-10).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ParallelNode {
    parallel: Parallel,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Parallel {
    join: JoinWord,
    #[serde(rename = "atOnce", default = "at_once")]
    at_once: usize,
    branches: Vec<Vec<Step>>,
}

fn at_once() -> usize {
    4
}

#[derive(Debug, Deserialize)]
enum JoinWord {
    #[serde(rename = "all")]
    All,
    #[serde(rename = "allSettled")]
    AllSettled,
}

/// `{"repeat": {...}}` in the list of steps (RECIPE-12).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RepeatNode {
    repeat: Repeat,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Repeat {
    max: usize,
    #[serde(default)]
    until: Option<Until>,
    steps: Vec<Step>,
}

/// The one stop condition there is. A step's output has no spelling here (RECIPE-13).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Until {
    #[serde(rename = "fileExists")]
    file_exists: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    #[serde(rename = "type")]
    kind: Kind,
    /// What the input is for, shown when the person is asked for it.
    #[serde(default)]
    description: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    String,
    File,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    capability: String,
    #[serde(default)]
    args: Map<String, Value>,
}

/// A recipe with its inputs put in: its steps in the planner's own shape, not yet checked.
pub(crate) struct Filled {
    pub(crate) description: Option<String>,
    pub(crate) steps: Vec<Value>,
    /// The `parallel` and `repeat` nodes, as ranges over `steps`.
    pub(crate) blocks: Vec<Block>,
}

/// The text of the recipe `name`, and the path it was read from, from the state directory `home`.
///
/// The text is not yet labelled. The caller labels it as the person's own configuration, which it
/// is only because this refuses a file reached through the workspace: a path the file tools can
/// write, or a link under one, is not something the person is known to have written (RECIPE-3).
pub(crate) fn read(
    home: Option<&Path>,
    workspace: &Workspace,
    name: &str,
) -> Result<(PathBuf, String), RecipeError> {
    if !is_name(name) {
        return Err(RecipeError::BadName(name.to_string()));
    }
    let home = home.ok_or(RecipeError::NoStateDirectory)?;
    let directory = home.join(DIRECTORY);
    let path = directory.join(format!("{name}.json"));
    // Asked before the link walk, which answers "through the workspace" for a path it cannot
    // follow, and a recipe that is not there is a different thing to be told.
    if std::fs::symlink_metadata(&path).is_err() {
        return Err(RecipeError::NotFound {
            name: name.to_string(),
            stored: names(Some(home), workspace),
            directory,
        });
    }
    if crate::skills::goes_through_the_workspace(workspace, &path) {
        return Err(RecipeError::ReachedThroughWorkspace(path));
    }
    let unreadable = |why: std::io::Error| RecipeError::Unreadable {
        path: path.clone(),
        why: why.to_string(),
    };
    // A pipe or a device would be read without end.
    let metadata = std::fs::metadata(&path).map_err(unreadable)?;
    if !metadata.is_file() {
        return Err(unreadable(std::io::ErrorKind::InvalidInput.into()));
    }
    if metadata.len() > MAX_BYTES {
        return Err(RecipeError::TooLarge(path));
    }
    let text = std::fs::read_to_string(&path).map_err(unreadable)?;
    Ok((path, text))
}

/// The names of the recipes in the state directory `home`, sorted (RECIPE-14).
///
/// The directory is listed and no file in it is opened. A directory or an entry reached through the
/// workspace is left out before its name is used, as [`read`] refuses it: what the file tools or a
/// checkout can write may hold a name the person did not choose (RECIPE-3).
pub fn names(home: Option<&Path>, workspace: &Workspace) -> Vec<String> {
    let Some(directory) = home.map(|home| home.join(DIRECTORY)) else {
        return Vec::new();
    };
    if crate::skills::goes_through_the_workspace(workspace, &directory) {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(&directory) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            if crate::skills::goes_through_the_workspace(workspace, &path) || !path.is_file() {
                return None;
            }
            let file = entry.file_name().into_string().ok()?;
            let name = file.strip_suffix(".json")?;
            is_name(name).then(|| name.to_string())
        })
        .collect();
    names.sort_unstable();
    names
}

/// `said`, followed by a line naming the stored recipes where there are any.
pub fn with_names(said: String, names: &[String]) -> String {
    if names.is_empty() {
        return said;
    }
    format!("{said}\n{}", t!(recipe_names, names = names.join(", ")))
}

/// A recipe's text, parsed, once the names it declares and the names given to it agree.
fn document(text: &str, request: &Request) -> Result<Document, RecipeError> {
    let document: Document =
        serde_json::from_str(text).map_err(|e| RecipeError::Malformed(e.to_string()))?;
    if let Some(input) = document.inputs.keys().find(|input| !is_input_name(input)) {
        return Err(RecipeError::BadInputName(input.clone()));
    }
    if let Some((input, _)) = request
        .inputs
        .iter()
        .find(|(input, _)| !document.inputs.contains_key(input))
    {
        return Err(RecipeError::Undeclared(input.clone()));
    }
    Ok(document)
}

/// An input a run was not given, and what the recipe says it is for.
pub(crate) struct Missing {
    pub(crate) input: String,
    description: Option<String>,
}

/// The inputs the recipe declares that `request` gave no value. The text is trusted, as for
/// [`fill`].
pub(crate) fn missing(text: &str, request: &Request) -> Result<Vec<Missing>, RecipeError> {
    Ok(document(text, request)?
        .inputs
        .into_iter()
        .filter(|(input, _)| !request.inputs.iter().any(|(given, _)| given == input))
        .map(|(input, declared)| Missing {
            input,
            description: declared.description,
        })
        .collect())
}

/// What a question for a recipe's input has its key begin with.
const INPUT_KEY: &str = "recipe input ";

/// One question for each missing input, answered in the person's own words (RECIPE-14). Each key is
/// new, so an interface that remembers answers by key asks again on the next run.
pub(crate) fn input_questions(name: &str, missing: &[Missing]) -> Asking {
    static ASKED: AtomicU64 = AtomicU64::new(0);
    let questions = missing
        .iter()
        .map(|missing| {
            let mut said = t!(
                recipe_ask_input,
                recipe = name,
                input = missing.input.as_str()
            );
            if let Some(description) = &missing.description {
                said.push('\n');
                said.push_str(description);
            }
            Question::new(t!(recipe_ask_header), said, Vec::new(), false)
        })
        .collect();
    let mut asking = bravebot_core::ask::asking(&Series::new(questions));
    for prompt in &mut asking.prompts {
        prompt.key = format!("{INPUT_KEY}{}", ASKED.fetch_add(1, Ordering::Relaxed));
    }
    asking
}

/// Whether these questions are a recipe run asking for its inputs, which an interface draws while
/// the run waits.
pub fn asks_for_inputs(asking: &Asking) -> bool {
    !asking.prompts.is_empty()
        && asking
            .prompts
            .iter()
            .all(|prompt| prompt.key.starts_with(INPUT_KEY))
}

/// Read a recipe's text and put the run's input values into its steps.
///
/// Values go into parsed strings, never into the JSON source, so no value can add a step, an
/// argument or a key (RECIPE-6). The text is trusted: the caller has read it through the gate.
pub(crate) fn fill(
    text: &str,
    request: &Request,
    workspace: &Workspace,
) -> Result<Filled, RecipeError> {
    let document = document(text, request)?;
    let values: BTreeMap<&str, &str> = request
        .inputs
        .iter()
        .map(|(input, value)| (input.as_str(), value.as_str()))
        .collect();
    let missing: Vec<String> = document
        .inputs
        .keys()
        .filter(|input| !values.contains_key(input.as_str()))
        .cloned()
        .collect();
    if !missing.is_empty() {
        return Err(RecipeError::Missing(missing));
    }
    for (input, declared) in &document.inputs {
        let value = values[input.as_str()];
        if declared.kind == Kind::File && !names_a_workspace_file(workspace, value) {
            return Err(RecipeError::NotAWorkspaceFile {
                input: input.clone(),
                value: value.to_string(),
            });
        }
    }

    let mut steps = Vec::new();
    let mut blocks = Vec::new();
    let push = |steps: &mut Vec<Value>, step: Step| -> Result<(), RecipeError> {
        if steps.len() == MAX_STEPS {
            return Err(RecipeError::TooManySteps);
        }
        let mut args = Map::new();
        for (key, value) in step.args {
            args.insert(key, substitute(value, &values)?);
        }
        let mut filled = Map::new();
        filled.insert("capability".to_string(), Value::String(step.capability));
        filled.insert("args".to_string(), Value::Object(args));
        steps.push(Value::Object(filled));
        Ok(())
    };
    for entry in document.steps {
        // Which of the three an entry is comes from the key it is written under, so that a
        // mistake inside a block is reported as that block's rather than as an unknown step.
        if entry.get("parallel").is_some() {
            let node: ParallelNode = node(entry)?;
            let mut branches = Vec::with_capacity(node.parallel.branches.len());
            for branch in node.parallel.branches {
                let start = steps.len();
                for step in branch {
                    push(&mut steps, step)?;
                }
                branches.push(start..steps.len());
            }
            blocks.push(Block::Parallel {
                join: match node.parallel.join {
                    JoinWord::All => Join::All,
                    JoinWord::AllSettled => Join::AllSettled,
                },
                at_once: node.parallel.at_once,
                branches,
            });
        } else if entry.get("repeat").is_some() {
            let node: RepeatNode = self::node(entry)?;
            let until = match node.repeat.until {
                Some(until) => Some(substituted(&until.file_exists, &values)?),
                None => None,
            };
            let start = steps.len();
            for step in node.repeat.steps {
                push(&mut steps, step)?;
            }
            blocks.push(Block::Repeat {
                max: node.repeat.max,
                until,
                steps: start..steps.len(),
            });
        } else {
            push(&mut steps, node(entry)?)?;
        }
    }

    Ok(Filled {
        description: document.description,
        steps,
        blocks,
    })
}

/// One entry of the steps list, read as what its key says it is.
fn node<T: serde::de::DeserializeOwned>(entry: Value) -> Result<T, RecipeError> {
    serde_json::from_value(entry).map_err(|e| RecipeError::Malformed(e.to_string()))
}

/// Put the values into every string of one argument, nested ones included.
fn substitute(value: Value, values: &BTreeMap<&str, &str>) -> Result<Value, RecipeError> {
    Ok(match value {
        Value::String(text) => Value::String(substituted(&text, values)?),
        Value::Array(entries) => Value::Array(
            entries
                .into_iter()
                .map(|entry| substitute(entry, values))
                .collect::<Result<_, _>>()?,
        ),
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .map(|(key, field)| Ok((key, substitute(field, values)?)))
                .collect::<Result<_, RecipeError>>()?,
        ),
        other => other,
    })
}

/// `text` with each `{{name}}` replaced by that input's value, in one pass, so a value that itself
/// reads `{{other}}` stays as it is.
///
/// A placeholder is `{{`, an input name and `}}` with nothing between. Other braces are text.
fn substituted(text: &str, values: &BTreeMap<&str, &str>) -> Result<String, RecipeError> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("{{") {
        out.push_str(before);
        match after
            .split_once("}}")
            .filter(|(name, _)| is_input_name(name))
        {
            Some((name, tail)) => {
                let value = values
                    .get(name)
                    .ok_or_else(|| RecipeError::UnknownPlaceholder(name.to_string()))?;
                out.push_str(value);
                rest = tail;
            }
            // One brace on, so `{{{name}}` still finds the placeholder inside it.
            None => {
                out.push('{');
                rest = rest
                    .strip_prefix(before)
                    .and_then(|from| from.strip_prefix('{'))
                    .unwrap_or_default();
            }
        }
    }
    out.push_str(rest);
    Ok(out)
}

/// Whether `value` is a relative path that names a regular file inside the workspace root, with
/// every link followed (RECIPE-8). No file is opened, and the answer vouches for nothing.
fn names_a_workspace_file(workspace: &Workspace, value: &str) -> bool {
    let spelled = Path::new(value);
    let relative = !value.starts_with('~')
        && spelled
            .components()
            .all(|step| matches!(step, Component::Normal(_) | Component::CurDir));
    if !relative {
        return false;
    }
    let Ok(resolved) = workspace.resolve(value) else {
        return false;
    };
    let (Ok(lands), Ok(root)) = (
        std::fs::canonicalize(resolved),
        std::fs::canonicalize(workspace.root()),
    ) else {
        return false;
    };
    lands.starts_with(root) && lands.is_file()
}

/// Whether this may name a recipe: `[a-z0-9][a-z0-9-]*`, so a name holds no separator and no dot.
fn is_name(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    name.starts_with(plain) && name.chars().all(|c| plain(c) || c == '-')
}

/// Whether this may name an input: `[A-Za-z_][A-Za-z0-9_-]*`.
fn is_input_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
#[expect(clippy::panic, reason = "a test fails by panicking")]
#[expect(
    clippy::let_underscore_must_use,
    reason = "a scratch directory that was not there needs no removing"
)]
mod tests {
    use super::*;

    fn words(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    /// A directory of the calling test's own: tests run side by side and several take a root.
    fn scratch(name: &str) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        // nosemgrep: rust.lang.security.temp-dir.temp-dir
        let path = std::env::temp_dir().join(format!(
            "bravebot-recipe-{}-{number}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create scratch");
        std::fs::canonicalize(&path).expect("canonical scratch")
    }

    fn asked(given: &[&str], root: &Path) -> (Request, Workspace) {
        let request = Request::parse("tidy", &words(given)).expect("a request");
        (request, Workspace::new(root).expect("open"))
    }

    fn filled(document: &str, given: &[&str], root: &Path) -> Result<Filled, RecipeError> {
        let (request, workspace) = asked(given, root);
        fill(document, &request, &workspace)
    }

    fn refusal(document: &str, given: &[&str]) -> RecipeError {
        let root = scratch("refusal");
        match filled(document, given, &root) {
            Ok(_) => panic!("{document} was accepted with {given:?}"),
            Err(refused) => refused,
        }
    }

    /// RECIPE-7. A value holds spaces and `=` as the shell passed it. The regression it rejects is a
    /// split at the last `=`, or a value cut at a space.
    #[test]
    fn a_word_is_split_at_its_first_equals_sign() {
        let request = Request::parse("tidy", &words(&["note=a b=c", "other="])).expect("parses");

        assert_eq!(
            request.inputs,
            vec![
                ("note".to_string(), "a b=c".to_string()),
                ("other".to_string(), String::new()),
            ]
        );
        assert_eq!(request.line(), "recipe tidy note=a b=c other=");
    }

    /// RECIPE-7. Regressions: a name that walks out of the directory, a bare word dropped silently,
    /// and a second value replacing the first without a word.
    #[test]
    fn a_name_or_a_word_that_is_not_one_is_refused() {
        for name in ["", "../tidy", "a/b", "Tidy", "-tidy", "tidy.json"] {
            assert_eq!(
                Request::parse(name, &[]),
                Err(RecipeError::BadName(name.to_string()))
            );
        }
        assert_eq!(
            Request::parse("tidy", &words(&["note.md"])),
            Err(RecipeError::NotAnInputWord("note.md".to_string()))
        );
        assert_eq!(
            Request::parse("tidy", &words(&["=x"])),
            Err(RecipeError::NotAnInputWord("=x".to_string()))
        );
        assert_eq!(
            Request::parse("tidy", &words(&["a=1", "a=2"])),
            Err(RecipeError::GivenTwice("a".to_string()))
        );
    }

    /// RECIPE-14. Double quotes keep a value that holds a space together. The regressions it rejects
    /// are a quoted value cut at the space, the quotes kept in the value, and an unended quote or
    /// text after one taken as a value.
    #[test]
    fn a_quoted_value_on_a_line_holds_spaces() {
        let request = Request::parse_line("tidy", r#" a="my \"old\" \\ notes"  b=x"y  c="" "#)
            .expect("parses");

        assert_eq!(
            request,
            Request::parse("tidy", &words(&[r#"a=my "old" \ notes"#, r#"b=x"y"#, "c="]))
                .expect("parses")
        );
        for typed in [r#"a="my notes"#, r#"a="my"notes"#] {
            assert_eq!(
                Request::parse_line("tidy", typed),
                Err(RecipeError::BadQuote("a".to_string())),
                "{typed}"
            );
        }
    }

    /// RECIPE-4. A misspelled key at any level is refused. The regression it rejects is a parser
    /// that skips what it does not know, so a misspelled `args` or a later `until` is dropped and
    /// the run does something other than what the file says.
    #[test]
    fn an_unknown_key_at_any_level_is_refused() {
        for document in [
            r#"{"steps": [], "step": []}"#,
            r#"{"steps": [{"capability": "FILE_LIST", "arg": {}}]}"#,
            r#"{"steps": [{"capability": "FILE_LIST", "args": "x"}]}"#,
            r#"{"inputs": {"a": {"type": "string", "default": "x"}}, "steps": []}"#,
            r#"{"inputs": {"a": {"type": "prompt"}}, "steps": []}"#,
            r#"{"inputs": {"a": {}}, "steps": []}"#,
            "```json\n{\"steps\": []}\n```",
            r#"{"steps": [{"parallel": {"join": "all", "branches": []}, "atOnce": 1}]}"#,
            r#"{"steps": [{"parallel": {"join": "all", "branches": [], "atonce": 1}}]}"#,
            r#"{"steps": [{"repeat": {"max": 1, "steps": []}, "max": 1}]}"#,
            r#"{"steps": [{"repeat": {"max": 1, "steps": [], "untill": {"fileExists": "a"}}}]}"#,
        ] {
            assert!(
                matches!(refusal(document, &[]), RecipeError::Malformed(_)),
                "{document}"
            );
        }
    }

    /// RECIPE-4. Regression: no bound on the steps, or a bound off by one.
    #[test]
    fn a_recipe_holds_at_most_fifty_steps() {
        let root = scratch("fifty");
        let document = |steps: usize| {
            format!(
                r#"{{"steps": [{}]}}"#,
                vec![r#"{"capability": "FILE_LIST"}"#; steps].join(",")
            )
        };

        assert_eq!(
            filled(&document(50), &[], &root)
                .expect("fifty")
                .steps
                .len(),
            50
        );
        assert_eq!(
            filled(&document(51), &[], &root).err(),
            Some(RecipeError::TooManySteps)
        );
    }

    /// RECIPE-6. A value full of JSON syntax and of another placeholder lands in the one string it
    /// was put in. The regressions it rejects are substitution into the source text, which lets the
    /// quote close the string and add a step, and substitution repeated until no `{{` is left.
    #[test]
    fn a_value_changes_one_string_and_nothing_else() {
        let root = scratch("structure");
        let document = r#"{"inputs": {"a": {"type": "string"}, "b": {"type": "string"}},
            "steps": [{"capability": "TRANSFORM",
                       "args": {"instruction": "{{a}} and {{b}}", "from": ["{{b}}"],
                                "arguments": {"deep": "{{a}}"}}}]}"#;
        let hostile = r#""}}, {"capability": "FILE_WRITE"}, {"{{b}}"#;

        let steps = filled(document, &[&format!("a={hostile}"), "b=two"], &root)
            .expect("fills")
            .steps;

        assert_eq!(steps.len(), 1);
        assert_eq!(
            steps[0],
            serde_json::json!({"capability": "TRANSFORM", "args": {
                "instruction": format!("{hostile} and two"),
                "from": ["two"],
                "arguments": {"deep": hostile},
            }})
        );
    }

    /// RECIPE-6. Only `{{name}}` is a placeholder. The regressions it rejects are refusing every
    /// brace in a body, and missing a placeholder behind an extra brace.
    #[test]
    fn other_braces_are_text() {
        let values = BTreeMap::from([("a", "1")]);

        assert_eq!(
            substituted("{{ a }} {{a} {} }} {{", &values).expect("text"),
            "{{ a }} {{a} {} }} {{"
        );
        assert_eq!(
            substituted("{{{a}}} é{{a}}", &values).expect("fills"),
            "{1} é1"
        );
    }

    /// RECIPE-5, RECIPE-6. Regressions: a missing input read as empty, an undeclared one ignored,
    /// and an unknown placeholder left in the step as written.
    #[test]
    fn inputs_that_do_not_match_the_recipe_are_refused() {
        let declared = r#"{"inputs": {"a": {"type": "string"}, "b": {"type": "string"}},
            "steps": []}"#;
        assert_eq!(
            refusal(declared, &[]),
            RecipeError::Missing(words(&["a", "b"]))
        );
        assert_eq!(
            refusal(declared, &["a=1"]),
            RecipeError::Missing(words(&["b"]))
        );
        assert_eq!(
            refusal(declared, &["a=1", "b=2", "c=3"]),
            RecipeError::Undeclared("c".to_string())
        );
        assert_eq!(
            refusal(
                r#"{"steps": [{"capability": "FILE_READ", "args": {"path": "{{a}}"}}]}"#,
                &[]
            ),
            RecipeError::UnknownPlaceholder("a".to_string())
        );
        assert_eq!(
            refusal(
                r#"{"inputs": {"a b": {"type": "string"}}, "steps": []}"#,
                &[]
            ),
            RecipeError::BadInputName("a b".to_string())
        );
    }

    /// RECIPE-14. An interface draws a recipe's own questions while the run waits, and no other. The
    /// regressions it rejects are a model's question taken for a recipe's, so that it is drawn under
    /// the recipe's title, and a series with no question taken for one.
    #[test]
    fn only_the_questions_for_a_recipes_inputs_ask_for_inputs() {
        let own = input_questions(
            "tidy",
            &[Missing {
                input: "note".to_string(),
                description: None,
            }],
        );
        let ordinary = bravebot_core::ask::asking(&Series::new(vec![Question::new(
            "recipe input",
            "tidy needs a value for note",
            Vec::new(),
            false,
        )]));
        let empty = bravebot_core::ask::asking(&Series::new(Vec::new()));

        assert!(asks_for_inputs(&own));
        assert!(!asks_for_inputs(&ordinary));
        assert!(!asks_for_inputs(&empty));
    }

    /// RECIPE-14. The stored recipes are the `.json` files whose names may name a recipe, sorted.
    /// The regressions it rejects are a file that is no recipe listed as one, a directory listed,
    /// and the order the file system gives them in shown as it comes.
    #[test]
    fn the_stored_recipes_are_the_named_json_files_in_order() {
        let home = scratch("names-home");
        let workspace = Workspace::new(scratch("names-work")).expect("open");
        assert!(names(None, &workspace).is_empty());
        assert!(names(Some(&home), &workspace).is_empty(), "no directory");
        let directory = home.join(DIRECTORY);
        std::fs::create_dir(&directory).expect("recipes");
        assert!(names(Some(&home), &workspace).is_empty(), "empty directory");

        for file in [
            "tidy.json",
            "b-2.json",
            "a.json",
            "Upper.json",
            "-dash.json",
            "two.dots.json",
            "notes.txt",
            "old.json.bak",
            "bare",
        ] {
            std::fs::write(directory.join(file), "{}").expect("seed");
        }
        std::fs::create_dir(directory.join("folder.json")).expect("folder");

        assert_eq!(names(Some(&home), &workspace), words(&["a", "b-2", "tidy"]));
    }

    /// RECIPE-3, RECIPE-14. A name the workspace could have chosen is not listed. The regressions
    /// it rejects are listing a `recipes` directory or an entry linked into the workspace, and a
    /// state directory the workspace holds.
    #[test]
    #[cfg(unix)]
    fn a_recipe_reached_through_the_workspace_is_not_listed() {
        let root = scratch("listed-work");
        std::fs::create_dir(root.join(DIRECTORY)).expect("recipes");
        std::fs::write(root.join(DIRECTORY).join("planted.json"), "{}").expect("seed");
        let workspace = Workspace::new(&root).expect("open");
        assert!(names(Some(&root), &workspace).is_empty(), "held");

        let linked = scratch("listed-linked");
        std::os::unix::fs::symlink(root.join(DIRECTORY), linked.join(DIRECTORY)).expect("link");
        assert!(names(Some(&linked), &workspace).is_empty(), "directory");

        let home = scratch("listed-home");
        std::fs::create_dir(home.join(DIRECTORY)).expect("recipes");
        std::fs::write(home.join(DIRECTORY).join("own.json"), "{}").expect("seed");
        std::os::unix::fs::symlink(
            root.join(DIRECTORY).join("planted.json"),
            home.join(DIRECTORY).join("planted.json"),
        )
        .expect("link");
        assert_eq!(names(Some(&home), &workspace), words(&["own"]));
    }

    /// RECIPE-14. A name no recipe has is answered with the names there are. The regression it
    /// rejects is a refusal that leaves the person to list the directory to find a spelling.
    #[test]
    fn a_recipe_that_is_not_found_names_the_stored_ones() {
        let home = scratch("missing-home");
        let workspace = Workspace::new(scratch("missing-work")).expect("open");
        std::fs::create_dir(home.join(DIRECTORY)).expect("recipes");
        let refused = |name: &str| match read(Some(&home), &workspace, name) {
            Ok(_) => panic!("{name} was read"),
            Err(refused) => refused.to_string(),
        };
        let plain = t!(
            recipe_not_found,
            name = "tidi",
            directory = home.join(DIRECTORY).display().to_string()
        );
        assert_eq!(refused("tidi"), plain);

        std::fs::write(home.join(DIRECTORY).join("tidy.json"), "{}").expect("seed");
        std::fs::write(home.join(DIRECTORY).join("poll.json"), "{}").expect("seed");
        assert_eq!(
            refused("tidi"),
            format!("{plain}\n{}", t!(recipe_names, names = "poll, tidy"))
        );
    }

    /// RECIPE-8. A `file` input names a regular file inside the workspace. The regressions it
    /// rejects are taking an absolute path or one through `..` that lands inside, taking a
    /// directory or a missing name, and following a link out of the workspace.
    #[test]
    fn a_file_input_names_a_regular_file_inside_the_workspace() {
        let outside = scratch("file-outside");
        std::fs::write(outside.join("secret.md"), "x").expect("seed");
        let root = scratch("file-inside");
        std::fs::create_dir(root.join("notes")).expect("seed");
        std::fs::write(root.join("notes/a.md"), "x").expect("seed");
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.join("secret.md"), root.join("link.md")).expect("link");
        let document = r#"{"inputs": {"note": {"type": "file"}}, "steps": []}"#;

        for accepted in ["notes/a.md", "./notes/a.md"] {
            assert!(
                filled(document, &[&format!("note={accepted}")], &root).is_ok(),
                "{accepted}"
            );
        }
        let absolute = root.join("notes/a.md").display().to_string();
        for refused in [
            "",
            "notes",
            "missing.md",
            "notes/../notes/a.md",
            "~/a.md",
            "link.md",
            absolute.as_str(),
        ] {
            let word = format!("note={refused}");
            assert_eq!(
                filled(document, &[&word], &root).err(),
                Some(RecipeError::NotAWorkspaceFile {
                    input: "note".to_string(),
                    value: refused.to_string(),
                }),
                "{refused}"
            );
        }
    }
}
