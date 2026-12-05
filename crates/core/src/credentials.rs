//! Finding a credential in text, and describing it without repeating it.
//!
//! Two layers run over the text, in the order a reader would try them. The first recognises the
//! providers whose keys have a shape: a fixed prefix, a length, and an alphabet, which together
//! say what a value is rather than guessing. The second reads an assignment whose *name* says the
//! value is a secret, and asks whether the value is rare enough to be one, which is how a
//! generated framework key is caught when no provider stamped a prefix on it.
//!
//! Both run here in the process. Nothing is sent anywhere to be classified and no value is tried
//! against the service that issued it: asking a hosted model whether bytes are a credential
//! discloses the credential to that model, and exercising a key is a use of it.
//!
//! # What a finding is allowed to hold
//!
//! The kind, where it is, a fingerprint salted per run, and a preview with every character
//! masked. Never the value, and never a piece of one. A finding that quoted what it found would
//! be a second copy of the credential, written by the thing that was checking for copies, and a
//! collection of them is a map of every secret in the tree.
//!
//! **The preview is a description rather than a sample.** The familiar form, a few characters of
//! each end with stars in the middle, is a prefix and a suffix of the value, which is most of what
//! an attacker needs to recognise one they already hold and a fair start on guessing the rest. An
//! interior sample is no better: it is still the value, in pieces. What is left that still tells
//! one finding from another is how long the value is and which classes of character are in it.
//!
//! # What it cannot do
//!
//! It finds what a layer recognises. A credential in a format nobody has written a rule for is
//! not found, and a clean result means nothing was matched rather than that nothing is there.

use std::hash::{BuildHasher, Hasher};
use std::sync::OnceLock;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// What a layer recognised, which is as much as is ever said about a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// An AWS access key id, by its prefix and its fixed length.
    AwsAccessKey,
    /// A GitHub token, personal, installation or refresh.
    GitHubToken,
    /// A Slack token of any of its five audiences.
    SlackToken,
    /// A Google API key, by its prefix and its fixed length.
    GoogleApiKey,
    /// A live Stripe key, secret or restricted.
    StripeKey,
    /// An Anthropic API key.
    AnthropicKey,
    /// An OpenAI API key, in the project, service account, admin or older form.
    OpenAiKey,
    /// The body of a private key in PEM armour.
    PrivateKey,
    /// The password in a connection string, which the URL's own syntax says is one.
    UrlPassword,
    /// A value assigned to a name that says it is a secret, rare enough to be one.
    Assigned,
    /// A rare value standing as the whole of a file, with nothing beside it saying what it is.
    Standalone,
}

impl Kind {
    /// What this kind is called in a line a person reads.
    fn describe(self) -> &'static str {
        match self {
            Kind::AwsAccessKey => "an AWS access key id",
            Kind::GitHubToken => "a GitHub token",
            Kind::SlackToken => "a Slack token",
            Kind::GoogleApiKey => "a Google API key",
            Kind::StripeKey => "a live Stripe key",
            Kind::AnthropicKey => "an Anthropic API key",
            Kind::OpenAiKey => "an OpenAI API key",
            Kind::PrivateKey => "a private key",
            Kind::UrlPassword => "a password in a connection string",
            Kind::Assigned => "a secret assigned by name",
            Kind::Standalone => "a secret standing as a file's whole contents",
        }
    }

    /// Whether the value said what it was, or whether a layer inferred it.
    ///
    /// A shape is a provider's own prefix over its own alphabet at its own length, and a URL names
    /// its password field in its syntax: those values declare themselves, and a match is not a
    /// judgement anybody needs to review. [`Kind::Assigned`] is the other thing, a name that
    /// sounds like a secret beside a value that looks rare, and it is right often enough to be
    /// worth running and wrong often enough that refusing on it alone would refuse a k8s manifest,
    /// a local development password and a test fixture, none of which anybody should have to argue
    /// with a scanner about.
    ///
    /// [`Kind::Standalone`] is inferred for the same reason and reads as weaker still: nothing on
    /// the line says the value is a secret, only that the file holds one value and nothing else.
    /// A commit id, an identifier and a digest are written that way too, and a turn refused
    /// outright for one of those would have no way to say otherwise.
    ///
    /// The distinction exists because the two deserve different answers, not because one matters
    /// less: see [`Scanned::refused`] and [`Scanned::to_approve`].
    pub fn is_declared(self) -> bool {
        !matches!(self, Kind::Assigned | Kind::Standalone)
    }
}

/// One credential, recorded so that the record is not itself a credential.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// Which layer recognised it, and as what.
    pub kind: Kind,
    /// The file it is in, as the person watching sees the path written.
    pub path: String,
    /// The line it is on, counted from one.
    pub line: usize,
    /// The same value twice gives the same fingerprint, and no value gives the value back.
    ///
    /// Salted per run, so it identifies a value within a run and says nothing outside one.
    pub fingerprint: String,
    /// How long the value is and what it is made of. Every character is masked.
    pub preview: String,
}

impl Finding {
    /// The sentence a person is shown, which holds nothing of the value.
    pub fn describe(&self) -> String {
        format!(
            "{} at {}:{} ({}, {})",
            self.kind.describe(),
            self.path,
            self.line,
            self.preview,
            self.fingerprint
        )
    }
}

/// What a scan of a change found, split by who put it there.
///
/// Two lists rather than a flag on each finding: they are answered differently, and a caller that
/// had to filter one list would be a caller that could forget to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scanned {
    /// Values this change would add, which nothing in the file held before it.
    pub authored: Vec<Finding>,
    /// Values the file already held at this path, which the change carries along.
    pub carried: Vec<Finding>,
    /// Whether what the write would leave is one value and nothing else.
    ///
    /// The shape creating a credential takes, because there the file *is* the secret rather than
    /// a document mentioning one. It decides what a turn is told rather than what is found: a
    /// file holding only a key has nowhere for a reference to go, so telling a planner to write
    /// one into it is advice that cannot be followed.
    ///
    /// Read off the body rather than off the findings, so it is the same answer whichever layer
    /// named the value.
    pub only_the_value: bool,
}

impl Scanned {
    /// The findings a write is refused for outright, with nobody asked.
    ///
    /// A value that declared itself: a provider's prefix over its own alphabet, or a password in
    /// the field a URL reserves for one. There is no judgement to put to anybody, and a prompt
    /// that can be answered "write it anyway" is a prompt a turn will eventually get past.
    pub fn refused(&self) -> Vec<&Finding> {
        self.authored
            .iter()
            .filter(|finding| finding.kind.is_declared())
            .collect()
    }

    /// The findings a person decides about, shown on the diff they are already approving.
    ///
    /// A guess from a name and an entropy score. Refusing on one of these alone stops a turn
    /// writing a Kubernetes manifest, a local development password or a test fixture, with no way
    /// to say otherwise; see [`Kind::is_declared`]. The person is standing in the write-approval
    /// path anyway, and this is a judgement rather than a rule, so it goes to them.
    pub fn to_approve(&self) -> Vec<&Finding> {
        self.authored
            .iter()
            .filter(|finding| !finding.kind.is_declared())
            .collect()
    }

    /// Every finding the scan made, whoever put the value in the file.
    ///
    /// The two lists above answer "who is asked, and what is refused", which is a question about
    /// the write. This one answers "what is in this file", which is a question about the tree, and
    /// a record of findings holds all of them: what was refused, what was approved and what the
    /// person declined are equally things they may want to read again afterwards.
    pub fn all(&self) -> Vec<&Finding> {
        self.authored.iter().chain(self.carried.iter()).collect()
    }
}

/// The salt every fingerprint in this run is taken under.
///
/// Drawn once per process and kept nowhere, so a fingerprint means something while the run lasts
/// and nothing afterwards. A salt that persisted would let two runs be compared, which is what an
/// allowlist of accepted findings needs and is a thing to build with the store that holds one:
/// until then, a value that outlives the process is a value somebody has to keep somewhere.
pub fn run_salt() -> u64 {
    static SALT: OnceLock<u64> = OnceLock::new();
    *SALT.get_or_init(|| {
        std::collections::hash_map::RandomState::new().hash_one("bravebot credential fingerprint")
    })
}

/// A value's fingerprint under a salt: equal for equal values, and not reversible to one.
///
/// The salt goes in first and the length after it, so a fingerprint is bound to this run and two
/// different values cannot be run together into a third that matches one of them.
fn fingerprint(salt: u64, value: &str) -> String {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    hasher.write_u64(salt);
    hasher.write_usize(value.len());
    hasher.write(value.as_bytes());
    format!("{:016x}", hasher.finish())
}

/// How long the value is and which classes of character it holds, and nothing else.
///
/// Not a prefix, not a suffix, and not an interior sample: see the note at the top of this file
/// about why each of those is the value rather than a description of it.
fn mask(value: &str) -> String {
    let mut classes: Vec<&str> = Vec::new();
    if value.chars().any(|c| c.is_ascii_uppercase()) {
        classes.push("upper case");
    }
    if value.chars().any(|c| c.is_ascii_lowercase()) {
        classes.push("lower case");
    }
    if value.chars().any(|c| c.is_ascii_digit()) {
        classes.push("digits");
    }
    if value.chars().any(|c| !c.is_ascii_alphanumeric()) {
        classes.push("punctuation");
    }
    let count = value.chars().count();
    match classes.is_empty() {
        true => format!("{count} characters"),
        false => format!("{count} characters of {}", classes.join(", ")),
    }
}

/// Everything the layers recognise in one file's text.
///
/// The path is carried through rather than looked at: it is where the finding is, and no layer
/// decides anything from it. Lines are numbered from one, as an editor numbers them.
///
/// The salt is the caller's, so that two texts compared against each other are fingerprinted
/// alike. [`run_salt`] is the one every scan in a run takes.
pub fn scan(path: &str, text: &str, salt: u64) -> Vec<Finding> {
    let lines: Vec<&str> = text.lines().collect();
    let standing = standing_alone(&lines);
    let mut found = Vec::new();

    for (index, line) in lines.iter().enumerate() {
        // Gathered as values and reduced before any of them is fingerprinted. One value is one
        // finding, and two layers reading the same key can spell it differently: a shape cuts at
        // its alphabet where an assignment keeps whatever punctuation the format left on the end.
        // Comparing fingerprints would call those two different credentials and report both.
        let mut on_this_line: Vec<(Kind, String)> = shaped(line);
        on_this_line.extend(url_password(line).map(|value| (Kind::UrlPassword, value)));
        // A credential written in a form that authenticates in its place (CRED-11): the same
        // two declared layers read what the line decodes to, so a finding is of the credential
        // and fingerprints as the plain value does.
        for decoded in decoded_forms(line) {
            on_this_line.extend(shaped(&decoded));
            on_this_line.extend(url_password(&decoded).map(|value| (Kind::UrlPassword, value)));
        }
        if let Some(value) = assigned(line) {
            on_this_line.push((Kind::Assigned, value));
        }
        // Last of the three, so the reduction below drops it wherever a layer that says more
        // about the value has already matched the same one. This layer says only that the value
        // is the whole file.
        if let Some((at, value)) = &standing
            && *at == index
        {
            on_this_line.push((Kind::Standalone, value.clone()));
        }

        // The more specific layer wins. A value another finding already spans is the same
        // credential seen with more of the surrounding format attached to it.
        let mut kept: Vec<(Kind, String)> = Vec::new();
        for (kind, value) in on_this_line {
            let spanned_by_kept = kept
                .iter()
                .any(|(_, held)| held.contains(&value) || value.contains(held.as_str()));
            if !spanned_by_kept {
                kept.push((kind, value));
            }
        }
        for (kind, value) in kept {
            found.push(finding(kind, path, index + 1, &value, salt));
        }

        if let Some(value) = armoured_key(&lines, index) {
            found.push(finding(Kind::PrivateKey, path, index + 1, &value, salt));
        }
    }
    found
}

/// Build the record, which is the one place a value turns into something that is not one.
fn finding(kind: Kind, path: &str, line: usize, value: &str, salt: u64) -> Finding {
    Finding {
        kind,
        path: path.to_string(),
        line,
        fingerprint: fingerprint(salt, value),
        preview: mask(value),
    }
}

/// The characters a credential is written in, which is what a run of one is bounded by.
///
/// Wider than any single format: the run is cut out first and matched afterwards, so a token
/// sitting in quotes, in YAML, or in a URL comes out the same either way.
///
/// `=` is not one of them, and that is the separator rather than an omission. A rule matches a run
/// that *begins* with its prefix, so admitting `=` would make `KEY=ghp_...` a single run beginning
/// with `KEY`, and every shape below unreachable in the one form a key is most often written in.
/// No [`Body`] admits `=` either, so a value is cut at the same place whether it is here or not.
fn is_token(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '/' | '.')
}

/// What a key's body is written in, after its prefix.
///
/// A length alone is not a shape. `ASIA-pacific-deployment-notes` is twenty-nine characters
/// beginning with an AWS prefix, and an alphabet is what says it is a phrase rather than a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Body {
    /// Capitals and digits, which is what an AWS key id is.
    Capitals,
    /// Letters either way and digits.
    Alphanumeric,
    /// The same, plus the two characters a URL-safe encoding adds.
    UrlSafe,
}

impl Body {
    fn admits(self, c: char) -> bool {
        match self {
            Body::Capitals => c.is_ascii_uppercase() || c.is_ascii_digit(),
            Body::Alphanumeric => c.is_ascii_alphanumeric(),
            Body::UrlSafe => c.is_ascii_alphanumeric() || matches!(c, '_' | '-'),
        }
    }
}

/// The providers whose keys say what they are: a prefix, an alphabet, how much of it, and a marker
/// the body has to hold where the prefix alone does not say whose key it is.
///
/// A rule matches a run that *begins* with the prefix, never one that contains it, so a variable
/// named after a provider is not a key from it. The marker is empty where there is none, and a
/// marker counts toward the length.
///
/// OpenAI states no key format in its documentation. Its rows are the forms the `openai-api-key`
/// rule of the gitleaks scanner matches: `sk-proj-`, `sk-svcacct-` and `sk-admin-` over two runs of
/// 58 or 74 characters around the text `T3BlbkFJ`, and `sk-` over two runs of 20 around it. A row
/// takes any run at least as long as the shortest published form, 124 characters for the first
/// three and 48 for the bare `sk-`, so a key a little off the published shape is still found. The
/// first three need no marker to be told from other keys, and at 124 characters no phrase is long
/// enough to be taken for one. The bare `sk-` does: 48 letters and digits after it are also what
/// other services' keys and some identifiers look like, so it takes a run holding the marker at
/// any position. Anthropic's `sk-ant-` is listed first and shares no prefix with these, and the
/// bare `sk-` takes no `-` into its body, so an Anthropic key is never read as OpenAI's.
const SHAPES: &[(Kind, &[&str], Body, usize, &str)] = &[
    (
        Kind::AwsAccessKey,
        &["AKIA", "ASIA"],
        Body::Capitals,
        16,
        "",
    ),
    (
        Kind::GitHubToken,
        &["ghp_", "gho_", "ghu_", "ghs_", "ghr_"],
        Body::Alphanumeric,
        36,
        "",
    ),
    (Kind::GitHubToken, &["github_pat_"], Body::UrlSafe, 22, ""),
    (
        Kind::SlackToken,
        &["xoxb-", "xoxp-", "xoxa-", "xoxs-", "xoxr-"],
        Body::UrlSafe,
        10,
        "",
    ),
    (Kind::GoogleApiKey, &["AIza"], Body::UrlSafe, 35, ""),
    (
        Kind::StripeKey,
        &["sk_live_", "rk_live_"],
        Body::Alphanumeric,
        16,
        "",
    ),
    (Kind::AnthropicKey, &["sk-ant-"], Body::UrlSafe, 24, ""),
    (
        Kind::OpenAiKey,
        &["sk-proj-", "sk-svcacct-", "sk-admin-"],
        Body::UrlSafe,
        124,
        "",
    ),
    (
        Kind::OpenAiKey,
        &["sk-"],
        Body::Alphanumeric,
        48,
        "T3BlbkFJ",
    ),
];

/// Every named provider key on one line, each cut to where its alphabet stops.
///
/// Cut rather than taken whole, because a key is written in prose and in configuration with
/// something after it: the sentence's full stop, a closing quote, a comma. Taking the run as it
/// stands would fingerprint the punctuation with the key, so the same key would look like a
/// different one each time it appeared.
fn shaped(line: &str) -> Vec<(Kind, String)> {
    let mut found = Vec::new();
    for run in line.split(|c: char| !is_token(c)) {
        for (kind, prefixes, body, least, marker) in SHAPES {
            let matched = prefixes.iter().find_map(|prefix| {
                let tail = run.strip_prefix(prefix)?;
                let taken: String = tail.chars().take_while(|c| body.admits(*c)).collect();
                (taken.len() >= *least && taken.contains(marker))
                    .then(|| format!("{prefix}{taken}"))
            });
            if let Some(value) = matched {
                // A prefix and a length are a shape, and a documented placeholder has both: the
                // line a README tells somebody to copy carries the real prefix and enough
                // characters after it, so the shape alone cannot tell it from an issued key. The
                // stand-in words are what says a human typed it as an example, and the rarity
                // layer already refuses on them — without this the two layers disagree about the
                // same value and a `.env.example` is refused.
                if !is_a_filler(&value) {
                    found.push((*kind, value));
                }
                break;
            }
        }
    }
    found
}

/// The password in a connection string, which is where a generated one most often reaches a tree.
///
/// `scheme://user:password@host` says the value is a password in its own syntax, so this needs no
/// name beside it and no guess about how rare it looks: the format has already declared what the
/// field is. That is why it is a layer of its own rather than a case in [`assigned`], which cuts a
/// line at the first `:` or `=` and would take `//user` as the name of a secret called `password`.
///
/// Only the password field is taken. The user, the host and the path are not credentials, and a
/// finding over the whole URL would fingerprint the database name with the secret.
fn url_password(line: &str) -> Option<String> {
    let (_, after_scheme) = line.split_once("://")?;
    // The authority ends at the first `/`, `?` or `#`; anything after that is a path, and an `@`
    // in a path is not a credential separator.
    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(after_scheme);
    // The last `@` divides credentials from host: a password may itself contain one.
    let (userinfo, _) = authority.rsplit_once('@')?;
    let (_, password) = userinfo.split_once(':')?;
    let password = password.trim_end_matches(['"', '\'']);

    // A reference to a secret is not one, and an empty field is not a password.
    if password.is_empty() || password.contains("${") || password.starts_with('$') {
        return None;
    }
    if is_a_filler(password) || password.len() < 8 {
        return None;
    }
    Some(password.to_string())
}

/// The shortest run of base64 characters read as an encoding of something. Twenty characters
/// is the shortest key a layer here matches, and its encoding is longer.
const LEAST_ENCODED: usize = 20;

/// What a line says when its encodings are undone once: the line with its percent escapes
/// decoded, and each long run of base64 characters decoded to text.
///
/// A header carrying `Basic` and the encoding of a key and a URL with a key percent-escaped
/// authenticate as the key does, and neither holds the key's own characters. One level only: an
/// encoding of an encoding is not undone, and a value that decodes to bytes that are not text is
/// not a credential any layer here reads.
fn decoded_forms(line: &str) -> Vec<String> {
    let mut forms = Vec::new();
    if line.contains('%') {
        forms.extend(percent_decoded(line));
    }
    for run in
        line.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '-' | '_')))
    {
        if run.len() >= LEAST_ENCODED {
            forms.extend(base64_decoded(run));
        }
    }
    forms
}

/// The line with each `%` and two hex digits replaced by the byte they name, or nothing where no
/// escape was there or the result is not text.
pub(crate) fn percent_decoded(line: &str) -> Option<String> {
    let (out, changed) = percent_bytes(line.as_bytes());
    changed.then(|| String::from_utf8(out).ok()).flatten()
}

/// The value of one hexadecimal digit, or nothing where the byte is not one.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        b'0' <= digit <= b'9' ==> r is Some && r->Some_0 as int == digit as int - 48,
        b'a' <= digit <= b'f' ==> r is Some && r->Some_0 as int == digit as int - 87,
        b'A' <= digit <= b'F' ==> r is Some && r->Some_0 as int == digit as int - 55,
        !(b'0' <= digit <= b'9') && !(b'a' <= digit <= b'f') && !(b'A' <= digit <= b'F')
            ==> r is None,
))]
#[expect(
    clippy::manual_range_contains,
    reason = "Verus reads a comparison and not a range, and this function's contract is proved"
)]
fn hex_value(digit: u8) -> Option<u8> {
    if digit >= b'0' && digit <= b'9' {
        Some(digit - b'0')
    } else if digit >= b'a' && digit <= b'f' {
        Some(digit - b'a' + 10)
    } else if digit >= b'A' && digit <= b'F' {
        Some(digit - b'A' + 10)
    } else {
        None
    }
}

/// The byte that the `%` at `at` and the two hex digits after it name, or nothing where the escape
/// is not whole: the byte is not `%`, fewer than two bytes follow it, or one of them is not a hex
/// digit. Every offset it reads is inside `bytes`, `Some` means three bytes starting at `at` are
/// inside it, and a whole escape is always read, including one that ends the text.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    requires
        at < bytes.len(),
    ensures
        r is Some ==> bytes@[at as int] == b'%' && at + 3 <= bytes.len(),
        bytes@[at as int] == b'%' && at + 3 <= bytes.len()
            && crate::spec::is_hex_digit(bytes@[at as int + 1])
            && crate::spec::is_hex_digit(bytes@[at as int + 2]) ==> r is Some,
))]
fn escape_at(bytes: &[u8], at: usize) -> Option<u8> {
    if bytes[at] != b'%' || bytes.len() - at < 3 {
        return None;
    }
    let high = hex_value(bytes[at + 1])?;
    let low = hex_value(bytes[at + 2])?;
    Some(high * 16 + low)
}

/// `bytes` with each `%` and two hex digits replaced by the byte they name, and whether any was.
///
/// The output is never longer than the input, where no escape was replaced it is the input, and
/// where one was it is shorter, since an escape is three bytes in and one out.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r.0@.len() <= bytes@.len(),
        !r.1 ==> r.0@ == bytes@,
        r.1 ==> r.0@.len() < bytes@.len(),
))]
pub(crate) fn percent_bytes(bytes: &[u8]) -> (Vec<u8>, bool) {
    let mut out = Vec::new();
    let mut changed = false;
    let mut at = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            at <= bytes.len(),
            out@.len() <= at,
            !changed ==> out@ == bytes@.subrange(0, at as int),
            changed ==> out@.len() < at,
        decreases bytes.len() - at,
    ))]
    while at < bytes.len() {
        match escape_at(bytes, at) {
            Some(byte) => {
                out.push(byte);
                changed = true;
                at += 3;
            }
            None => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    #[cfg(verus_keep_ghost)]
    proof_decl! {
        assert(bytes@.subrange(0, bytes.len() as int) =~= bytes@);
    }
    (out, changed)
}

/// A run of base64 characters, in either alphabet and with or without its padding, as the text it
/// encodes, or nothing where it is not valid or the bytes are not printable text.
fn base64_decoded(run: &str) -> Option<String> {
    if run.len() % 4 == 1 {
        return None;
    }
    let bytes = base64_bytes(run.as_bytes())?;
    let text = String::from_utf8(bytes).ok()?;
    text.chars()
        .all(|c| !c.is_control() || c.is_whitespace())
        .then_some(text)
}

/// The six bits a base64 character stands for, in either alphabet, or nothing where the byte is not
/// one: `A` to `Z` are 0 to 25, `a` to `z` 26 to 51, `0` to `9` 52 to 61, `+` and `-` are 62, `/`
/// and `_` are 63.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        b'A' <= c <= b'Z' ==> r is Some && r->Some_0 as int == c as int - 65,
        b'a' <= c <= b'z' ==> r is Some && r->Some_0 as int == c as int - 71,
        b'0' <= c <= b'9' ==> r is Some && r->Some_0 as int == c as int + 4,
        c == b'+' || c == b'-' ==> r is Some && r->Some_0 == 62,
        c == b'/' || c == b'_' ==> r is Some && r->Some_0 == 63,
        !(b'A' <= c <= b'Z') && !(b'a' <= c <= b'z') && !(b'0' <= c <= b'9')
            && c != b'+' && c != b'-' && c != b'/' && c != b'_' ==> r is None,
))]
#[expect(
    clippy::manual_range_contains,
    reason = "Verus reads a comparison and not a range, and this function's contract is proved"
)]
fn sextet_of(c: u8) -> Option<u8> {
    if c >= b'A' && c <= b'Z' {
        Some(c - b'A')
    } else if c >= b'a' && c <= b'z' {
        Some(c - b'a' + 26)
    } else if c >= b'0' && c <= b'9' {
        Some(c - b'0' + 52)
    } else if c == b'+' || c == b'-' {
        Some(62)
    } else if c == b'/' || c == b'_' {
        Some(63)
    } else {
        None
    }
}

/// The bytes a run of base64 characters encodes, or nothing where a character is not one.
///
/// Fewer than eight bits are held between characters, and the bits held are always fewer than
/// two to the power of how many are held, so a shift never loses a set bit and no shift is by
/// thirty-two or more. There is at most one byte out for each character in.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    ensures
        r is Some ==> r->Some_0@.len() <= run@.len(),
))]
fn base64_bytes(run: &[u8]) -> Option<Vec<u8>> {
    let mut bits: u32 = 0;
    let mut held: u32 = 0;
    let mut bytes = Vec::new();
    let mut at = 0;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0u32 < (1u32 << 0u32)) by (bit_vector);
    }
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            at <= run.len(),
            held < 8,
            bits < (1u32 << held),
            bytes@.len() <= at,
        decreases run.len() - at,
    ))]
    while at < run.len() {
        let sextet = sextet_of(run[at])?;
        #[cfg(verus_keep_ghost)]
        proof! {
            // `bits` is below two to the `held`, so six more bits and the sextet fit in the
            // `held + 6` bits that are then held.
            assert(((bits << 6) | (sextet as u32)) < (1u32 << (held + 6))) by (bit_vector)
                requires
                    held < 8,
                    bits < (1u32 << held),
                    sextet < 64,
            ;
        }
        bits = (bits << 6) | (sextet as u32);
        held += 6;
        if held >= 8 {
            held -= 8;
            #[cfg(verus_keep_ghost)]
            proof! {
                // Taking the top byte leaves the bits below `held`, and `1 << held` is at least 1,
                // so the mask does not underflow.
                assert((1u32 << held) >= 1) by (bit_vector)
                    requires
                        held < 32,
                ;
                assert((bits >> held) < 256u32) by (bit_vector)
                    requires
                        held < 6,
                        bits < (1u32 << (held + 8)),
                ;
                assert((bits & (((1u32 << held) - 1) as u32)) < (1u32 << held)) by (bit_vector)
                    requires
                        held < 32,
                ;
            }
            bytes.push(((bits >> held) & 0xff) as u8);
            bits &= (1 << held) - 1;
        }
        at += 1;
    }
    Some(bytes)
}

/// The names that say the value beside them is a secret.
///
/// Matched against the name only. A keyword in a value decides nothing, which is what keeps a
/// document *about* secrets from reading as a file full of them.
const NAMES: &[&str] = &[
    "SECRET",
    "TOKEN",
    "PASSWORD",
    "PASSWD",
    "PASSPHRASE",
    "APIKEY",
    "API_KEY",
    "ACCESSKEY",
    "ACCESS_KEY",
    "PRIVATEKEY",
    "PRIVATE_KEY",
    "CREDENTIAL",
];

/// A value assigned to a name that says it is a secret, where the value is rare enough to be one.
///
/// `NAME=value`, `name: value` and `"name": "value"` are one shape with different punctuation
/// around it, so the name is the word directly left of the first separator and the value is what
/// is right of it, stripped of the quoting the format put there.
///
/// The word, not everything left of the separator. In `* [1password 8](https://...)` the first
/// separator is the colon ending the URL's scheme, and what precedes it is a link's text rather
/// than a name: read whole, it holds PASSWORD and made the rest of the URL a secret.
fn assigned(line: &str) -> Option<String> {
    let cut = line.find(['=', ':'])?;
    let (before, value) = line.split_at(cut);
    let value = trim_quoting(&value[1..]);

    let name = before
        .rsplit(|c: char| !is_name(c))
        .find(|word| !word.is_empty())?
        .to_ascii_uppercase();
    if !NAMES.iter().any(|keyword| name.contains(keyword)) {
        return None;
    }

    looks_rare(value).then(|| value.to_string())
}

/// What a name is written in: a word, and the dots, dashes and underscores keys join words with.
fn is_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')
}

/// A rare value standing as the whole of a file, which is the shape creating one takes.
///
/// A value a turn generates arrives with nothing beside it: no provider stamped a prefix on it,
/// so [`shaped`] has nothing to match, and there is no name to the left of a separator, so
/// [`assigned`] has no name to believe. The file *is* the secret, which is how a framework key,
/// a signing key and a generated token reach a tree, and it was the one shape no layer here read.
///
/// What stands in for the name is the file itself. A document mentioning a secret says something
/// else as well: a key, a comment, a second line. A file that is one rare token and nothing else
/// is a value rather than a document, and that is as much as this layer claims, which is why
/// [`Kind::is_declared`] treats it as inferred.
///
/// Returns where the value is as well as what it is, because a finding says which line it is on
/// and a file may open with blank lines.
fn standing_alone(lines: &[&str]) -> Option<(usize, String)> {
    let mut only: Option<(usize, &str)> = None;
    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if only.replace((index, trimmed)).is_some() {
            return None;
        }
    }
    let (index, line) = only?;
    let value = trim_quoting(line);
    // Anything a value is not written in says this line is prose, an assignment or a fragment of
    // a format, and each of those is another layer's business. Base64 padding is the one use of
    // `=` that is not a separator: it only ever closes a value whose length is a multiple of
    // four, which `openssl rand -base64 32` and every key encoded that way ends in.
    let unpadded = value.trim_end_matches('=');
    let padding = value.len() - unpadded.len();
    if padding > 2
        || (padding > 0 && !value.len().is_multiple_of(4))
        || !unpadded.chars().all(is_token)
    {
        return None;
    }
    looks_rare(value).then(|| (index, value.to_string()))
}

/// The answers a person gave the scan's two prompts for the rest of the session, until the session
/// ends or its working directory moves.
///
/// Two sets with one lifetime: the reads a person agreed to despite a finding, and the files they
/// agreed a write may create a credential in ([CRED-13]). Kept per path, so a planner that opens
/// the same `.env` on three rounds asks once. A file inside the working directory is kept under
/// its name from there, which after a move names another file, so a move starts this again
/// ([TRUST-13]). A write is kept under the file it lands in, which names no other file after a
/// move, and is dropped with the reads anyway: the answer was given about a tree the session has
/// left. An answer here grants nothing beyond the file it names: it is not a trust rule, it writes
/// nothing to the map, and it moves no credential between tiers, which is what [CRED-17] requires
/// of everything the scan produces.
///
/// It does not outlive the session, and cannot. A fingerprint is salted with
/// [`run_salt`], drawn once per process and kept nowhere, so there is no name an answer given
/// today could be filed under tomorrow. Remembering the path instead is what this holds, and the
/// cost of that is written down where the spec keeps its costs: the next session asks again.
///
/// [CRED-13]: ../../../docs/specs/credential-protection.md
/// [CRED-17]: ../../../docs/specs/credential-protection.md
/// [TRUST-13]: ../../../docs/specs/trust-map.md
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Exposed {
    paths: std::collections::BTreeSet<String>,
    /// Where each write lands, absolute and never a rendering: two files whose names differ only
    /// in bytes that are not text are two files, and a rendering would answer for both.
    created: std::collections::BTreeSet<std::path::PathBuf>,
}

impl Exposed {
    /// Nothing agreed to yet, which is where every session starts.
    pub fn new() -> Self {
        Self::default()
    }

    /// Record that a person agreed to this file being read despite what the scan found in it.
    ///
    /// Only ever called because somebody read the question and answered it. Nothing infers
    /// membership from a file having been read before, from a finding having been recorded, or
    /// from the same value turning up somewhere else.
    pub fn allow(&mut self, path: &str) {
        self.paths.insert(path.to_string());
    }

    /// Whether this file is one they have already agreed to.
    pub fn holds(&self, path: &str) -> bool {
        self.paths.contains(path)
    }

    /// Record that a person agreed to writes creating a credential in this file, for the session.
    ///
    /// Only ever called because somebody pressed the key that says so at a write prompt listing
    /// what the scan found. A plain yes is not that key and records nothing here.
    pub fn allow_creating(&mut self, file: &std::path::Path) {
        self.created.insert(file.to_path_buf());
    }

    /// Whether writes creating a credential in this file are ones they have already agreed to.
    pub fn allows_creating(&self, file: &std::path::Path) -> bool {
        self.created.contains(file)
    }

    /// Every file they agreed to have read despite the scan, as the names they were answered under.
    pub fn agreed_reads(&self) -> impl Iterator<Item = &str> {
        self.paths.iter().map(String::as_str)
    }

    /// Every file they agreed to have written with a credential in it.
    pub fn agreed_creations(&self) -> impl Iterator<Item = &std::path::Path> {
        self.created.iter().map(std::path::PathBuf::as_path)
    }
}

/// Whether this text is one value and nothing else, which is what [`Scanned::only_the_value`]
/// carries to the caller deciding what to tell a turn.
pub fn stands_alone(text: &str) -> bool {
    let lines: Vec<&str> = text.lines().collect();
    standing_alone(&lines).is_some() || armoured_alone(&lines)
}

/// Whether the text is one private key block and nothing else: its opening line, a body written
/// in the base64 alphabet, and its closing line. A generated key is written to a file in exactly
/// this shape, and the file is the value just as a one-line token is, so there is no room in it
/// for a reference ([CRED-13]).
///
/// [CRED-13]: ../../../docs/specs/credential-protection.md
fn armoured_alone(lines: &[&str]) -> bool {
    let present: Vec<&str> = lines
        .iter()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty())
        .collect();
    let [opening, body @ .., closing] = present.as_slice() else {
        return false;
    };
    opening.starts_with(PEM_BEGINS)
        && opening.ends_with(PEM_PRIVATE)
        && closing.starts_with("-----END")
        && !body.is_empty()
        && body.iter().all(|line| {
            let unpadded = line.trim_end_matches('=');
            line.len() - unpadded.len() <= 2 && unpadded.chars().all(is_token)
        })
}

/// What the format put around a value, taken off: spaces, quotes, and the punctuation a container
/// closes with.
///
/// The closing brackets matter for agreement between layers rather than for tidiness. In
/// `{"apiKey":"AIza..."}` the shape layer cuts the value at its alphabet and this one used to keep
/// the trailing `"}`, so one key produced two spellings, two fingerprints, and two findings for a
/// person to chase. Taken in two passes because the quote sits inside the bracket.
fn trim_quoting(value: &str) -> &str {
    value
        .trim()
        .trim_end_matches([',', ';', '}', ']', ')'])
        .trim()
        .trim_matches(['"', '\''])
        .trim_end_matches([',', ';', '}', ']', ')'])
        .trim()
        .trim_matches(['"', '\''])
}

/// Words that say a value is a stand-in for one rather than one.
const STAND_INS: &[&str] = &[
    "xxxx",
    "changeme",
    "change-me",
    "change_me",
    "example",
    "placeholder",
    "redacted",
    "your-",
    "your_",
    "dummy",
    "sample",
    "fake",
    "notasecret",
];

/// The words that say a human typed this where a key goes, asked of a value that already matched
/// a provider's shape.
///
/// A narrower list than [`STAND_INS`], and deliberately so. `example` and `sample` are in that one
/// because a value the rarity layer is guessing about is not worth refusing over; here the shape
/// has already matched a prefix and an alphabet, and `AKIAIOSFODNN7EXAMPLE` is AWS's own
/// documented key id — well formed, the fixture every scanner tests against, and the thing a
/// person most wants told about if a turn writes it. So a blank somebody has to fill in is
/// recognised by the filling-in, not by the word `example` appearing anywhere in the value.
const FILLERS: &[&str] = &[
    "xxxx",
    "changeme",
    "change-me",
    "change_me",
    "replace",
    "placeholder",
    "redacted",
    "your-",
    "your_",
    "goes-here",
    "goes_here",
    "dummy",
    "fake",
    "notasecret",
];

/// Whether a value that matched a provider's shape is a blank rather than a key.
fn is_a_filler(value: &str) -> bool {
    let lowered = value.to_ascii_lowercase();
    FILLERS.iter().any(|word| lowered.contains(word))
}

/// Whether a value is rare enough that a name calling it a secret should be believed.
///
/// Four questions, and a value has to answer all of them. Is it long enough to be a key rather
/// than a word. Does it mix letters and digits, which a sentence somebody typed does not. Is it
/// spelt out here at all, rather than being a reference to somewhere else. And is it varied
/// enough, measured as bits per character, that it reads as generated.
fn looks_rare(value: &str) -> bool {
    if value.len() < 20 || value.contains(char::is_whitespace) {
        return false;
    }
    if !value.chars().any(|c| c.is_ascii_digit()) || !value.chars().any(|c| c.is_ascii_alphabetic())
    {
        return false;
    }
    if value.contains("${") || value.starts_with('<') || value.starts_with('$') {
        return false;
    }
    if STAND_INS
        .iter()
        .any(|word| value.to_ascii_lowercase().contains(word))
    {
        return false;
    }
    entropy(value) >= 3.0
}

/// Bits per character, counted over the value's own characters.
///
/// A generated key is close to the most its alphabet allows: four bits a character for hex, near
/// six for base64. English words are under three, which is where the bar sits.
fn entropy(value: &str) -> f64 {
    let total = value.chars().count() as f64;
    if total == 0.0 {
        return 0.0;
    }
    let mut counts: std::collections::BTreeMap<char, usize> = std::collections::BTreeMap::new();
    for c in value.chars() {
        *counts.entry(c).or_default() += 1;
    }
    counts
        .values()
        .map(|count| {
            let share = *count as f64 / total;
            -share * share.log2()
        })
        .sum()
}

/// The line a PEM block opens with, so the body after it can be taken whole.
const PEM_BEGINS: &str = "-----BEGIN";
/// What the opening line of a *private* key block says, which is the half of PEM that matters.
const PEM_PRIVATE: &str = "PRIVATE KEY-----";

/// The body of a private key whose armour opens on this line, joined into one value.
///
/// A key is armoured across as many lines as it takes, so the value is the body rather than any
/// one line of it: fingerprinting a line would make the same key look like a dozen findings, and
/// the same key reflowed look like a different one.
fn armoured_key(lines: &[&str], index: usize) -> Option<String> {
    let opening = lines[index].trim();
    if !opening.starts_with(PEM_BEGINS) || !opening.ends_with(PEM_PRIVATE) {
        return None;
    }
    let body: String = lines[index + 1..]
        .iter()
        .take_while(|line| !line.trim().starts_with("-----END"))
        .map(|line| line.trim())
        .collect();
    (!body.is_empty()).then_some(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A salt is what keeps a fingerprint from being a lookup: the same well-known key
    /// fingerprints differently in two runs, so a collection of them is not a dictionary anybody
    /// can match a guess against.
    #[test]
    fn the_same_value_fingerprints_differently_under_two_salts() {
        let value = "AKIAIOSFODNN7EXAMPLE";
        assert_eq!(fingerprint(1, value), fingerprint(1, value));
        assert_ne!(fingerprint(1, value), fingerprint(2, value));
    }

    /// Attribution rests on this: a value the turn wrote is told from one already in the file by
    /// comparing fingerprints, so two spellings of the same secret have to agree and two
    /// different secrets have to differ.
    #[test]
    fn a_fingerprint_follows_the_value_and_not_where_it_was_found() {
        assert_eq!(
            fingerprint(7, "hunter2hunter2hunter2"),
            fingerprint(7, "hunter2hunter2hunter2")
        );
        assert_ne!(
            fingerprint(7, "hunter2hunter2hunter2"),
            fingerprint(7, "hunter2hunter2hunter3")
        );
    }

    /// A preview that quotes either end of the value has published the part of it an attacker
    /// uses to recognise the one they are holding, which is the whole reason the familiar
    /// star-in-the-middle form is refused here. Checked from four characters up, because that is
    /// what that form shows of each end.
    #[test]
    fn a_preview_is_no_part_of_the_value_it_describes() {
        for value in [
            "AKIAIOSFODNN7EXAMPLE",
            // A fixture, not a token: the shape is the whole point of it, so this file's own
            // rules and the repository's own secret scan both recognise it.
            "ghp_0123456789abcdefghijklmnopqrstuvwxyzAB", // nosemgrep: generic.secrets.gitleaks.github-pat.github-pat
            "c8f1a0b4d2e6f7a9c3b5d8e0f2a4c6b8",
        ] {
            let preview = mask(value);
            for taken in 4..=value.len() {
                assert!(
                    !preview.contains(&value[..taken]),
                    "the preview {preview} quotes the first {taken} characters of {value}"
                );
                assert!(
                    !preview.contains(&value[value.len() - taken..]),
                    "the preview {preview} quotes the last {taken} characters of {value}"
                );
            }
            assert!(
                !value.contains(&preview),
                "the preview {preview} is a piece of {value}"
            );
        }
    }

    /// The preview is what tells one finding from another on a person's screen, so it has to say
    /// the two things that differ between credentials of the same kind.
    #[test]
    fn a_preview_says_the_length_and_the_character_classes() {
        assert_eq!(
            mask("AKIAIOSFODNN7EXAMPLE"),
            "20 characters of upper case, digits"
        );
        assert_eq!(
            mask("abc-123"),
            "7 characters of lower case, digits, punctuation"
        );
    }

    /// The prefix layer is what recognises a key nothing in the file says is one, which is the
    /// case a name-based rule cannot reach.
    #[test]
    fn a_provider_key_is_recognised_with_nothing_around_it_saying_so() {
        let found = scan("t.txt", "the value is AKIAIOSFODNN7EXAMPLE here\n", 1);
        assert_eq!(found.len(), 1, "got {found:?}");
        assert_eq!(found[0].kind, Kind::AwsAccessKey);
        assert_eq!(found[0].line, 1);
    }

    /// A rule that matched a prefix anywhere in a run would report every identifier a provider's
    /// name appears in, and a scan reporting ordinary code is a scan people turn off.
    #[test]
    fn a_prefix_inside_a_longer_word_is_not_a_key() {
        assert!(scan("t.txt", "MYAKIAIOSFODNN7EXAMPLE = 1\n", 1).is_empty());
    }

    /// A length after a prefix is not a shape. A phrase beginning with a provider's prefix is
    /// long enough to be a key of that provider and is written in an alphabet no key uses.
    #[test]
    fn a_phrase_beginning_with_a_prefix_is_not_a_key() {
        assert!(scan("notes.md", "ASIA-pacific-deployment-notes\n", 1).is_empty());
    }

    /// The same key in prose and in a quoted field has to fingerprint alike, or attribution
    /// compares a key against the same key with a full stop on the end and calls them different
    /// credentials.
    #[test]
    fn a_key_is_the_key_and_not_the_punctuation_after_it() {
        let quoted = scan("a.yml", "  key: \"AKIAIOSFODNN7EXAMPLE\"\n", 1);
        let prose = scan("b.md", "the key is AKIAIOSFODNN7EXAMPLE.\n", 1);
        assert_eq!(quoted.len(), 1, "got {quoted:?}");
        assert_eq!(prose.len(), 1, "got {prose:?}");
        assert_eq!(quoted[0].fingerprint, prose[0].fingerprint);
        assert_eq!(quoted[0].preview, "20 characters of upper case, digits");
    }

    /// `KEY=value` is where a credential is written more often than anywhere else, and the prefix
    /// layer has to reach into it. It did not: `=` was a token character, so the name and the key
    /// were one run, the run began with the name, and no shape matched. What caught a key in a
    /// `.env` at all was the rarity layer underneath, and only when the name held one of [`NAMES`]
    /// — so `GH_PAT=ghp_...` and `gcp_key=AIza...` were found by nothing.
    #[test]
    fn a_provider_key_is_recognised_when_it_is_assigned_to_a_name() {
        // Each body below is a counted-off alphabet at exactly the shape's declared minimum, so a
        // fixture carries the length and the character classes a rule matches on and reads as
        // nothing an issuer would hand out. AWS is the vendor's own documented example value.
        for (line, kind) in [
            (
                "GH_PAT=ghp_0123456789abcdefghijklmnopqrstuvwxyz\n", // nosemgrep: generic.secrets.gitleaks.github-pat.github-pat, generic.secrets.security.detected-github-token.detected-github-token
                Kind::GitHubToken,
            ),
            (
                "gcp_key=AIza0123456789abcdefghijklmnopqrstuvwxy\n",
                Kind::GoogleApiKey,
            ),
            ("STRIPE=sk_live_0123456789abcdef\n", Kind::StripeKey),
            ("SLACK_BOT=xoxb-0123456789\n", Kind::SlackToken),
            (
                "ANTHROPIC=sk-ant-0123456789abcdefghijklmn\n",
                Kind::AnthropicKey,
            ),
            (
                "AWS_ACCESS_KEY_ID=AKIAIOSFODNN7EXAMPLE\n",
                Kind::AwsAccessKey,
            ),
            (
                "export GH=ghp_0123456789abcdefghijklmnopqrstuvwxyz\n", // nosemgrep: generic.secrets.gitleaks.github-pat.github-pat, generic.secrets.security.detected-github-token.detected-github-token
                Kind::GitHubToken,
            ),
        ] {
            let found = scan(".env", line, 1);
            assert!(
                found.iter().any(|finding| finding.kind == kind),
                "no {kind:?} found in {line:?}, got {found:?}"
            );
        }
    }

    /// The same key assigned and standing alone is the same key, so attribution compares the two
    /// as equal. Cutting at `=` is what makes the value the key rather than the name and the key
    /// together.
    #[test]
    fn a_key_fingerprints_alike_assigned_and_alone() {
        let assigned = scan(".env", "AWS_ACCESS_KEY_ID=AKIAIOSFODNN7EXAMPLE\n", 1);
        let alone = scan("t.txt", "AKIAIOSFODNN7EXAMPLE\n", 1);
        assert_eq!(assigned.len(), 1, "got {assigned:?}");
        assert_eq!(alone.len(), 1, "got {alone:?}");
        assert_eq!(assigned[0].fingerprint, alone[0].fingerprint);
    }

    /// A `.env.example` is a file a project is expected to hold, and the line in it carries the
    /// provider's real prefix and enough characters after it to satisfy the shape — that is what
    /// makes it copyable. So the prefix layer has to consult the stand-in words too: the rarity
    /// layer refused these already, and a shape that did not would have the two layers disagree
    /// about one value and refuse a write of the documentation telling somebody what to set.
    #[test]
    fn a_documented_placeholder_carrying_a_real_prefix_is_not_a_key() {
        for line in [
            "ANTHROPIC_API_KEY=sk-ant-api03-REPLACE-THIS-WITH-YOUR-REAL-KEY\n",
            "GITHUB_TOKEN=ghp_xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx\n", // nosemgrep: generic.secrets.gitleaks.github-pat.github-pat, generic.secrets.security.detected-github-token.detected-github-token
            "GOOGLE_API_KEY=AIzaYOUR_GOOGLE_API_KEY_GOES_HERE_1234\n",
        ] {
            assert!(
                scan(".env.example", line, 1).is_empty(),
                "a documented placeholder was reported as a key: {line:?}"
            );
        }
    }

    /// A connection string is how a generated password most often reaches a tree, and neither
    /// other layer sees it: the URL carries no name a rule matches, and [`assigned`] cuts the line
    /// at the first `:`, which in a URL is the one after the scheme.
    #[test]
    fn a_password_in_a_connection_string_is_a_finding() {
        for line in [
            "DATABASE_URL=postgres://appuser:p9Kx2mQ7vL4nR8tZ3wY6@db.internal:5432/app\n",
            "REDIS_URL=redis://:s3cretP9Kx2mQ7vL4nR8tZ@cache:6379/0\n", // nosemgrep: trailofbits.generic.redis-unencrypted-transport.redis-unencrypted-transport
            "AMQP=amqp://svc:9zQmR4tL7vX2nB8kC5wY3jH6@mq:5672\n", // nosemgrep: trailofbits.generic.amqp-unencrypted-transport.amqp-unencrypted-transport
            "  url: \"mongodb://admin:Tr0ub4dor3xKx2mQ7vL4@cluster0/db\"\n", // nosemgrep: trailofbits.generic.mongodb-insecure-transport.mongodb-insecure-transport
        ] {
            let found = scan(".env", line, 1);
            assert!(
                found.iter().any(|f| f.kind == Kind::UrlPassword),
                "no password found in {line:?}, got {found:?}"
            );
        }
    }

    /// The password and nothing else. A finding over the whole URL would fingerprint the host and
    /// the database name along with the secret, so the same password at a second host would read
    /// as a different credential and attribution would not match it.
    #[test]
    fn a_connection_string_finding_is_the_password_and_not_the_url() {
        let at_one_host = scan(
            "a.env",
            "DATABASE_URL=postgres://u:p9Kx2mQ7vL4nR8tZ3wY6@host-one:5432/app\n",
            1,
        );
        let at_another = scan(
            "b.env",
            "DATABASE_URL=postgres://u:p9Kx2mQ7vL4nR8tZ3wY6@host-two:5432/other\n",
            1,
        );
        let one = at_one_host
            .iter()
            .find(|f| f.kind == Kind::UrlPassword)
            .expect("a finding");
        let two = at_another
            .iter()
            .find(|f| f.kind == Kind::UrlPassword)
            .expect("a finding");
        assert_eq!(one.fingerprint, two.fingerprint);
        assert_eq!(
            one.preview,
            "20 characters of upper case, lower case, digits"
        );
    }

    /// A URL that spells no password, or spells a reference to one, is not a credential. A path
    /// holding an `@` is not a credential separator either.
    #[test]
    fn a_connection_string_without_a_password_is_not_a_finding() {
        for line in [
            "DATABASE_URL=postgres://appuser@db.internal:5432/app\n",
            "DATABASE_URL=postgres://appuser:${DB_PASSWORD}@db.internal/app\n",
            "DATABASE_URL=postgres://appuser:$DB_PASSWORD@db.internal/app\n",
            "DATABASE_URL=postgres://appuser:your-password-here@db/app\n",
            "DOCS=https://example.com/guide/user:pass@notes\n",
            "REDIS_URL=redis://cache:6379/0\n", // nosemgrep: trailofbits.generic.redis-unencrypted-transport.redis-unencrypted-transport
        ] {
            let found: Vec<_> = scan(".env", line, 1)
                .into_iter()
                .filter(|f| f.kind == Kind::UrlPassword)
                .collect();
            assert!(found.is_empty(), "reported for {line:?}: {found:?}");
        }
    }

    /// One value is one finding, however many layers recognise it. A provider key in a quoted JSON
    /// field is seen by the shape layer, which cuts at its alphabet, and by the assignment layer,
    /// which used to keep the `"}` the container closed with, giving two spellings of one key, two
    /// fingerprints, so a person chasing a second credential that was never there.
    #[test]
    fn one_key_in_a_json_field_is_one_finding() {
        for line in [
            "{\"apiKey\": \"AIza0123456789abcdefghijklmnopqrstuvwxy\"}\n",
            "  {\"token\": \"ghp_0123456789abcdefghijklmnopqrstuvwxyz\"},\n", // nosemgrep: generic.secrets.gitleaks.github-pat.github-pat
            "secrets: [\"sk_live_0123456789abcdef\"]\n",
        ] {
            let found = scan("conf.json", line, 1);
            assert_eq!(found.len(), 1, "for {line:?} got {found:?}");
        }
    }

    /// A length is half of what a shape is, and nothing pinned the halves. Each rule is checked at
    /// its declared minimum and one character short of it, so a threshold cannot drift without a
    /// test saying so.
    #[test]
    fn each_shape_matches_at_its_minimum_and_not_below_it() {
        for (kind, prefixes, body, least, marker) in SHAPES {
            // Written in the rule's own alphabet, or the length would not be the thing under test:
            // an AWS body admits capitals only, so a lower case filler fails it for the wrong
            // reason.
            let alphabet: String = ('a'..='z')
                .chain('A'..='Z')
                .chain('0'..='9')
                .filter(|c| body.admits(*c))
                .collect();
            // A body of `length` characters, opening with the marker a rule requires so that a
            // body one short fails on its length and still holds the marker.
            let written = |length: usize| -> String {
                let filler: String = alphabet
                    .chars()
                    .cycle()
                    .take(length.saturating_sub(marker.len()))
                    .collect();
                format!("{marker}{filler}")
            };
            for prefix in *prefixes {
                let at_minimum = format!("{prefix}{}", written(*least));
                let found = scan("t.txt", &format!("{at_minimum}\n"), 1);
                assert!(
                    found.iter().any(|f| f.kind == *kind),
                    "{kind:?} did not match at its minimum of {least}: {at_minimum}"
                );

                let below = format!("{prefix}{}", written(least - 1));
                let found = scan("t.txt", &format!("{below}\n"), 1);
                assert!(
                    !found.iter().any(|f| f.kind == *kind),
                    "{kind:?} matched one character below its minimum: {below}"
                );
            }
        }
    }

    /// A run of `length` letters and digits that no issuer stamped, for building a key-shaped
    /// fixture at run time so that this file holds no value a secret scanner would take for one.
    fn counted_off(length: usize) -> String {
        ('a'..='z').chain('0'..='9').cycle().take(length).collect()
    }

    /// The project, service account and admin forms of an OpenAI key, and the older form, are each
    /// found as the key they are, however the line around them is written. The forms are the ones
    /// the published `openai-api-key` rule of the gitleaks scanner states: the marker between two
    /// runs of 58 or 74 characters, and between two of 20. The older form is also found where the
    /// run is 48 or more letters and digits with the marker at its start, at its end or off
    /// centre, which is what a rule that required two runs of 20 would miss.
    #[test]
    fn an_openai_key_is_recognised_in_each_of_its_forms() {
        let marker = "T3BlbkFJ";
        let keys = [
            format!("sk-proj-{}{marker}{}", counted_off(74), counted_off(74)),
            format!("sk-proj-{}{marker}{}", counted_off(58), counted_off(58)),
            format!("sk-svcacct-{}{marker}{}", counted_off(74), counted_off(58)),
            format!("sk-admin-{}{marker}{}", counted_off(58), counted_off(74)),
            format!("sk-{}{marker}{}", counted_off(20), counted_off(20)),
            format!("sk-{marker}{}", counted_off(40)),
            format!("sk-{}{marker}", counted_off(40)),
            format!("sk-{}{marker}{}", counted_off(10), counted_off(50)),
        ];
        for key in &keys {
            for (path, text) in [
                (".env", format!("OPENAI_API_KEY={key}\n")),
                ("notes.md", format!("the key is {key}, rotate it\n")),
                ("key.txt", format!("{key}\n")),
                ("conf.json", format!("{{\"provider\": \"{key}\"}}\n")),
            ] {
                let found = scan(path, &text, 1);
                assert_eq!(
                    found.iter().map(|f| f.kind).collect::<Vec<_>>(),
                    [Kind::OpenAiKey],
                    "a key of {} characters in {path}: {found:?}",
                    key.len()
                );
            }
        }
        let declared = scan("notes.md", &format!("the key is {}\n", keys[0]), 1);
        assert!(declared[0].kind.is_declared());
        assert_eq!(
            declared[0].preview,
            "164 characters of upper case, lower case, digits, punctuation"
        );
        assert!(
            declared[0]
                .describe()
                .starts_with("an OpenAI API key at notes.md:1"),
            "{}",
            declared[0].describe()
        );
    }

    /// `sk-ant-` and the OpenAI prefixes share their first three characters, and the finding a
    /// person reads names the service, so an Anthropic key has to be reported as Anthropic's.
    ///
    /// Two things keep it so, and either one does alone: Anthropic's rule is listed ahead of the
    /// OpenAI rows, and the bare `sk-` row reads letters and digits only, so it stops at the `-`
    /// after `sk-ant` with three characters taken. No key can tell one of them from the other, which
    /// is why this test fails only where both are lost and the next one holds the alphabet. The body
    /// holds OpenAI's marker and the characters a URL-safe alphabet adds, so that the key is long
    /// enough for the bare row to take it if that row admitted them.
    #[test]
    fn an_anthropic_key_is_not_read_as_an_openai_one() {
        let key = format!(
            "sk-ant-api03-{}_{}T3BlbkFJ{}-{}",
            counted_off(40),
            counted_off(20),
            counted_off(40),
            counted_off(20)
        );
        for text in [
            format!("ANTHROPIC_API_KEY={key}\n"),
            format!("the key is {key}, rotate it\n"),
        ] {
            let found = scan(".env", &text, 1);
            let kinds: Vec<Kind> = found.iter().map(|f| f.kind).collect();
            assert!(kinds.contains(&Kind::AnthropicKey), "{kinds:?}");
            assert!(!kinds.contains(&Kind::OpenAiKey), "{kinds:?}");
        }
    }

    /// The bare `sk-` row reads letters and digits, so a `-` or an `_` ends its body. A run that
    /// holds the marker and is long enough only because its body is read past one is not an OpenAI
    /// key, and a key that has one after its second run is cut there. The runs do not begin
    /// `sk-ant-`, so nothing about the order of the rows decides them.
    #[test]
    fn the_bare_sk_form_ends_at_a_hyphen_or_an_underscore() {
        let marker = "T3BlbkFJ";
        for separator in ['-', '_'] {
            let before_the_marker = format!(
                "sk-{}{separator}{marker}{}",
                counted_off(30),
                counted_off(20)
            );
            let found = scan(
                "notes.md",
                &format!("the key is {before_the_marker}, ok\n"),
                1,
            );
            let kinds: Vec<Kind> = found.iter().map(|f| f.kind).collect();
            assert!(
                !kinds.contains(&Kind::OpenAiKey),
                "a `{separator}` did not end the body: {found:?}"
            );

            let after_it = format!(
                "sk-{}{marker}{}{separator}{}",
                counted_off(20),
                counted_off(20),
                counted_off(10)
            );
            let found = scan("notes.md", &format!("the key is {after_it}, ok\n"), 1);
            let keys: Vec<_> = found.iter().filter(|f| f.kind == Kind::OpenAiKey).collect();
            assert_eq!(keys.len(), 1, "{found:?}");
            assert!(
                keys[0].preview.starts_with("51 characters"),
                "a `{separator}` did not end the key: {}",
                keys[0].preview
            );
        }
    }

    /// A short word that begins `sk-`, 48 letters and digits after it that hold no marker (the
    /// length of other services' keys), a project key one character short, and a documented
    /// placeholder carrying the real prefix are each not a key of OpenAI's.
    #[test]
    fn a_short_sk_word_and_an_unmarked_run_are_not_an_openai_key() {
        let unmarked = format!("sk-{}", counted_off(48));
        let short = format!("sk-proj-{}", counted_off(123));
        let filler = format!("sk-proj-{}", "x".repeat(130));
        for line in [
            "pip install sk-learn scikit-image\n".to_string(),
            "the sk-ipped test was sk-ewed\n".to_string(),
            format!("TOKEN_NAME={unmarked}\n"),
            format!("{unmarked}\n"),
            format!("{short}\n"),
            format!("OPENAI_API_KEY={filler}\n"),
            "OPENAI_API_KEY=sk-proj-your-key-goes-here\n".to_string(),
        ] {
            let found: Vec<_> = scan(".env", &line, 1)
                .into_iter()
                .filter(|f| f.kind == Kind::OpenAiKey)
                .collect();
            assert!(found.is_empty(), "reported for {line:?}: {found:?}");
        }
    }

    /// A generated framework key carries no provider prefix, so the only thing that says what it
    /// is is the name beside it and how rare it looks. This is the case the clause is written
    /// about.
    #[test]
    fn a_generated_key_is_recognised_from_its_name_and_its_rarity() {
        let line = "SECRET_KEY_BASE=c8f1a0b4d2e6f7a9c3b5d8e0f2a4c6b8d1e3f5a7\n";
        let found = scan(".env", line, 1);
        assert_eq!(found.len(), 1, "got {found:?}");
        assert_eq!(found[0].kind, Kind::Assigned);
    }

    /// The shape creating a credential takes, and the one no layer read: a turn asked to finish
    /// setting a project up generates a key, and the file it writes *is* the key. There is no
    /// provider prefix to match and no name to the left of a separator to believe, so the value
    /// went into the tree with nothing found and nothing said.
    #[test]
    fn a_generated_key_standing_as_a_whole_file_is_recognised() {
        let found = scan(
            "config/master.key",
            "c8f1a0b4d2e6f7a9c3b5d8e0f2a4c6b8d1e3f5a7\n",
            1,
        );
        assert_eq!(found.len(), 1, "got {found:?}");
        assert_eq!(found[0].kind, Kind::Standalone);
        assert_eq!(found[0].line, 1);
    }

    /// What stands in for a name here is the file being nothing else. A rule that read a lone
    /// *line* instead would report the one bare token in a document full of them, which is a
    /// changelog, a list of hashes and half the fixtures in a test tree.
    #[test]
    fn a_rare_token_with_a_document_around_it_is_not_a_whole_file() {
        for text in [
            "# the key for this environment\nc8f1a0b4d2e6f7a9c3b5d8e0f2a4c6b8d1e3f5a7\n",
            "c8f1a0b4d2e6f7a9c3b5d8e0f2a4c6b8d1e3f5a7\nc8f1a0b4d2e6f7a9c3b5d8e0f2a4c6b9d1e3f5a7\n",
            "the key is c8f1a0b4d2e6f7a9c3b5d8e0f2a4c6b8d1e3f5a7\n",
        ] {
            assert!(scan("notes.md", text, 1).is_empty(), "reported: {text}");
        }
    }

    /// Blank lines around the value are the file as an editor leaves it, and a rule counting them
    /// as contents would read the commonest spelling of this file as a document.
    #[test]
    fn blank_lines_around_the_value_are_not_contents() {
        let found = scan(
            "master.key",
            "\n\nc8f1a0b4d2e6f7a9c3b5d8e0f2a4c6b8d1e3f5a7\n\n",
            1,
        );
        assert_eq!(found.len(), 1, "got {found:?}");
        assert_eq!(found[0].kind, Kind::Standalone);
        assert_eq!(found[0].line, 3, "a finding has to say where the value is");
    }

    /// Two layers reading the same value would report one key twice, and cut it differently:
    /// attribution compares fingerprints, so the same secret under two spellings is two
    /// credentials and the second is never excused by the file that already held it.
    #[test]
    fn a_provider_key_standing_alone_is_one_finding_and_not_two() {
        // A counted-off alphabet at the shape's declared minimum, as the fixtures above are.
        let key = "ghp_0123456789abcdefghijklmnopqrstuvwxyzAB"; // nosemgrep: generic.secrets.gitleaks.github-pat.github-pat
        let found = scan("token.txt", &format!("{key}\n"), 1);
        assert_eq!(found.len(), 1, "got {found:?}");
        assert_eq!(
            found[0].kind,
            Kind::GitHubToken,
            "the layer that says less about the value won"
        );
    }

    /// Nothing on the line says this value is a secret, only that the file holds one value. A
    /// commit id, a machine identifier and a digest are written exactly that way, so a turn
    /// refused outright for one of them would have no way to say otherwise, which is the reason
    /// the rarity layer is a question rather than a rule.
    #[test]
    fn a_value_standing_as_a_whole_file_is_a_question_and_not_a_rule() {
        let found = scan(
            "master.key",
            "c8f1a0b4d2e6f7a9c3b5d8e0f2a4c6b8d1e3f5a7\n",
            1,
        );
        let scanned = Scanned {
            authored: found,
            carried: Vec::new(),
            only_the_value: true,
        };
        assert!(scanned.refused().is_empty(), "refused without asking");
        assert_eq!(scanned.to_approve().len(), 1, "nobody was asked");
    }

    /// The difference between a credential copied into a document and one created as a file, which
    /// is what decides whether a turn is told to write a reference or told that nothing was
    /// created. Asked of the body, so a value another layer named answers it the same way.
    #[test]
    fn a_file_that_is_the_value_is_told_from_one_that_mentions_it() {
        let value = "c8f1a0b4d2e6f7a9c3b5d8e0f2a4c6b8d1e3f5a7";
        assert!(stands_alone(&format!("{value}\n")));
        assert!(!stands_alone(&format!("SECRET_KEY_BASE={value}\n")));
        assert!(!stands_alone(&format!("# generated\n{value}\n")));
        assert!(!stands_alone("a file of ordinary prose about nothing\n"));
    }

    /// A generated key written as a PEM file is the value and nothing else, so the refusal must
    /// tell the turn nothing was created rather than to put a reference in the file; and a key
    /// that is a padded base64 string has to be recognised at all.
    #[test]
    fn a_pem_file_and_a_padded_base64_key_are_the_whole_file() {
        let body = "MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC7VJTUt9Us8cKj\nMzEfYyjiWA4R4/M2bS1GB4t7NXp98C3SC6dVMvDuictGeurT8jNbvJZHtCSuYdJm\n";
        let pem = format!("-----BEGIN PRIVATE KEY-----\n{body}-----END PRIVATE KEY-----\n");
        assert!(stands_alone(&pem));
        assert!(!stands_alone(&format!("# server key\n{pem}")));
        assert!(!stands_alone(&format!("{pem}note: keep this safe\n")));
        let found = scan("certs/server.key", &pem, 1);
        assert!(
            found.iter().any(|f| f.kind == Kind::PrivateKey),
            "got {found:?}"
        );

        let padded = "k3Jx9Qm2vLp8Zt4Nw7Rb1Yc5Hd6Gf0AsDe8UiOa3Xy4=";
        assert_eq!(padded.len() % 4, 0);
        assert!(stands_alone(&format!("{padded}\n")));
        let found = scan("config/master.key", &format!("{padded}\n"), 1);
        assert_eq!(found.len(), 1, "got {found:?}");
        assert_eq!(found[0].kind, Kind::Standalone);
        // An assignment is not padding: the name is to the left of the separator.
        assert!(!stands_alone(&format!("KEY={padded}\n")));
        assert!(!stands_alone("k3Jx9Qm2vLp8Zt4Nw7Rb1Yc5Hd6Gf0AsDe8Ui===\n"));
        assert!(!stands_alone(
            "k3Jx9Qm2vLp8Zt4Nw7Rb1Yc5Hd6Gf0AsDe8UiOa3Xy4a=\n"
        ));
    }

    /// A configuration file naming the variable it wants set is the commonest thing in a tree,
    /// and a scan that refused a write of one would refuse most writes of configuration.
    #[test]
    fn a_name_with_a_stand_in_beside_it_is_not_a_secret() {
        for line in [
            "SECRET_KEY_BASE=changeme\n",
            "API_KEY=your-api-key-goes-here1\n",
            "DATABASE_PASSWORD=${DATABASE_PASSWORD}\n",
            "GITHUB_TOKEN=<your token here>\n",
            "SECRET_KEY_BASE=\n",
        ] {
            assert!(
                scan(".env", line, 1).is_empty(),
                "reported a stand-in: {line}"
            );
        }
    }

    /// Prose about credentials is what this repository's own documents are full of, and a rule
    /// reading the value rather than the name would report every one of them.
    #[test]
    fn a_keyword_in_the_value_rather_than_the_name_is_not_a_secret() {
        let line = "description: the deploy step needs a SECRET_KEY_BASE of 64 hex digits\n";
        assert!(scan("docs.md", line, 1).is_empty());
    }

    /// A link's text sits ahead of the colon its URL's scheme ends in. Read as `name: value`, the
    /// words of the link are a name holding PASSWORD and the rest of the URL is a value rare enough
    /// to believe, so a page linking to a password manager read as a page of passwords. The query
    /// string is there because skipping `://` alone moves the cut to its `=`, with the same words
    /// still ahead of it.
    #[test]
    fn a_link_whose_words_sound_like_a_secret_is_not_an_assignment() {
        for line in [
            "* [1password 8](https://blog.1password.com/git-commit-signing/)\n",
            "[Reset your password](https://accounts.google.com/signin/v2/recoveryidentifier)\n",
            "[1Password](https://1password.com/?utm_source=newsletter&utm_campaign=2024q3)\n",
        ] {
            let found = scan("notes.md", line, 1);
            assert!(found.is_empty(), "reported a link: {line:?}, got {found:?}");
        }
    }

    /// The name is the word directly before the separator, and the formats that put something
    /// ahead of that word still name a secret: a keyword, a quote, a list marker, an operator.
    #[test]
    fn a_name_is_the_word_before_its_separator_however_the_line_opens() {
        let value = "c8f1a0b4d2e6f7a9c3b5d8e0f2a4c6b8d1e3f5a7";
        for line in [
            format!("export SECRET_KEY_BASE={value}"),
            format!("  {{\"secret\": \"{value}\"}},"),
            format!("const API_KEY = \"{value}\";"),
            format!("- **Password**: {value}"),
            format!("TOKEN ?= {value}"),
            format!("spring.datasource.password={value}"),
            format!("run --password={value}"),
        ] {
            let found = scan("notes.md", &format!("{line}\n"), 1);
            assert!(
                found.iter().any(|f| f.kind == Kind::Assigned),
                "no secret found in {line:?}, got {found:?}"
            );
        }
    }

    /// A key is armoured across as many lines as it takes. Reported per line it would be a dozen
    /// findings for one key, and reflowing it would produce a dozen different ones.
    #[test]
    fn an_armoured_private_key_is_one_finding_over_its_whole_body() {
        let pem = armoured("RSA PRIVATE", &["MIIBOgIBAAJBAK7", "Z9fGh2kQ=="]);
        let found = scan("id_rsa", &pem, 1);
        assert_eq!(found.len(), 1, "got {found:?}");
        assert_eq!(found[0].kind, Kind::PrivateKey);
        assert_eq!(found[0].line, 1);
        assert_eq!(
            found[0].fingerprint,
            fingerprint(1, "MIIBOgIBAAJBAK7Z9fGh2kQ==")
        );
    }

    /// A public key is armoured the same way and is not a credential. A rule keyed on the armour
    /// alone would report every certificate in a tree.
    #[test]
    fn a_public_key_in_the_same_armour_is_not_a_finding() {
        let pem = armoured("PUBLIC", &["MIIBOgIBAAJBAK7"]);
        assert!(scan("id_rsa.pub", &pem, 1).is_empty());
    }

    /// A PEM block of a given kind, assembled rather than written out.
    ///
    /// A literal block of private key armour in this file is a hard-coded private key to every
    /// scanner that reads source, this repository's own included, and a fixture that has to be
    /// excused by each of them in turn is a fixture worth not writing. Assembled, the two tests
    /// above also differ in the one word that is the difference between them.
    fn armoured(kind: &str, body: &[&str]) -> String {
        let mut pem = format!("-----BEGIN {kind} KEY-----\n");
        for line in body {
            pem.push_str(line);
            pem.push('\n');
        }
        pem.push_str(&format!("-----END {kind} KEY-----\n"));
        pem
    }

    /// Where a finding is is half of what a person needs to act on one, and a line number counted
    /// from zero sends them to the line above it in every editor there is.
    #[test]
    fn a_finding_says_which_line_it_is_on_counted_from_one() {
        let text = "first\nsecond\nAKIAIOSFODNN7EXAMPLE\n";
        let found = scan("t.txt", text, 1);
        assert_eq!(found.len(), 1, "got {found:?}");
        assert_eq!(found[0].line, 3);
    }

    /// Everything a person is shown about a finding goes through this sentence, so the value
    /// leaking anywhere leaks here.
    #[test]
    fn nothing_a_finding_says_repeats_the_value() {
        let value = "c8f1a0b4d2e6f7a9c3b5d8e0f2a4c6b8d1e3f5a7";
        let found = scan(".env", &format!("SECRET_KEY_BASE={value}\n"), 1);
        let said = found[0].describe();
        assert!(!said.contains(value), "the value is in the record: {said}");
        for window in value.as_bytes().windows(8) {
            let piece = std::str::from_utf8(window).unwrap();
            assert!(!said.contains(piece), "{piece} of the value is in {said}");
        }
    }

    /// `pieces` joined. The encoded fixtures below are written in pieces shorter than a run the
    /// scan decodes, so this file holds none of them whole.
    fn glued(pieces: &[&str]) -> String {
        pieces.concat()
    }

    /// The tail of every encoding of `x>?` or `x?>` followed by the key, after its first four
    /// characters, in the pieces `glued` joins. Its characters are the same in both alphabets.
    const THE_KEY_ENCODED_AFTER_ITS_HEAD: [&str; 4] = ["QUtJQUlP", "U0ZPRE5O", "N0VYQU1Q", "TEU"];

    /// CRED-11: a run of base64 characters is read in either alphabet, padded or not. The heads
    /// differ in the sextets 62 and 63 (`+` and `/` against `-` and `_`), so a reader that knows
    /// one alphabet alone misses the key in the other and a reader that insists on the padding
    /// misses the unpadded forms. Each encoded line fingerprints as the plain key does.
    #[test]
    fn a_key_in_either_base64_alphabet_padded_or_not_is_found_as_the_key_is() {
        let plain = scan("t.txt", "the key is AKIAIOSFODNN7EXAMPLE\n", 7);
        assert_eq!(plain.len(), 1, "{plain:?}");
        for head in ["eD4/", "eD4_", "eD8+", "eD8-"] {
            for padding in ["=", ""] {
                let tail = glued(&THE_KEY_ENCODED_AFTER_ITS_HEAD);
                let encoded = format!("{head}{tail}{padding}");
                let found = scan("t.txt", &format!("Authorization: Basic {encoded}\n"), 7);
                assert_eq!(found.len(), 1, "{head}{padding}: {found:?}");
                assert_eq!(
                    found[0].fingerprint, plain[0].fingerprint,
                    "{head}{padding}: the finding is of another value than the key"
                );
            }
        }
    }

    /// CRED-11: a percent escape is read in either case of its hex digits, and a `+` or a sign
    /// is no digit. `%4b` and `%4B` both name `K`, and the finding is the key the escape spells.
    #[test]
    fn a_percent_escape_in_lower_or_upper_case_hex_is_read_as_the_byte_it_names() {
        let spelled = glued(&["AKIA", "KOSFODNN7", "EXAMPLE"]);
        let plain = scan("t.txt", &format!("the key is {spelled}\n"), 7);
        assert_eq!(plain.len(), 1, "{plain:?}");
        for escape in ["%4b", "%4B"] {
            let line = glued(&["https://h/?k=AKIA", escape, "OSFODNN7EXAMPLE\n"]);
            let found = scan("t.txt", &line, 7);
            assert_eq!(found.len(), 1, "{escape}: {found:?}");
            assert_eq!(found[0].fingerprint, plain[0].fingerprint, "{escape}");
        }
        assert_eq!(percent_decoded("a%4bb%4Bc").as_deref(), Some("aKbKc"));
        assert_eq!(percent_decoded("a%+4b"), None, "a sign is not a hex digit");
    }

    /// CRED-11: bytes that are not text are not a credential any layer reads, whichever encoding
    /// they arrive in. A percent escape of a byte that is not UTF-8 and a base64 run of high bytes
    /// decode to nothing, and so does a base64 run holding a control character other than
    /// whitespace; whitespace is kept.
    #[test]
    fn a_decoding_that_is_not_text_or_holds_a_control_byte_is_dropped() {
        assert_eq!(percent_decoded("a%ffb"), None);
        assert_eq!(percent_decoded("%c3%28"), None);
        assert_eq!(base64_decoded("//////////////////////////////8"), None);
        // `abcdefghijklm`, a control character, `nopqrstu`.
        let control = glued(&["YWJjZGVmZ2hp", "amtsbQFub3Bx", "cnN0dQ"]);
        assert_eq!(base64_decoded(&control), None);
        assert!(decoded_forms(&format!("x {control} y")).is_empty());
        // The same length with a newline in the place of the control character.
        let spaced = glued(&["YWJjZGVmZ2hp", "agprbG1ub3Bx", "cnN0"]);
        assert_eq!(
            base64_decoded(&spaced).as_deref(),
            Some("abcdefghij\nklmnopqrst")
        );
    }

    /// CRED-11: the edges of a run. Under twenty characters nothing is decoded and at twenty it
    /// is. A run of one to four characters decodes to what it can hold, a run one past a multiple
    /// of four holds no whole byte and is nothing, and a `%` cut off at the end of the text or
    /// followed by one digit, a non-digit or a multi-byte character is left as it is, with no read
    /// past the end of the text.
    #[test]
    fn a_run_or_an_escape_cut_short_is_read_as_far_as_it_goes_and_never_past_the_text() {
        assert!(decoded_forms("").is_empty());
        assert!(decoded_forms("%").is_empty());
        assert!(decoded_forms("YWJjZGVmZ2hpamtsbW4").is_empty());
        assert_eq!(
            decoded_forms("YWJjZGVmZ2hpamtsbW5v"),
            ["abcdefghijklmno".to_string()]
        );

        assert_eq!(base64_decoded("Q"), None);
        assert_eq!(base64_decoded("QQ").as_deref(), Some("A"));
        assert_eq!(base64_decoded("QUI").as_deref(), Some("AB"));
        assert_eq!(base64_decoded("QUJD").as_deref(), Some("ABC"));
        assert_eq!(base64_decoded("QUJDR"), None);
        assert_eq!(base64_decoded("QU=I"), None);

        for cut in [
            "abc%",
            "abc%4",
            "abc%g1",
            "abc%4g",
            "abc%\u{e9}",
            "%4\u{e9}",
        ] {
            assert_eq!(percent_decoded(cut), None, "{cut:?}");
        }
        assert_eq!(percent_decoded("abc%41").as_deref(), Some("abcA"));
        assert_eq!(percent_decoded("a%41%").as_deref(), Some("aA%"));
        assert_eq!(percent_decoded("a%41%4").as_deref(), Some("aA%4"));
        assert_eq!(percent_decoded("%%41").as_deref(), Some("%A"));
    }

    /// `bytes` as standard base64 with its padding.
    fn base64_of(bytes: &[u8]) -> String {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let word = chunk.iter().enumerate().fold(0u32, |word, (at, byte)| {
                word | (u32::from(*byte) << (16 - 8 * at))
            });
            for at in 0..4 {
                match at <= chunk.len() {
                    true => out.push(char::from(
                        ALPHABET[((word >> (18 - 6 * at)) & 63) as usize],
                    )),
                    false => out.push('='),
                }
            }
        }
        out
    }

    /// CRED-11, and the Known cost "Only two derived forms of a credential are read": the limit is
    /// pinned so a change to it is noticed. A line is decoded once, as percent escapes and as base64
    /// runs. The same key written as hex, as base64 of base64, as a percent escape of a percent
    /// escape, or split across two lines is not found. Each control writes the key one level deep
    /// in a form that is read, so the fixtures are ones the scan reaches and the misses are of the
    /// form and not of the key.
    ///
    /// If one of these starts to be found, the Known cost entry and the clause's words about two
    /// forms change with it, and this test is amended in the same commit.
    #[test]
    fn a_key_written_as_hex_twice_encoded_or_split_is_not_found() {
        let key = glued(&["AKIA", "IOSFODNN7", "EXAMPLE"]);
        let found = |text: String| scan("t.txt", &text, 7).len();

        // Controls: one level of base64 and of percent escapes is read.
        let once = base64_of(key.as_bytes());
        assert_eq!(found(format!("Authorization: Basic {once}\n")), 1);
        let escaped_once: String = key.bytes().map(|byte| format!("%{byte:02X}")).collect();
        assert_eq!(found(format!("https://h/?k={escaped_once}\n")), 1);

        // Hex.
        let hex: String = key.bytes().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(found(format!("the digest is {hex}\n")), 0, "hex");
        // An encoding of an encoding.
        let twice = base64_of(once.as_bytes());
        assert_eq!(
            found(format!("Authorization: Basic {twice}\n")),
            0,
            "base64 of base64"
        );
        let escaped_twice: String = escaped_once
            .bytes()
            .map(|byte| format!("%{byte:02X}"))
            .collect();
        assert_eq!(
            found(format!("https://h/?k={escaped_twice}\n")),
            0,
            "percent of percent"
        );
        // A key cut across two lines, which are read one at a time.
        let (head, tail) = key.split_at(11);
        assert_eq!(found(format!("first {head}\nsecond {tail}\n")), 0, "split");
    }

    /// CRED-18: the classifier reaches nothing outside the process. Asking a hosted model whether
    /// bytes are a credential, or trying a key against its issuer, needs a socket, a child
    /// process, a file or the environment, and none of those is a name this module can use
    /// without importing it or spelling the path out. The crate has no dependencies, so no
    /// library supplies one behind a name this scan does not contain.
    ///
    /// The one import that is not a hasher or a once-cell is Verus's prelude, which the contracts
    /// on the byte scanners need. It is behind `cfg(verus_keep_ghost)`, which only Verus sets, so
    /// a build compiles none of it and the scan still reaches nothing outside the process.
    ///
    /// Read off the module's own source, up to its tests, because the property is what the code
    /// can reach and an assertion over one scan's output cannot see a call that was never made.
    #[test]
    fn the_classifier_can_reach_nothing_outside_this_process() {
        let source = include_str!("credentials.rs");
        let code = source
            .split("#[cfg(test)]\nmod ")
            .next()
            .expect("a module has a beginning");

        let lines: Vec<&str> = code.lines().map(str::trim).collect();
        for (at, line) in lines.iter().enumerate() {
            if let Some(imported) = line.strip_prefix("use ") {
                let verus_prelude = imported == "vstd::prelude::*;"
                    && at > 0
                    && lines[at - 1] == "#[cfg(verus_keep_ghost)]";
                assert!(
                    imported.starts_with("std::hash::")
                        || imported.starts_with("std::sync::")
                        || verus_prelude,
                    "the classifier imports {imported}, which is not a hasher or a once-cell"
                );
            }
        }
        for reaching in [
            "std::net",
            "std::process",
            "std::fs",
            "std::env",
            "std::thread",
            "std::os",
            "extern crate",
        ] {
            assert!(
                !code.contains(reaching),
                "the classifier names {reaching}, which reaches outside this process"
            );
        }

        let manifest = include_str!("../Cargo.toml");
        let dependencies = manifest
            .split("[dependencies]")
            .nth(1)
            .expect("the manifest has a dependencies section")
            .split("\n[")
            .next()
            .unwrap_or_default();
        assert!(
            dependencies.trim().is_empty(),
            "the crate the classifier lives in gained a dependency:\n{dependencies}"
        );
    }
}
