//! The names an OpenShell provider may have.
//!
//! A declaration's providers are read on every platform ([SERVERS-31]), and the `openshell` backend
//! that passes them to `openshell sandbox create --provider` is built on Unix only. Both ask this
//! one rule, so what a declaration accepts and what a start passes cannot differ.
//!
//! [SERVERS-31]: ../../../docs/specs/mcp-servers.md

/// The longest name a provider may have.
pub const MAX_PROVIDER_NAME: usize = 63;

/// Whether `name` may name a provider: 1 to [`MAX_PROVIDER_NAME`] lower-case ASCII letters, digits
/// and `-`, starting with a letter, so nothing a command line could read as a flag.
pub fn is_provider_name(name: &str) -> bool {
    name.len() <= MAX_PROVIDER_NAME
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SERVERS-31: a provider name is lower-case letters, digits and `-`, starts with a letter and
    /// is at most [`MAX_PROVIDER_NAME`] long, so it never reads as a flag on OpenShell's command
    /// line. The regressions it rejects are an upper-case, leading-digit, leading-dash, spaced,
    /// underscored, non-ASCII, empty or overlong name being accepted, and the longest one refused.
    #[test]
    fn a_provider_name_is_short_lower_case_ascii_starting_with_a_letter() {
        let longest = format!("a{}", "b".repeat(MAX_PROVIDER_NAME - 1));
        assert!(is_provider_name(&longest));
        assert!(is_provider_name("gh-2"));
        for name in [
            "",
            "My-github",
            "1github",
            "-github",
            "git_hub",
            "git hub",
            "gïthub",
            &format!("{longest}c"),
        ] {
            assert!(!is_provider_name(name), "{name:?}");
        }
    }
}
