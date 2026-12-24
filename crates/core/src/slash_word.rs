//! The grammar of a slash command word (CMD-2), shared by the terminal's command table and the
//! editor dispatch of ACP-13, so a line is a command in both or in neither.
//!
//! Pure functions over the text a person typed. Nothing here reads a file, a model's output or a
//! tool result: the caller passes the person's own line and a word fixed in code.

/// The argument given to `command`, if that is what the line is.
///
/// The line is trimmed first, so a leading space or a trailing newline does not defeat a command.
/// `None` for anything else, so a prompt that merely mentions the word is still a prompt, and so is
/// a longer word that happens to start with it. The bare command with no argument is `Some("")`,
/// which the caller answers by saying what it needs rather than silently doing nothing. The
/// argument is the rest after one space, trimmed.
#[must_use]
pub fn argument_to<'a>(line: &'a str, command: &str) -> Option<&'a str> {
    let rest = line.trim().strip_prefix(command)?;
    if rest.is_empty() {
        return Some("");
    }
    // A following character that is not a space means a longer word, not this command.
    rest.strip_prefix(' ').map(str::trim)
}

/// Whether a line whose argument [`argument_to`] returned is the command.
///
/// A command that takes no argument is only ever itself: followed by words, the line is a prompt
/// (CMD-2). A command that takes an argument is the command whatever follows.
#[must_use]
pub fn is_the_command(argument: &str, takes_argument: bool) -> bool {
    takes_argument || argument.is_empty()
}

/// The model names and the prompt a `/best-of` argument names (CMD-39).
///
/// Names stay in the order typed, with quotes and escapes already applied. The prompt is the
/// characters after the cut, trimmed the way [`argument_to`] trims any argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BestOf {
    pub models: Vec<String>,
    pub prompt: String,
}

/// Why a `/best-of` argument does not name models and a prompt.
///
/// Membership in the spawn set, a refused model, and a bound the turn cannot meet are the caller's.
/// This only says the line itself does not cut where the command requires.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BestOfRefusal {
    /// No bare `--` word.
    NoSeparator,
    /// A bare `--` with no name before it.
    NoModel,
    /// A bare `--` with nothing after it once trimmed.
    NoPrompt,
    /// A `"` that never closed.
    UnclosedQuote,
    /// A quoted name that is empty once trimmed.
    EmptyName,
    /// The same name twice.
    DuplicateName,
}

/// Split a `/best-of` argument at the first bare `--` word (CMD-39).
///
/// A word is `--` only with whitespace or the edge of the argument on each side. A name that holds
/// a space is written in double quotes, and `\"` and `\\` inside those quotes stand for a quote
/// and a backslash. The prompt after the cut is trimmed as [`argument_to`] trims any argument, and
/// a later `--` stays in it.
pub fn best_of(argument: &str) -> Result<BestOf, BestOfRefusal> {
    let mut models = Vec::new();
    let mut name = String::new();
    let mut quoted = false;
    let mut escape = false;
    let mut seen = false;
    let bytes = argument.as_bytes();
    let mut index = 0;
    let opening = argument.trim_start();
    if opening == "--" || opening.starts_with("-- ") || opening.starts_with("--\t") {
        return Err(BestOfRefusal::NoModel);
    }
    while index < bytes.len() {
        let character = next_char_at(argument, index);
        let width = character.len_utf8();
        if quoted {
            if escape {
                match character {
                    '"' | '\\' => name.push(character),
                    _ => {
                        name.push('\\');
                        name.push(character);
                    }
                }
                escape = false;
            } else if character == '\\' {
                escape = true;
            } else if character == '"' {
                quoted = false;
            } else {
                name.push(character);
            }
            index += width;
            continue;
        }
        if character == '"' {
            if !name.is_empty() {
                return Err(BestOfRefusal::UnclosedQuote);
            }
            quoted = true;
            seen = true;
            index += width;
            continue;
        }
        if character.is_whitespace() {
            if seen {
                push_name(&mut models, &mut name)?;
                seen = false;
            }
            #[expect(
                clippy::string_slice,
                reason = "the index walks one UTF-8 character at a time from the start of the argument"
            )]
            let rest = argument[index..].trim_start();
            if rest == "--" || rest.starts_with("-- ") || rest.starts_with("--\t") {
                let Some(after) = rest.strip_prefix("--") else {
                    return Err(BestOfRefusal::NoSeparator);
                };
                let prompt = after.trim();
                if models.is_empty() {
                    return Err(BestOfRefusal::NoModel);
                }
                if prompt.is_empty() {
                    return Err(BestOfRefusal::NoPrompt);
                }
                return Ok(BestOf {
                    models,
                    prompt: prompt.to_string(),
                });
            }
            index += width;
            continue;
        }
        name.push(character);
        seen = true;
        index += width;
    }
    if quoted || escape {
        return Err(BestOfRefusal::UnclosedQuote);
    }
    if seen {
        push_name(&mut models, &mut name)?;
    }
    Err(BestOfRefusal::NoSeparator)
}

/// The character `argument` holds at a byte index already known to fall on one.
#[expect(
    clippy::string_slice,
    reason = "the index walks one UTF-8 character at a time from the start of the argument"
)]
fn next_char_at(argument: &str, index: usize) -> char {
    argument[index..].chars().next().unwrap_or('\u{FFFD}')
}

/// Keep one finished name, refusing one that is empty once trimmed or already kept.
fn push_name(models: &mut Vec<String>, name: &mut String) -> Result<(), BestOfRefusal> {
    let kept = std::mem::take(name);
    let kept = kept.trim().to_string();
    if kept.is_empty() {
        return Err(BestOfRefusal::EmptyName);
    }
    if models.iter().any(|held| held == &kept) {
        return Err(BestOfRefusal::DuplicateName);
    }
    models.push(kept);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{BestOfRefusal, argument_to, best_of, is_the_command};

    /// CMD-2. The whole word, and an argument only after a space; the line is trimmed first.
    ///
    /// Rejects: a prefix match on the word, a line that is not trimmed, and a bare word that is
    /// not the command.
    #[test]
    fn the_word_is_whole_and_the_line_is_trimmed() {
        assert_eq!(argument_to("/rename a name", "/rename"), Some("a name"));
        assert_eq!(argument_to("/rename", "/rename"), Some(""));
        assert_eq!(argument_to("/rename\n", "/rename"), Some(""));
        assert_eq!(argument_to(" /rename", "/rename"), Some(""));
        assert_eq!(
            argument_to("  /rename  spaced  ", "/rename"),
            Some("spaced")
        );
        assert_eq!(argument_to("/renamed thing", "/rename"), None);
        assert_eq!(argument_to("/rename\nthing", "/rename"), None);
        assert_eq!(argument_to("please /rename it", "/rename"), None);
    }

    /// CMD-2. A command that takes no argument is not the command when words follow it.
    ///
    /// Rejects: running a no-argument command on a line that carries words.
    #[test]
    fn a_command_without_an_argument_is_not_typed_when_words_follow() {
        assert!(is_the_command("", false));
        assert!(!is_the_command("please", false));
        assert!(is_the_command("", true));
        assert!(is_the_command("a focus", true));
    }

    /// CMD-39. The cut is the first bare `--`, quotes and escapes name one model, and the prompt
    /// after the cut is trimmed and kept whole.
    ///
    /// Rejects: cutting on `--sonnet` or on a later `--`, dropping the escapes, and trimming a
    /// quoted name into a different word.
    #[expect(
        clippy::panic,
        reason = "a line the clause's table names is a fixture, and a parse error is the test failing"
    )]
    #[test]
    fn best_of_keeps_the_prompt_after_the_first_bare_cut() {
        let parsed = best_of("opus sonnet -- fix the parser")
            .unwrap_or_else(|reason| panic!("the example line parses: {reason:?}"));
        assert_eq!(parsed.models, ["opus", "sonnet"]);
        assert_eq!(parsed.prompt, "fix the parser");

        let parsed = best_of("\"my model\" haiku -- fix the parser")
            .unwrap_or_else(|reason| panic!("a quoted name parses: {reason:?}"));
        assert_eq!(parsed.models, ["my model", "haiku"]);

        let parsed = best_of("opus sonnet -- fix the -- parser")
            .unwrap_or_else(|reason| panic!("a later cut stays in the prompt: {reason:?}"));
        assert_eq!(parsed.prompt, "fix the -- parser");

        let parsed = best_of("  opus   sonnet  --   fix the parser  ")
            .unwrap_or_else(|reason| panic!("space around the cut is trimmed: {reason:?}"));
        assert_eq!(parsed.models, ["opus", "sonnet"]);
        assert_eq!(parsed.prompt, "fix the parser");

        let parsed = best_of(r#""say \"hi\"" "a\\b" -- go"#)
            .unwrap_or_else(|reason| panic!("escapes inside quotes parse: {reason:?}"));
        assert_eq!(parsed.models, ["say \"hi\"", "a\\b"]);
        assert_eq!(parsed.prompt, "go");

        let parsed = best_of("opus --sonnet -- fix the parser")
            .unwrap_or_else(|reason| panic!("a dashed word is a name: {reason:?}"));
        assert_eq!(parsed.models, ["opus", "--sonnet"]);
        assert_eq!(parsed.prompt, "fix the parser");
    }

    /// CMD-39. A line that does not cut, names nothing, quotes nothing closed, names a model
    /// twice, or quotes an empty name is refused and yields no models.
    #[expect(
        clippy::panic,
        reason = "a dashed word that still parses is a fixture, and a parse error is the test failing"
    )]
    #[test]
    fn best_of_refuses_a_line_that_does_not_name_models_and_a_prompt() {
        assert_eq!(
            best_of("opus sonnet fix the parser"),
            Err(BestOfRefusal::NoSeparator)
        );
        assert_eq!(best_of("opus sonnet --"), Err(BestOfRefusal::NoPrompt));
        assert_eq!(best_of("opus sonnet --   "), Err(BestOfRefusal::NoPrompt));
        assert_eq!(best_of("-- fix the parser"), Err(BestOfRefusal::NoModel));
        let named = best_of("--sonnet -- fix")
            .unwrap_or_else(|reason| panic!("a word that is not a bare cut is a name: {reason:?}"));
        assert_eq!(named.models, ["--sonnet"]);
        assert_eq!(named.prompt, "fix");
        assert_eq!(
            best_of("opus \"unterminated"),
            Err(BestOfRefusal::UnclosedQuote)
        );
        assert_eq!(best_of("\"\" -- fix"), Err(BestOfRefusal::EmptyName));
        assert_eq!(best_of("\"   \" -- fix"), Err(BestOfRefusal::EmptyName));
        assert_eq!(
            best_of("opus opus -- fix"),
            Err(BestOfRefusal::DuplicateName)
        );
        assert_eq!(
            best_of("\"opus\" opus -- fix"),
            Err(BestOfRefusal::DuplicateName)
        );
    }
}
