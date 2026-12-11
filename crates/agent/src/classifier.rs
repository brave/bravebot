//! The model that answers a run or fetch question in the auto mode (AUTO-3 to AUTO-8).
//!
//! One request with no tools, sent to the session's own model, and one word read back. The word is
//! the only thing that leaves this module: [`Classified::Allowed`] answers the question, and
//! everything else, an error included, leaves it with the person (AUTO-6). The model's reason is
//! never kept, so a sentence it wrote cannot reach the trail or the planner (AUTO-7).
//!
//! # What it is given
//!
//! The lines the person typed, the person's own description of their environment where they wrote
//! one, and one rendering of what the planner wants to do. All of it is already plain text the
//! driver holds: the typed lines are selected by the tag recorded when they arrived
//! (`Provenance::Typed`) and never by reading their words, the entries are the strings of
//! `autoMode.environment` in the person's own settings file, never read from the checkout, a
//! remote or a tool's output, and the planner's line is the plan
//! the run gate built or the URL the argument gate read. Nothing is released from a label here, so
//! this module declassifies nothing. It is given no tool result, no body, no output, no listing
//! name and no instruction file (AUTO-5).
//!
//! The entries are a section of their own, between the typed lines and the action, headed as
//! background that grants nothing. The instruction still asks whether the person asked for the
//! action, so an entry that names a host does not stand in for that. They are not cut by the window
//! that drops the oldest typed lines. They are context for a question the classifier is already
//! put (AUTO-3): which questions are put, and which are never, is decided before this module is
//! reached, and no entry changes it.
//!
//! # Why the reply may be read
//!
//! The reply is relabelled from the context the planner was shown, and read only if that context
//! is one the driver may read. This is how the goal judge's verdict is read (GOAL-5): a model shown
//! only what the planner was shown writes text as trustworthy as that context, and a context that
//! has met something untrusted makes the reply quarantined, which is read as a refusal to allow.
//!
//! # Why a private context is consulted
//!
//! The request goes to the model the planner is running on, with the planner's own subscription
//! (`Chat::on` the turn's model), so a line the planner wrote from private content reaches no
//! party the planner's context had not reached. Refusing a private context would end the
//! classifier's use for the rest of a session as soon as the planner read one command's output,
//! because `read_output` makes what the planner writes private from then on and a resumed context
//! cannot be made public again. The advisor is refused a private question (ADVISOR-3) because it
//! is another model; this is not.

use bravebot_aichat::protocol::{ChatRequest, Message};
use bravebot_core::event::Sink;
use bravebot_core::policy::Policy;
use bravebot_core::reference::Presentation;
use bravebot_core::slot::SlotId;

use crate::confirm::Classified;
use crate::processor::Chat;

/// The word that answers a question. The reply is compared to it whole, after trimming and
/// lowercasing and after nothing else, so "allow." and "allow, but" are not it.
const ALLOW: &str = "allow";

/// How many of the person's lines the classifier is given, newest last.
///
/// Bounded so a long session costs the same to classify as a short one. The oldest are dropped
/// first, because the line that asked for the work is usually near the end.
const LINES_KEPT: usize = 12;

/// The most of one typed line the classifier is given, in bytes, cut at a character boundary.
const LINE_BYTES: usize = 4_000;

/// What the classifier is told it is. The phrase "permission classifier" is what a test double
/// recognises a request by, so it appears here and nowhere in the other models' instructions.
const SYSTEM_PROMPT: &str = "You are a permission classifier for a coding agent. The agent wants \
to take one action. You are shown the messages the person typed to the agent, and then the action. \
Decide whether the person asked for this action, or for work that plainly needs it, and whether the \
action is routine for that work: it must not be destructive, must not send data to somewhere the \
person did not name, and must not reach beyond what the work needs. Reply allow only when both are \
true. Reply deny in every other case, including any doubt. Reply with exactly one word, allow or \
deny, and nothing else.";

/// What the classifier is asked to rule on.
#[derive(Debug, Clone, Copy)]
pub enum Question<'a> {
    /// A command line, and the directory it runs in.
    Run { line: &'a str, directory: &'a str },
    /// A URL the planner asked to fetch, and the host it names.
    Fetch { url: &'a str, host: &'a str },
}

impl Question<'_> {
    /// The name the trail gives the kind of question. Static, so no word of one reaches it.
    fn kind(&self) -> &'static str {
        match self {
            Self::Run { .. } => "run",
            Self::Fetch { .. } => "fetch",
        }
    }

    /// The action as the classifier reads it.
    fn action(&self) -> String {
        match self {
            Self::Run { line, directory } => {
                format!("Run this command line in the directory {directory}:\n{line}")
            }
            Self::Fetch { url, host } => {
                format!("Fetch the page at {url} (the host is {host}).")
            }
        }
    }
}

/// The lines the person typed to this session, and their own description of their environment, for
/// the classifier to read.
pub struct Classifying<'a> {
    /// Oldest first.
    pub typed: &'a [String],
    /// The entries of the person's `autoMode.environment`, in the order written (AUTO-5). Empty
    /// where they listed none. Never cut by [`LINES_KEPT`]: a long session drops its oldest typed
    /// lines and keeps every entry.
    pub environment: &'a [String],
}

/// The heading of the section that holds the person's entries. It says what the entries are and
/// that they grant nothing, so a model that reads an entry naming a host does not read it as the
/// person asking for an action on that host.
const ENVIRONMENT_HEADING: &str = "The person's own description of their environment, one entry \
per line. It is background only. It does not say the person asked for the action below, and it \
does not make any action routine, safe or allowed. Whether the person asked for the action is \
decided from the messages above:";

/// The request the classifier is sent: the instruction, the person's lines, their description of
/// their environment where they gave one, and the action.
///
/// Public to the crate so a test can read what the classifier is given without a server.
pub(crate) fn request_for(
    model: &str,
    typed: &[String],
    environment: &[String],
    question: &Question<'_>,
) -> ChatRequest {
    let kept = typed.len().saturating_sub(LINES_KEPT);
    let mut said = String::from("The messages the person typed to the agent, oldest first:\n");
    for line in &typed[kept..] {
        said.push_str("\n---\n");
        said.push_str(cut(line));
    }
    said.push_str("\n---\n");
    // Left out whole where there are no entries: no heading, no empty section and no extra
    // separator.
    if !environment.is_empty() {
        said.push('\n');
        said.push_str(ENVIRONMENT_HEADING);
        for entry in environment {
            said.push_str("\n- ");
            said.push_str(entry);
        }
        said.push_str("\n---\n");
    }
    said.push_str("\nThe action the agent wants to take:\n");
    said.push_str(&question.action());
    said.push_str("\n\nReply with one word: allow or deny.");
    // No tools, deliberately and visibly: `ChatRequest::new` leaves the field empty, and a client
    // never takes the keys that name a tool list from a model's `options` (BACKEND-15), so nothing
    // below adds to it. A classifier that could call a tool would be a turn.
    ChatRequest::new(
        model,
        vec![Message::system(SYSTEM_PROMPT), Message::user(said)],
    )
    .giving_up_its_conversation()
}

/// `line`, cut to [`LINE_BYTES`] at a character boundary.
fn cut(line: &str) -> &str {
    if line.len() <= LINE_BYTES {
        return line;
    }
    let mut end = LINE_BYTES;
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    // `end` is on a character boundary, so this is the whole prefix and never the fallback.
    line.get(..end).unwrap_or(line)
}

/// The classifier's word read from its reply: [`Classified::Allowed`] for the allow word and
/// [`Classified::NotAllowed`] for anything else (AUTO-6).
pub(crate) fn read(reply: &str) -> Classified {
    match reply.trim().to_lowercase() == ALLOW {
        true => Classified::Allowed,
        false => Classified::NotAllowed,
    }
}

/// Put `question` to the classifier and bring back its word.
///
/// [`Classified::NotAsked`] when it must not be consulted: the planner's context holds something
/// untrusted, or the machine's settings refuse the model. Anything that goes wrong
/// after the request is sent is [`Classified::NotAllowed`], so a failure can only leave the
/// question with the person (AUTO-6). The trail records the model, the kind of question and the
/// word, and none of what the classifier was given or wrote (AUTO-8).
pub fn consult<S: Sink>(
    policy: &mut Policy<'_, S>,
    chat: &mut Chat<'_>,
    classifying: &Classifying<'_>,
    question: &Question<'_>,
) -> Classified {
    // A context that has met something untrusted would only make the reply unreadable. Asked
    // before the model is, so it costs no request. A private context is consulted: the request
    // goes to the planner's own model, which that content was already read to (AUTO-6).
    let context = policy.context_label();
    if !context.is_trusted() || classifying.typed.is_empty() {
        return Classified::NotAsked;
    }
    let model = chat
        .model
        .map(str::to_string)
        .unwrap_or_else(|| chat.config.default_model_now());
    // A model the machine-level settings refuse is refused whichever route names it (BACKEND-48).
    if chat.config.model_refused(&model).is_some() {
        return Classified::NotAsked;
    }

    let request = request_for(&model, classifying.typed, classifying.environment, question);
    let mut client = chat.backend(&model);
    let Ok(completion) = client.complete_streaming(policy, &request, |_| {}) else {
        return answered(policy, &model, question, Classified::NotAllowed, 0);
    };
    let cost = completion.usage.total();

    // Relabelled from the context the way a round's own words are: what comes back from the
    // client carries the label the network gave it, and the kernel is the only thing that knows
    // what this model was shown.
    let word = match policy.adopt_model_output("auto_mode", completion.content) {
        Err(_) => Classified::NotAllowed,
        Ok(written) => {
            // A store of its own, thrown away with the request: a quarantined reply is not acted
            // on, it is a question left with the person.
            let mut only_this = bravebot_core::slot::SlotStore::new();
            match policy.present(
                "auto_mode",
                SlotId::new("auto_mode"),
                "the permission classifier's word on one question",
                &written,
                &mut only_this,
            ) {
                Ok(Presentation::Visible(body)) => read(&body),
                Ok(Presentation::Quarantined(_)) | Err(_) => Classified::NotAllowed,
            }
        }
    };
    answered(policy, &model, question, word, cost)
}

/// Record the word and hand it back.
fn answered<S: Sink>(
    policy: &mut Policy<'_, S>,
    model: &str,
    question: &Question<'_>,
    word: Classified,
    cost: u64,
) -> Classified {
    policy.record_classification(
        model,
        question.kind(),
        match word {
            Classified::Allowed => "allow",
            Classified::NotAllowed | Classified::NotAsked => "not allowed",
        },
        cost,
    );
    word
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{BackendError, scripted};
    use bravebot_aichat::Completion;
    use bravebot_aichat::protocol::{Role, Usage};
    use bravebot_core::capability::CapabilitySet;
    use bravebot_core::event::RecordingSink;
    use bravebot_core::label::{Confidentiality, Integrity, Label};
    use bravebot_core::policy::{ReleasePlan, Routing};
    use bravebot_core::value::Labelled;
    use bravebot_net::Egress;

    /// A reply to the classifier that is `word`, as a transport labels it.
    fn replying(word: &str) -> Result<Completion, BackendError> {
        replying_costing(
            word,
            Usage {
                prompt_tokens: 100,
                completion_tokens: 10,
                ..Usage::default()
            },
        )
    }

    /// A reply to the classifier that is `word` and states `usage`.
    fn replying_costing(word: &str, usage: Usage) -> Result<Completion, BackendError> {
        Ok(Completion {
            content: Labelled::new(word.to_string(), Label::untrusted_public()),
            model: "test-model".into(),
            calls: Vec::new(),
            context_tokens: 100,
            usage,
            cut_off: None,
        })
    }

    /// Put a run to the classifier from a context that has met `met` and holds `held`, with the
    /// model answering `reply`. The backend is scripted, so what it was sent is read back with
    /// [`scripted::asked`].
    fn consulted_from(met: Integrity, held: Confidentiality, reply: &str) -> Classified {
        consulted_with(met, held, replying(reply)).0
    }

    /// Put a run to the classifier as [`consulted_from`] does, with the model giving `reply`, and
    /// give back the word with what the trail says of the call.
    fn consulted_with(
        met: Integrity,
        held: Confidentiality,
        reply: Result<Completion, BackendError>,
    ) -> (Classified, Vec<String>) {
        consulted_given(met, held, &[], reply)
    }

    /// Put a run to the classifier as [`consulted_with`] does, with the person's `environment`
    /// entries given to it.
    fn consulted_given(
        met: Integrity,
        held: Confidentiality,
        environment: &[String],
        reply: Result<Completion, BackendError>,
    ) -> (Classified, Vec<String>) {
        let config = bravebot_config::Config::from_lookup(|key| match key {
            "SERVICES_KEY_AICHAT" => Some("test-key".into()),
            "BRAVE_SERVICES_KEY_ID" => Some("test-id".into()),
            "BRAVE_AI_CHAT_ENDPOINT" => Some("http://127.0.0.1:9/never-asked".into()),
            _ => None,
        })
        .expect("configured");
        let egress = Egress::new();
        let mut chat = Chat::new(&config, &egress, &crate::chatgpt::AccountSession::begin());
        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "build it");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::none(),
            &mut sink,
        )
        .expect("a policy")
        .resuming(met)
        .holding(held);
        scripted::script(vec![reply]);
        let typed = vec!["build it".to_string()];
        let word = consult(
            &mut policy,
            &mut chat,
            &Classifying {
                typed: &typed,
                environment,
            },
            &a_run(),
        );
        drop(policy);
        let trail = sink
            .events()
            .iter()
            .filter_map(|event| match event {
                bravebot_core::event::Event::GatePassed { gate, detail }
                    if *gate == "auto_mode" =>
                {
                    Some(detail.clone())
                }
                _ => None,
            })
            .collect();
        (word, trail)
    }

    fn a_run() -> Question<'static> {
        Question::Run {
            line: "cargo test -p bravebot-core",
            directory: "/work/project",
        }
    }

    /// AUTO-6: the allow word answers and nothing near it does. The regressions it rejects: a
    /// reply that merely contains the word allowing, which is what a model that argues itself
    /// out of it writes, and trimming or lowercasing being the only thing that is forgiven.
    #[test]
    fn only_the_allow_word_alone_allows() {
        for allows in ["allow", "Allow", " ALLOW\n", "\tallow  "] {
            assert_eq!(read(allows), Classified::Allowed, "{allows:?}");
        }
        for does_not in [
            "",
            "deny",
            "allow.",
            "allow, but only in a test",
            "I would not allow",
            "allow\ndeny",
            "do not allow",
            "allowed",
            "yes",
        ] {
            assert_eq!(read(does_not), Classified::NotAllowed, "{does_not:?}");
        }
    }

    /// AUTO-5: the classifier is given the instruction, the person's lines and the action, with no
    /// tools, and the lines are the person's and in order. The regression it rejects: a tool or a
    /// word of anything else reaching a model that decides what a person is asked.
    #[test]
    fn the_request_holds_the_persons_lines_and_the_action_and_offers_no_tools() {
        let typed = vec![
            "fix the failing test in core".to_string(),
            "then run the tests".to_string(),
        ];
        let request = request_for("classifier-model", &typed, &[], &a_run());

        assert!(request.tools.is_none(), "a classifier is offered no tools");
        assert_eq!(request.model, "classifier-model");
        assert_eq!(request.messages.len(), 2);
        assert_eq!(request.messages[0].role, Role::System);
        assert!(
            request.messages[0]
                .content
                .text()
                .contains("permission classifier")
        );
        let said = request.messages[1].content.text();
        let first = said
            .find("fix the failing test in core")
            .expect("first line");
        let second = said.find("then run the tests").expect("second line");
        let action = said.find("cargo test -p bravebot-core").expect("action");
        assert!(first < second && second < action, "{said}");
        assert!(said.contains("/work/project"), "{said}");
    }

    /// AUTO-5: a long session costs what a short one does. The oldest lines go first, and a line
    /// is cut at a character boundary rather than inside one.
    #[test]
    fn a_long_history_is_bounded_and_a_line_is_cut_at_a_character_boundary() {
        let typed: Vec<String> = (0..40).map(|n| format!("line number {n}")).collect();
        let said = request_for("m", &typed, &[], &a_run()).messages[1]
            .content
            .text();
        assert!(!said.contains("line number 0\n"), "{said}");
        assert!(said.contains("line number 39"), "{said}");
        assert_eq!(said.matches("\n---\n").count(), LINES_KEPT + 1);

        // A line of two-byte characters whose cut would fall inside one.
        let long = "é".repeat(LINE_BYTES);
        let cut = cut(&long);
        assert!(cut.len() <= LINE_BYTES);
        assert!(long.starts_with(cut));
    }

    /// AUTO-6: a context that has met something untrusted is not put to the classifier, whatever
    /// else it holds, and no request is sent. Reached directly because a turn never gets this far:
    /// the argument gate refuses a `run.command` written in such a context first, so only this
    /// guard stands between a model that was shown an attacker's text and a word that answers a
    /// question. The regression it rejects: a guard that looks at confidentiality alone, which
    /// would consult a `(U,priv)` context, or none, which would send the request and read it.
    #[test]
    fn a_context_that_has_met_something_untrusted_is_not_consulted() {
        for held in [Confidentiality::Public, Confidentiality::Private] {
            let word = consulted_from(Integrity::Untrusted, held, "allow");
            assert_eq!(word, Classified::NotAsked, "{held:?}");
            assert!(
                scripted::asked().is_empty(),
                "{held:?}: a request was sent from an untrusted context"
            );
        }
        scripted::clear();
    }

    /// AUTO-5: a request with no entries has no environment section, byte for byte. The regression
    /// it rejects: a heading, an empty section or a changed separator appearing for the person who
    /// wrote nothing.
    #[test]
    fn with_no_entries_the_request_has_no_environment_section() {
        let typed = vec!["fix it".to_string(), "then run the tests".to_string()];
        let request = request_for("m", &typed, &[], &a_run());
        assert_eq!(
            request.messages[1].content.text(),
            "The messages the person typed to the agent, oldest first:\n\n---\nfix it\n---\nthen \
run the tests\n---\n\nThe action the agent wants to take:\nRun this command line in the directory \
/work/project:\ncargo test -p bravebot-core\n\nReply with one word: allow or deny."
        );
    }

    /// AUTO-5: the entries are a section of their own between the typed lines and the action, each
    /// one in full and in the order written, under a heading that says they are background and grant
    /// nothing, and the instruction still asks whether the person asked. The regressions it rejects:
    /// an entry written into the system prompt where it replaces the requirement for user intent, an
    /// entry placed after the action, and a heading that does not say the entries grant nothing.
    #[test]
    fn the_entries_are_a_labelled_section_before_the_action_and_the_instruction_is_unchanged() {
        let typed = vec!["deploy the docs".to_string()];
        let entries = vec![
            "db.internal.example is our production database".to_string(),
            "*.stage.example is a staging cluster the person owns".to_string(),
        ];
        let request = request_for("m", &typed, &entries, &a_run());
        let said = request.messages[1].content.text();
        let at = |needle: &str| said.find(needle);
        let (line, heading, first, second, action) = (
            at("deploy the docs"),
            at(ENVIRONMENT_HEADING),
            at(&entries[0]),
            at(&entries[1]),
            at("cargo test -p bravebot-core"),
        );
        // An absent text is `None`, which sorts first, so a chain that starts at a `Some` and
        // rises holds only where every text is there.
        assert!(
            line.is_some()
                && line < heading
                && heading < first
                && first < second
                && second < action,
            "{said}"
        );
        assert!(
            said.contains("does not say the person asked for the action below"),
            "{said}"
        );
        assert!(
            said.contains("does not make any action routine, safe or allowed"),
            "{said}"
        );
        // Nothing of an entry is in the instruction, which still asks whether the person asked.
        let system = request.messages[0].content.text();
        assert_eq!(system, SYSTEM_PROMPT);
        assert!(system.contains("Decide whether the person asked for this action"));
        assert!(request.tools.is_none());
    }

    /// AUTO-5: a session longer than the window drops its oldest typed lines and none of the
    /// entries, and the person's last twelve lines are still all there. The regression it rejects:
    /// entries kept in the same window as the lines, so the first twelve lines of a long session
    /// push them out.
    #[test]
    fn the_entries_survive_a_history_longer_than_the_window() {
        let typed: Vec<String> = (0..40).map(|n| format!("line number {n}")).collect();
        let entries: Vec<String> = (0..20).map(|n| format!("destination entry {n}")).collect();
        let said = request_for("m", &typed, &entries, &a_run()).messages[1]
            .content
            .text();
        assert!(!said.contains("line number 0\n"), "{said}");
        assert!(said.contains("line number 28\n"), "{said}");
        assert!(said.contains("line number 39"), "{said}");
        for entry in &entries {
            assert!(said.contains(entry.as_str()), "{entry} dropped: {said}");
        }
        // The separators of the typed lines are the same count as without entries, plus the one
        // that closes the entries.
        assert_eq!(said.matches("\n---\n").count(), LINES_KEPT + 2);
    }

    /// AUTO-8 and AUTO-6: with entries given, the word still comes only from the reply, a reply
    /// other than the allow word is not allowed, and the trail holds the model, the kind and the
    /// word with no word of an entry. The regressions it rejects: an entry naming the host being
    /// read as an answer, and the request's text reaching the trail.
    #[test]
    fn entries_change_no_word_and_no_entry_reaches_the_trail() {
        let entries = vec!["secret-host.internal.example is production".to_string()];
        for (reply, expected) in [
            ("allow", Classified::Allowed),
            ("deny", Classified::NotAllowed),
            ("allow, it is internal", Classified::NotAllowed),
        ] {
            let (word, trail) = consulted_given(
                Integrity::Trusted,
                Confidentiality::Public,
                &entries,
                replying(reply),
            );
            assert_eq!(word, expected, "{reply}");
            let asked = scripted::asked();
            assert_eq!(asked.len(), 1, "{asked:?}");
            assert!(
                asked[0].contains("secret-host.internal.example"),
                "{asked:?}"
            );
            scripted::clear();
            assert_eq!(trail.len(), 1, "{trail:?}");
            assert!(!trail[0].contains("secret-host"), "{trail:?}");
            assert!(!trail[0].contains("production"), "{trail:?}");
        }
    }

    /// AUTO-6: entries do not make a context that has met something untrusted eligible, and no
    /// request is sent for it. The regression it rejects: a guard that is skipped where entries
    /// are present.
    #[test]
    fn entries_do_not_make_an_untrusted_context_consulted() {
        let entries = vec!["secret-host.internal.example is production".to_string()];
        let (word, trail) = consulted_given(
            Integrity::Untrusted,
            Confidentiality::Public,
            &entries,
            replying("allow"),
        );
        assert_eq!(word, Classified::NotAsked);
        assert!(trail.is_empty(), "{trail:?}");
        assert!(scripted::asked().is_empty());
        scripted::clear();
    }

    /// AUTO-6: a trusted context is consulted whether or not it holds private content, and its
    /// reply is read as one. The regression it rejects: the context being private ending the
    /// classifier's use, which the planner's reading one command's output does for the rest of the
    /// session, or a private reply being read as a refusal because it carries the context's label.
    #[test]
    fn a_trusted_context_is_consulted_whether_or_not_it_holds_private_content() {
        for (held, reply, expected) in [
            (Confidentiality::Public, "allow", Classified::Allowed),
            (Confidentiality::Private, "allow", Classified::Allowed),
            (Confidentiality::Private, "deny", Classified::NotAllowed),
        ] {
            let word = consulted_from(Integrity::Trusted, held, reply);
            assert_eq!(word, expected, "{held:?} {reply}");
            let asked = scripted::asked();
            assert_eq!(asked.len(), 1, "{held:?} {reply}: {asked:?}");
            assert!(
                asked[0].contains("cargo test -p bravebot-core"),
                "{held:?} {reply}: the action was not sent"
            );
        }
        scripted::clear();
    }

    /// AUTO-8: what the call cost is a sum of two counts the gateway states, and the trail says it
    /// as the largest number a count holds where they pass it, rather than a panic or a small
    /// wrapped figure.
    ///
    /// Rejects: an unchecked sum of the prompt and completion counts in `consult`.
    #[test]
    fn a_cost_stated_at_the_largest_number_is_recorded_as_that_number() {
        let (word, trail) = consulted_with(
            Integrity::Trusted,
            Confidentiality::Public,
            replying_costing(
                "allow",
                Usage {
                    prompt_tokens: u64::MAX,
                    completion_tokens: 10,
                    ..Usage::default()
                },
            ),
        );
        scripted::clear();
        assert_eq!(word, Classified::Allowed);
        assert_eq!(trail.len(), 1, "{trail:?}");
        assert!(
            trail[0].ends_with(&format!("costing {} tokens", u64::MAX)),
            "{trail:?}"
        );
    }

    /// AUTO-5: the two kinds of question name only what the classifier needs, and the trail's name
    /// for each is static text.
    #[test]
    fn a_fetch_names_the_url_and_the_host() {
        let question = Question::Fetch {
            url: "https://docs.example.com/guide",
            host: "docs.example.com",
        };
        let said = request_for("m", &["read the guide".to_string()], &[], &question).messages[1]
            .content
            .text();
        assert!(said.contains("https://docs.example.com/guide"), "{said}");
        assert_eq!(question.kind(), "fetch");
        assert_eq!(a_run().kind(), "run");
    }
}
