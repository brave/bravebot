//! Token colour for a fenced block and a write's hunk.
//!
//! A fenced block's lines and a write's hunks are already released for the screen before anything
//! here runs (VIEW-3, VIEW-38): the model's reply and the file's content have already passed the
//! gate that decides a person may see them. What this module adds is a second colour chosen
//! within that already-decided text, from a closed table keyed by a fence's language word or a
//! write's extension. It never changes a character: every span below is an exact slice of the
//! text it was given, and a word the table does not know, or a line past the bound, draws in the
//! caller's own style, unstyled by anything here. Choosing an ink from a label a person already
//! sees, over text already shown, is styling rather than a decision about the content: nothing a
//! person is shown, written, or asked about depends on which colour a token took.
//!
//! The scanner is hand written and single pass, in the same style [`crate::markdown`] uses for
//! the same reason: the text scanned is a reply or a file nobody vouched for, so it never
//! backtracks and never costs more than the length of the line. A line past [`MAX_TOKENIZED_BYTES`]
//! is drawn unstyled rather than scanned, so a single adversarial line cannot cost more than a
//! short one, however the table is grown.
//!
//! `NO_SYNTAX_HIGHLIGHT` turns token colour off on its own, the way `NO_MOTION` turns off the
//! spinner without turning off every other colour this interface draws. `NO_COLOR` already turns
//! every role in the palette to the terminal's own ink (VIEW-20), including the three roles here,
//! so nothing in this module has to read it: a word the table recognises is tokenized either way,
//! and under `NO_COLOR` every class it is sorted into draws the same ink as plain text.

use ratatui::style::Style;
use ratatui::text::Span;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::theme;

/// A line longer than this draws unstyled rather than scanned, so one adversarial line cannot
/// grow the cost of a frame: 4,096 bytes is a bound this program already reads unvouched input to
/// for the same reason (the device listener's read of a connection's first line, in
/// `crates/listener/`).
const MAX_TOKENIZED_BYTES: usize = 4096;

/// Whether token colour is turned off, from `NO_SYNTAX_HIGHLIGHT` in the environment.
static OFF: AtomicBool = AtomicBool::new(false);

/// Read whether the person asked for no token colour, once, before anything is drawn.
///
/// Held in a static for the reason `NO_MOTION`'s answer is: a line is tokenized on every frame a
/// block or a hunk is on screen, and a lookup that locks the environment would be paid for each
/// one.
pub fn sense() {
    OFF.store(
        crate::asked_for(std::env::var_os("NO_SYNTAX_HIGHLIGHT").as_deref()),
        Ordering::Relaxed,
    );
}

/// Whether token colour is turned off.
pub fn off() -> bool {
    OFF.load(Ordering::Relaxed)
}

/// A line's grammar: what starts a comment that runs to the end of the line, which bytes open and
/// close a string, and which words are its keywords.
///
/// Deliberately thin: this never tracks a comment or a string across more than one line, so a
/// block comment is read correctly inside one line and as plain text where it spans several. That
/// keeps every scan independent of the lines around it, with no state to carry, which is what
/// keeps the bound on one line a bound on the whole block.
struct Grammar {
    line_comment: Option<&'static str>,
    quotes: &'static [u8],
    keywords: &'static [&'static str],
    /// Whether a word is compared against `keywords` by folding its case. Every grammar but SQL's
    /// keeps the distinction a word's case makes: `Boolean` is Java's wrapper type and not its
    /// `boolean` keyword, and the same holds for `Type` in Rust or `Map` in Go. SQL is the one
    /// language here where a keyword is conventionally written in whatever case a query's author
    /// chose.
    case_insensitive: bool,
}

const QUOTES_CODE: &[u8] = b"\"'`";

/// Rust's own quote set, with no `'`: a lifetime such as `'a` in `fn f<'a>(x: &'a str)` opens with
/// the same byte a character literal does and never closes, so treating it as a quote reads
/// everything from there to the next `'` or the end of the line as a string. [`char_literal_end`]
/// is what tells the two apart instead: a character literal is consumed and left plain before the
/// generic quote scan below ever sees its byte, including a `"` inside one such as `'"'`, which
/// would otherwise open a string that runs past it to the next `"` or the end of the line. A
/// lifetime, which closes with no following `'`, is left for that scan to pass over one byte at a
/// time, drawing as a plain run of text rather than the string ink.
const RUST_QUOTES: &[u8] = b"\"";

const RUST_KEYWORDS: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
    "ref", "return", "self", "Self", "static", "struct", "super", "trait", "true", "type",
    "unsafe", "use", "where", "while", "yield",
];

const C_KEYWORDS: &[&str] = &[
    "auto",
    "break",
    "case",
    "char",
    "class",
    "const",
    "continue",
    "default",
    "delete",
    "do",
    "double",
    "else",
    "enum",
    "extern",
    "float",
    "for",
    "goto",
    "if",
    "inline",
    "int",
    "long",
    "namespace",
    "new",
    "nullptr",
    "operator",
    "private",
    "protected",
    "public",
    "register",
    "return",
    "short",
    "signed",
    "sizeof",
    "static",
    "struct",
    "switch",
    "template",
    "this",
    "true",
    "false",
    "typedef",
    "typename",
    "union",
    "unsigned",
    "virtual",
    "void",
    "volatile",
    "while",
];

const GO_KEYWORDS: &[&str] = &[
    "break",
    "case",
    "chan",
    "const",
    "continue",
    "default",
    "defer",
    "else",
    "fallthrough",
    "for",
    "func",
    "go",
    "goto",
    "if",
    "import",
    "interface",
    "map",
    "package",
    "range",
    "return",
    "select",
    "struct",
    "switch",
    "type",
    "var",
    "true",
    "false",
    "nil",
    "iota",
];

const JAVA_KEYWORDS: &[&str] = &[
    "abstract",
    "assert",
    "boolean",
    "break",
    "byte",
    "case",
    "catch",
    "char",
    "class",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extends",
    "final",
    "finally",
    "float",
    "for",
    "goto",
    "if",
    "implements",
    "import",
    "instanceof",
    "int",
    "interface",
    "long",
    "native",
    "new",
    "package",
    "private",
    "protected",
    "public",
    "return",
    "short",
    "static",
    "strictfp",
    "super",
    "switch",
    "synchronized",
    "this",
    "throw",
    "throws",
    "transient",
    "try",
    "void",
    "volatile",
    "while",
    "true",
    "false",
    "null",
];

const SCRIPT_KEYWORDS: &[&str] = &[
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "enum",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "from",
    "function",
    "if",
    "implements",
    "import",
    "in",
    "instanceof",
    "interface",
    "let",
    "new",
    "null",
    "of",
    "private",
    "protected",
    "public",
    "return",
    "static",
    "super",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "type",
    "typeof",
    "undefined",
    "var",
    "void",
    "while",
    "with",
    "yield",
    "as",
    "namespace",
    "readonly",
    "declare",
    "abstract",
];

const SWIFT_KEYWORDS: &[&str] = &[
    "associatedtype",
    "class",
    "deinit",
    "enum",
    "extension",
    "fileprivate",
    "func",
    "import",
    "init",
    "inout",
    "internal",
    "let",
    "open",
    "operator",
    "private",
    "protocol",
    "public",
    "rethrows",
    "static",
    "struct",
    "subscript",
    "typealias",
    "var",
    "break",
    "case",
    "continue",
    "default",
    "defer",
    "do",
    "else",
    "fallthrough",
    "for",
    "guard",
    "if",
    "in",
    "repeat",
    "return",
    "switch",
    "where",
    "while",
    "as",
    "Any",
    "catch",
    "false",
    "is",
    "nil",
    "self",
    "Self",
    "super",
    "throw",
    "throws",
    "true",
    "try",
];

const PYTHON_KEYWORDS: &[&str] = &[
    "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif",
    "else", "except", "False", "finally", "for", "from", "global", "if", "import", "in", "is",
    "lambda", "None", "nonlocal", "not", "or", "pass", "raise", "return", "True", "try", "while",
    "with", "yield", "self",
];

const BASH_KEYWORDS: &[&str] = &[
    "if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case", "esac",
    "function", "return", "in", "select", "time", "local", "export", "readonly", "declare",
    "break", "continue", "exit", "true", "false",
];

const SQL_KEYWORDS: &[&str] = &[
    "select",
    "from",
    "where",
    "insert",
    "into",
    "values",
    "update",
    "set",
    "delete",
    "create",
    "table",
    "alter",
    "drop",
    "index",
    "view",
    "join",
    "inner",
    "left",
    "right",
    "outer",
    "on",
    "group",
    "by",
    "order",
    "having",
    "limit",
    "offset",
    "union",
    "all",
    "distinct",
    "as",
    "and",
    "or",
    "not",
    "null",
    "is",
    "in",
    "like",
    "between",
    "exists",
    "case",
    "when",
    "then",
    "else",
    "end",
    "primary",
    "key",
    "foreign",
    "references",
    "default",
    "unique",
    "check",
    "constraint",
    "begin",
    "commit",
    "rollback",
    "transaction",
];

const JSON_KEYWORDS: &[&str] = &["true", "false", "null"];
const YAML_KEYWORDS: &[&str] = &["true", "false", "null", "yes", "no", "on", "off"];
const TOML_KEYWORDS: &[&str] = &["true", "false"];

/// Grammars by the aliases a fence's language word or a write's extension spells them with.
///
/// A word neither list names resolves to nothing, which is exactly as safe to draw as one that
/// does: [`spans`] falls back to the caller's own style either way.
const GRAMMARS: &[(&[&str], Grammar)] = &[
    (
        &["rust", "rs"],
        Grammar {
            line_comment: Some("//"),
            quotes: RUST_QUOTES,
            keywords: RUST_KEYWORDS,
            case_insensitive: false,
        },
    ),
    (
        &["c", "h"],
        Grammar {
            line_comment: Some("//"),
            quotes: QUOTES_CODE,
            keywords: C_KEYWORDS,
            case_insensitive: false,
        },
    ),
    (
        &["cpp", "c++", "cc", "cxx", "hpp", "hh"],
        Grammar {
            line_comment: Some("//"),
            quotes: QUOTES_CODE,
            keywords: C_KEYWORDS,
            case_insensitive: false,
        },
    ),
    (
        &["go", "golang"],
        Grammar {
            line_comment: Some("//"),
            quotes: QUOTES_CODE,
            keywords: GO_KEYWORDS,
            case_insensitive: false,
        },
    ),
    (
        &["java"],
        Grammar {
            line_comment: Some("//"),
            quotes: QUOTES_CODE,
            keywords: JAVA_KEYWORDS,
            case_insensitive: false,
        },
    ),
    (
        &["javascript", "js", "jsx", "mjs", "cjs"],
        Grammar {
            line_comment: Some("//"),
            quotes: QUOTES_CODE,
            keywords: SCRIPT_KEYWORDS,
            case_insensitive: false,
        },
    ),
    (
        &["typescript", "ts", "tsx", "mts", "cts"],
        Grammar {
            line_comment: Some("//"),
            quotes: QUOTES_CODE,
            keywords: SCRIPT_KEYWORDS,
            case_insensitive: false,
        },
    ),
    (
        &["swift"],
        Grammar {
            line_comment: Some("//"),
            quotes: QUOTES_CODE,
            keywords: SWIFT_KEYWORDS,
            case_insensitive: false,
        },
    ),
    (
        &["python", "py"],
        Grammar {
            line_comment: Some("#"),
            quotes: QUOTES_CODE,
            keywords: PYTHON_KEYWORDS,
            case_insensitive: false,
        },
    ),
    (
        &["bash", "sh", "shell", "zsh"],
        Grammar {
            line_comment: Some("#"),
            quotes: QUOTES_CODE,
            keywords: BASH_KEYWORDS,
            case_insensitive: false,
        },
    ),
    (
        &["sql"],
        Grammar {
            line_comment: Some("--"),
            quotes: QUOTES_CODE,
            keywords: SQL_KEYWORDS,
            case_insensitive: true,
        },
    ),
    (
        &["json", "jsonc"],
        Grammar {
            line_comment: None,
            quotes: b"\"",
            keywords: JSON_KEYWORDS,
            case_insensitive: false,
        },
    ),
    (
        &["yaml", "yml"],
        Grammar {
            line_comment: Some("#"),
            quotes: QUOTES_CODE,
            keywords: YAML_KEYWORDS,
            case_insensitive: false,
        },
    ),
    (
        &["toml"],
        Grammar {
            line_comment: Some("#"),
            quotes: QUOTES_CODE,
            keywords: TOML_KEYWORDS,
            case_insensitive: false,
        },
    ),
];

/// The grammar a fence's language word or a write's extension names, case-insensitively, or
/// `None` where nothing in [`GRAMMARS`] answers to it.
fn grammar_for(word: &str) -> Option<&'static Grammar> {
    if word.is_empty() {
        return None;
    }
    GRAMMARS
        .iter()
        .find(|(names, _)| names.iter().any(|name| name.eq_ignore_ascii_case(word)))
        .map(|(_, grammar)| grammar)
}

/// The word after a fence's backticks or tildes, up to the first character that is not a letter,
/// a digit, or one of `+ # -`, so `rust,ignore` and `js {1,3}` still name their language and a
/// title or an attribute after a space does not run into the lookup.
#[expect(
    clippy::string_slice,
    reason = "end is a char index from find or the string's own length, never mid-character"
)]
fn fence_word(info: &str) -> &str {
    let trimmed = info.trim_start();
    let end = trimmed
        .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '+' | '#' | '-')))
        .unwrap_or(trimmed.len());
    &trimmed[..end]
}

/// The spans of one line of a fenced block, tokenized by the word after its fence.
///
/// Falls back to one span in `base`, unstyled by this module, where the word names no grammar
/// here, which is VIEW-38's established look for a block with no recognised language and is
/// unchanged by this function for that case.
pub fn fenced(info: &str, line: &str, base: Style) -> Vec<Span<'static>> {
    tokenize(line, grammar_for(fence_word(info)), base)
}

/// The spans of one line of a write's hunk, tokenized by the write's file extension.
pub fn by_extension(extension: &str, line: &str, base: Style) -> Vec<Span<'static>> {
    tokenize(line, grammar_for(extension), base)
}

fn tokenize(text: &str, grammar: Option<&Grammar>, base: Style) -> Vec<Span<'static>> {
    match grammar {
        Some(grammar) if !off() && text.len() <= MAX_TOKENIZED_BYTES => scan(text, grammar, base),
        _ => vec![Span::styled(text.to_string(), base)],
    }
}

/// One pass over `text`, byte at a time, dispatching on the next unclaimed byte: the start of a
/// comment marker, an opening quote, a digit, or the start of an identifier. Anything else,
/// including a multi-byte character, joins the plain run being built and is advanced over by its
/// own width, so a line is never sliced through one. Every span pushed is an exact slice of
/// `text`: nothing here can turn one character into another or drop one.
#[expect(
    clippy::string_slice,
    reason = "every index this function slices by is one it has just advanced to a char boundary"
)]
fn scan(text: &str, grammar: &Grammar, base: Style) -> Vec<Span<'static>> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut plain_from = 0usize;
    let mut at = 0usize;

    while at < bytes.len() {
        if let Some(marker) = grammar.line_comment
            && text[at..].starts_with(marker)
        {
            flush(text, plain_from, at, base, &mut out);
            out.push(Span::styled(
                text[at..].to_string(),
                base.fg(theme::syntax_comment()),
            ));
            return out;
        }

        let byte = bytes[at];
        if byte == b'\'' && !grammar.quotes.contains(&byte) {
            at = char_literal_end(bytes, at).unwrap_or(at + 1);
            continue;
        }

        if grammar.quotes.contains(&byte) {
            flush(text, plain_from, at, base, &mut out);
            let end = string_end(bytes, at, byte);
            out.push(Span::styled(
                text[at..end].to_string(),
                base.fg(theme::syntax_string()),
            ));
            at = end;
            plain_from = end;
            continue;
        }

        if byte.is_ascii_digit() {
            flush(text, plain_from, at, base, &mut out);
            let end = number_end(bytes, at);
            out.push(Span::styled(
                text[at..end].to_string(),
                base.fg(theme::syntax_number()),
            ));
            at = end;
            plain_from = end;
            continue;
        }

        if byte.is_ascii_alphabetic() || byte == b'_' {
            let end = word_end(bytes, at);
            let word = &text[at..end];
            let is_keyword = if grammar.case_insensitive {
                grammar
                    .keywords
                    .iter()
                    .any(|keyword| keyword.eq_ignore_ascii_case(word))
            } else {
                grammar.keywords.contains(&word)
            };
            if is_keyword {
                flush(text, plain_from, at, base, &mut out);
                out.push(Span::styled(
                    word.to_string(),
                    base.fg(theme::syntax_keyword()),
                ));
                plain_from = end;
            }
            at = end;
            continue;
        }

        at += text[at..].chars().next().map_or(1, char::len_utf8);
    }

    flush(text, plain_from, bytes.len(), base, &mut out);
    out
}

/// Where a character literal opening with the `'` at `start` ends, if one closes there: the byte
/// after its closing `'`, for a single character or a single backslash escape between the two
/// quotes, so `'"'` and `'\''` both end past their closing `'` rather than leaving the `"` or the
/// escaped `'` for a later scan to misread. Returns `None` where no closing `'` follows a single
/// character or escape that near, which is a lifetime such as `'a` or `'static` rather than a
/// character literal, and is left for the caller to draw as plain text one byte at a time.
fn char_literal_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut at = start + 1;
    if at >= bytes.len() {
        return None;
    }
    at += if bytes[at] == b'\\' {
        if at + 1 >= bytes.len() {
            return None;
        }
        2
    } else {
        utf8_width(bytes[at])
    };
    (bytes.get(at) == Some(&b'\'')).then_some(at + 1)
}

/// How many bytes the UTF-8 character starting with `byte` occupies, from its leading byte alone.
fn utf8_width(byte: u8) -> usize {
    if byte & 0x80 == 0 {
        1
    } else if byte & 0xE0 == 0xC0 {
        2
    } else if byte & 0xF0 == 0xE0 {
        3
    } else if byte & 0xF8 == 0xF0 {
        4
    } else {
        1
    }
}

/// Where a string opened by the quote at `start` ends: the byte after its closing quote, or the
/// end of the line where none closes it. A backslash protects the byte after it from closing the
/// string, including a second backslash, so a run of them cannot be mistaken for alternating
/// escape and quote.
fn string_end(bytes: &[u8], start: usize, quote: u8) -> usize {
    let mut at = start + 1;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' if at + 1 < bytes.len() => at += 2,
            byte if byte == quote => return at + 1,
            _ => at += 1,
        }
    }
    at
}

/// Where a number starting at `start` ends: a run of ASCII letters, digits, underscores and dots,
/// which covers a decimal, a hex or binary literal, a suffix such as `u32`, and digit grouping,
/// without claiming to parse any of them correctly.
fn number_end(bytes: &[u8], start: usize) -> usize {
    let mut at = start + 1;
    while at < bytes.len()
        && (bytes[at].is_ascii_alphanumeric() || matches!(bytes[at], b'_' | b'.'))
    {
        at += 1;
    }
    at
}

/// Where an identifier starting at `start` ends: a run of ASCII letters, digits and underscores.
fn word_end(bytes: &[u8], start: usize) -> usize {
    let mut at = start + 1;
    while at < bytes.len() && (bytes[at].is_ascii_alphanumeric() || bytes[at] == b'_') {
        at += 1;
    }
    at
}

#[expect(
    clippy::string_slice,
    reason = "from and to are char boundaries scan already advanced to before calling this"
)]
fn flush(text: &str, from: usize, to: usize, base: Style, out: &mut Vec<Span<'static>>) {
    if to > from {
        out.push(Span::styled(text[from..to].to_string(), base));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Color;

    fn drawn(spans: &[Span<'static>]) -> String {
        spans.iter().map(|span| span.content.as_ref()).collect()
    }

    fn base() -> Style {
        Style::default().fg(Color::Blue)
    }

    /// An unrecognised language word draws the whole line in the caller's style, as a block with
    /// no language did before this module existed, which is what a wrong implementation drawing
    /// nothing, or crashing on a word it does not know, would fail.
    #[test]
    fn an_unknown_language_draws_the_whole_line_plain() {
        let spans = fenced("not-a-real-language", "let x = 1;", base());
        assert_eq!(spans.len(), 1);
        assert_eq!(drawn(&spans), "let x = 1;");
        assert_eq!(spans[0].style, base());
    }

    /// A keyword, a string and a number each take their own ink inside a recognised language, and
    /// everything else keeps the caller's style, which is what a wrong implementation that
    /// colours the whole line one colour, or colours nothing, would fail.
    #[test]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn a_known_language_colours_its_keyword_string_and_number() {
        let _held = theme::exclusive();
        let spans = fenced("rust", "let x = \"hi\" + 2;", base());
        assert_eq!(drawn(&spans), "let x = \"hi\" + 2;");

        let of = |text: &str| -> Style {
            spans
                .iter()
                .find(|span| span.content == text)
                .unwrap_or_else(|| panic!("no span reading {text:?} in {spans:?}"))
                .style
        };
        assert_eq!(of("let").fg, Some(theme::syntax_keyword()));
        assert_eq!(of("\"hi\"").fg, Some(theme::syntax_string()));
        assert_eq!(of("2").fg, Some(theme::syntax_number()));
        assert_eq!(
            of(" x = ").fg,
            Some(Color::Blue),
            "plain text kept the base style"
        );
    }

    /// Case folding is SQL's alone: Java's `Boolean` is its boxed type and not the `boolean`
    /// keyword, so it has to stay in the caller's own style the way an unrecognised word does.
    /// Rejects an implementation that folds every grammar's case the way SQL's needs to.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_capitalised_type_name_stays_plain_outside_sql() {
        let _held = theme::exclusive();
        let spans = fenced("java", "Boolean b = true;", base());
        assert_eq!(
            spans
                .iter()
                .find(|span| span.content.contains("Boolean"))
                .expect("a span reading Boolean")
                .style
                .fg,
            Some(Color::Blue),
            "Boolean was coloured as the boolean keyword"
        );
        assert_eq!(
            spans
                .iter()
                .find(|span| span.content == "true")
                .expect("a span reading true")
                .style
                .fg,
            Some(theme::syntax_keyword()),
            "a lowercase keyword still took the keyword ink"
        );
    }

    /// SQL alone folds a keyword's case, since a query's author is free to write one in whatever
    /// case they chose.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn sql_keywords_are_recognised_whatever_case_they_are_written_in() {
        let _held = theme::exclusive();
        let spans = fenced("sql", "SELECT * FROM t", base());
        assert_eq!(
            spans
                .iter()
                .find(|span| span.content == "SELECT")
                .expect("a span reading SELECT")
                .style
                .fg,
            Some(theme::syntax_keyword())
        );
    }

    /// A lifetime reads as itself and not as an unterminated string, since Rust's `'` is also how
    /// a character literal opens: `'a` in a generic parameter or a reference never closes the way
    /// a character does. Rejects an implementation that treats every `'` as a quote and reads the
    /// rest of the line, or the rest of the block, as a string.
    #[test]
    fn a_lifetime_is_not_read_as_an_unterminated_string() {
        let _held = theme::exclusive();
        let line = "fn f<'a>(x: &'a str) -> &'static str {}";
        let spans = fenced("rust", line, base());
        assert_eq!(drawn(&spans), line);
        assert!(
            !spans
                .iter()
                .any(|span| span.style.fg == Some(theme::syntax_string())),
            "a lifetime was coloured as a string: {spans:?}"
        );
    }

    /// A character literal holding a `"`, bare or escaped, is read as one token and never opens a
    /// real string: `'"'` has only one `"` in the whole line, so a scan that read it as an opening
    /// quote would run to the end of the line looking for a second one. `'\"'` hides that same `"`
    /// behind a backslash, so a scan that consumes a character literal without an escape branch, or
    /// one with no character literal handling at all, still reaches the `"` and makes the same
    /// mistake. Rejects an implementation that drops `'` from Rust's quotes without also telling a
    /// character literal from a lifetime.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_character_literal_holding_a_quote_is_not_read_as_an_unterminated_string() {
        let _held = theme::exclusive();
        for line in [
            "if c == '\"' { push(x) } // trailing",
            "if c == '\\\"' { push(x) } // trailing",
        ] {
            let spans = fenced("rust", line, base());
            assert_eq!(drawn(&spans), line);
            assert!(
                !spans
                    .iter()
                    .any(|span| span.style.fg == Some(theme::syntax_string())),
                "a character literal was coloured as a string: {spans:?}"
            );
            let comment = spans.last().expect("a span");
            assert_eq!(comment.content, "// trailing");
            assert_eq!(comment.style.fg, Some(theme::syntax_comment()));
        }
    }

    /// Whatever the spans draw concatenates back to exactly the text handed in, for a block and
    /// for an extension, which is the whole of the claim that colouring never changes a
    /// character. Rejects an implementation that trims, escapes or reorders a token.
    #[test]
    fn tokenizing_never_changes_the_bytes_drawn() {
        let _held = theme::exclusive();
        for (language, line) in [
            ("rust", "let s = \"a\\\"b\" + 0x1F_u8; // a comment"),
            ("python", "if x == 'y': pass  # done"),
            ("sql", "SELECT * FROM t WHERE a = 'x' -- note"),
            ("json", "{\"a\": true, \"b\": 12}"),
        ] {
            assert_eq!(drawn(&fenced(language, line, base())), line, "{language}");
            assert_eq!(
                drawn(&by_extension(language, line, base())),
                line,
                "{language}"
            );
        }
    }

    /// A comment runs to the end of the line and takes its own ink, and nothing after it is
    /// rescanned as code.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_line_comment_runs_to_the_end_of_the_line() {
        let _held = theme::exclusive();
        let spans = fenced("python", "x = 1  # let not a keyword here", base());
        let last = spans.last().expect("a span");
        assert_eq!(last.content, "# let not a keyword here");
        assert_eq!(last.style.fg, Some(theme::syntax_comment()));
    }

    /// An unterminated string runs to the end of the line rather than hanging or reading past it,
    /// and a lone trailing backslash inside one does not step past the end of the text.
    #[test]
    fn an_unterminated_string_stops_at_the_end_of_the_line() {
        let _held = theme::exclusive();
        let spans = fenced("rust", "let s = \"never closes", base());
        assert_eq!(drawn(&spans), "let s = \"never closes");
        let spans = fenced("rust", "let s = \"trailing\\", base());
        assert_eq!(drawn(&spans), "let s = \"trailing\\");
    }

    /// Multi-byte characters inside a plain run, a string and after a keyword are carried whole:
    /// rejects an implementation that slices by byte offset through one.
    #[test]
    fn multibyte_characters_are_not_sliced_through() {
        let _held = theme::exclusive();
        let spans = fenced("rust", "let héllo = \"日本語\"; // 說明", base());
        assert_eq!(drawn(&spans), "let héllo = \"日本語\"; // 說明");
    }

    /// A line past the bound draws unstyled rather than being scanned, so one adversarial line
    /// cannot raise the cost of a frame. Rejects an implementation with no bound at all.
    #[test]
    fn a_line_past_the_bound_draws_unstyled() {
        let _held = theme::exclusive();
        let short = format!("let x = {};", "1".repeat(MAX_TOKENIZED_BYTES));
        assert!(short.len() > MAX_TOKENIZED_BYTES);
        let spans = fenced("rust", &short, base());
        assert_eq!(spans.len(), 1, "a line past the bound was still scanned");
        assert_eq!(spans[0].style, base());
    }

    /// A long adversarial line, well inside the bound, scans in time linear in its length rather
    /// than quadratic: a line of many short alternating strings is the shape that would blow up
    /// an implementation that rescans from the front of the line for every quote.
    #[test]
    fn a_long_line_of_alternating_tokens_scans_quickly() {
        let _held = theme::exclusive();
        let line = "\"a\" 1 keyword ".repeat(200);
        let started = std::time::Instant::now();
        let spans = fenced("rust", &line, base());
        assert_eq!(drawn(&spans), line);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "took {:?}",
            started.elapsed()
        );
    }

    /// The extension a write's path is read by resolves through the same table a fence's
    /// language word does, case-insensitively, and an unrecognised one draws plain.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn an_extension_resolves_case_insensitively_and_an_unknown_one_is_plain() {
        let _held = theme::exclusive();
        let spans = by_extension("RS", "let x = 1;", base());
        assert_eq!(
            spans
                .iter()
                .find(|span| span.content == "let")
                .expect("a keyword span")
                .style
                .fg,
            Some(theme::syntax_keyword())
        );
        let spans = by_extension("bin", "let x = 1;", base());
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].style, base());
    }

    /// `NO_SYNTAX_HIGHLIGHT` is read the way `NO_COLOR` and `NO_MOTION` are: by presence, and not
    /// by its value, so `NO_SYNTAX_HIGHLIGHT=0` is still somebody who set it.
    #[test]
    fn off_is_read_by_presence_and_not_by_value() {
        assert!(crate::asked_for(Some(std::ffi::OsStr::new("1"))));
        assert!(crate::asked_for(Some(std::ffi::OsStr::new("0"))));
        assert!(!crate::asked_for(Some(std::ffi::OsStr::new(""))));
        assert!(!crate::asked_for(None));
    }

    /// Turning token colour off leaves every span in the caller's own style, including a word the
    /// grammar would otherwise colour: rejects an implementation that still emits a syntax-coloured
    /// span once the switch is on, which is exactly the distinction `NO_COLOR` relies on nothing
    /// here having to know about it.
    #[test]
    fn the_off_switch_leaves_every_span_in_the_callers_style() {
        let _held = theme::exclusive();
        OFF.store(true, Ordering::Relaxed);
        let spans = fenced("rust", "let x = \"hi\";", base());
        OFF.store(false, Ordering::Relaxed);

        assert_eq!(spans.len(), 1, "a span was still coloured: {spans:?}");
        assert_eq!(drawn(&spans), "let x = \"hi\";");
        assert_eq!(spans[0].style, base());
    }

    /// The variable that makes a run of this test binary the child of
    /// `the_live_path_reads_no_syntax_highlight_from_the_environment_by_presence`. Its value says
    /// whether the child was started with `NO_SYNTAX_HIGHLIGHT` set.
    #[cfg(unix)]
    const LIVE_CHILD: &str = "BRAVEBOT_TEST_NO_SYNTAX_HIGHLIGHT_LIVE_CHILD";

    /// The functions the running program calls, in a process whose environment has
    /// `NO_SYNTAX_HIGHLIGHT` set or does not: `sense` stores the answer, and `fenced` and
    /// `by_extension` read it through [`off`].
    ///
    /// The static those read is one per process and every test in this binary shares it, and the
    /// crate forbids the unsafe code that setting a variable in process takes. The test therefore
    /// starts this binary again with the variable set on that command alone, and the child makes
    /// the assertions. A child with the variable unset or empty is the control: the same
    /// assertions have to say a line is tokenized. A wrong variable name, `NO_SYNTAX_HIGHLIGHT=0`
    /// read as a switch that is off, or an answer that never reaches `fenced` or `by_extension`,
    /// passes every test that hands the flag to [`tokenize`] as an argument and fails here.
    #[cfg(unix)]
    #[test]
    fn the_live_path_reads_no_syntax_highlight_from_the_environment_by_presence() {
        const THIS: &str = "syntax::tests::the_live_path_reads_no_syntax_highlight_from_the_environment_by_presence";
        const CHECKED: &str = "live path checked:";

        if let Ok(expectation) = std::env::var(LIVE_CHILD) {
            let asked = expectation == "asked";
            sense();
            assert_eq!(off(), asked, "off() after sense()");

            let fenced_spans = fenced("rust", "let x = 1;", base());
            let by_extension_spans = by_extension("rs", "let x = 1;", base());
            match asked {
                true => {
                    assert_eq!(fenced_spans.len(), 1, "a fenced line was still tokenized");
                    assert_eq!(fenced_spans[0].style, base());
                    assert_eq!(
                        by_extension_spans.len(),
                        1,
                        "an extension line was still tokenized"
                    );
                    assert_eq!(by_extension_spans[0].style, base());
                }
                false => {
                    assert!(
                        fenced_spans
                            .iter()
                            .any(|span| span.style.fg == Some(theme::syntax_keyword())),
                        "a fenced line was not tokenized: {fenced_spans:?}"
                    );
                    assert!(
                        by_extension_spans
                            .iter()
                            .any(|span| span.style.fg == Some(theme::syntax_keyword())),
                        "an extension line was not tokenized: {by_extension_spans:?}"
                    );
                }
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
                .env_remove("NO_SYNTAX_HIGHLIGHT");
            if let Some(value) = value {
                command.env("NO_SYNTAX_HIGHLIGHT", value);
            }
            let what = format!("the child run with NO_SYNTAX_HIGHLIGHT {value:?}");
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
}
