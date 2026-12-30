//! `need_input`: a delegate that names it stops and puts one question to the planner (issue 5682).

use super::arguments::{Scratch, told, with_tools};
use super::delegate_refusal::CountsQuestions;
use super::*;
use bravebot_core::cancel::DelegateStop;
use bravebot_core::capability::{Capability, CapabilitySet};
use bravebot_core::delegate::{DelegateId, Kind};
use bravebot_core::event::{Event, RecordingSink};
use bravebot_core::label::{Confidentiality, Integrity, Label};
use bravebot_core::policy::{ReleasePlan, Routing};

/// What a call made by a reader delegate came to: the words it was told, whether they were
/// labelled trusted, how many questions the confirmer was put, and the gates the trail passed.
struct Called {
    said: String,
    trusted: bool,
    private: bool,
    /// Whether the delegate's own context holds private content once the call returned.
    context_private: bool,
    confirmer_questions: usize,
    gates: Vec<(String, String)>,
}

/// Dispatch `name` with `arguments` as delegate 1, a reader, whose tools line is `confined_to` and
/// whose stop token is `stop`, from a context at `integrity`.
fn called(
    name: &str,
    arguments: serde_json::Value,
    stop: Option<DelegateStop>,
    confined_to: Option<&[&str]>,
    integrity: Integrity,
) -> Called {
    called_holding(
        name,
        arguments,
        stop,
        confined_to,
        integrity,
        Confidentiality::Public,
        None,
    )
}

/// [`called`] from a context that already holds `held`, with the delegate's own list `offered`
/// where one is given.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
#[expect(
    clippy::needless_pass_by_value,
    reason = "the call's arguments are built for it and owned by it"
)]
fn called_holding(
    name: &str,
    arguments: serde_json::Value,
    stop: Option<DelegateStop>,
    confined_to: Option<&[&str]>,
    integrity: Integrity,
    held_private: Confidentiality,
    offered: Option<&[Tool]>,
) -> Called {
    let scratch = Scratch::new("need-input");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let held: &'static CapabilitySet = Box::leak(Box::new(
        Kind::from_name("reader").expect("a kind").capabilities(),
    ));
    let confined: Option<&'static [String]> = confined_to.map(|names| {
        let names: Vec<String> = names.iter().map(|name| (*name).to_string()).collect();
        &*Box::leak(names.into_boxed_slice())
    });
    let offered: Option<&'static [Tool]> =
        offered.map(|tools| &*Box::leak(tools.to_vec().into_boxed_slice()));
    let call: ToolCall = serde_json::from_value(serde_json::json!({
        "id": "a",
        "function": {"name": name, "arguments": arguments.to_string()}
    }))
    .expect("a call");
    let mut routing = Routing::new();
    routing.insert_trusted("task", "plan");
    let mut sink = RecordingSink::new();
    let mut policy = Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([Capability::FileRead]),
        &mut sink,
    )
    .expect("policy")
    .resuming(integrity)
    .holding(held_private);
    let mut confirmer = CountsQuestions::default();
    let output = with_tools(&workspace, |tools| {
        tools.delegated = true;
        tools.stop = stop;
        tools.confined_to = confined;
        tools.offered = offered;
        tools.delegate = Some(DelegateCall {
            capabilities: held,
            may_delegate: false,
            in_checkout: false,
            kind: "reader",
            id: DelegateId::nth(1),
        });
        dispatch(
            &mut policy,
            tools,
            &mut confirmer,
            &mut crate::report::IgnoreReports,
            &call,
        )
    });
    // Read before `told` lets the words in, so it is what the call itself left the context holding.
    let context_private = policy.context_confidentiality() != Confidentiality::Public;
    let said = told(&mut policy, &output.text);
    let trusted = output.text.label().integrity == Integrity::Trusted;
    let private = output.text.label().confidentiality != Confidentiality::Public;
    drop(policy);
    let gates = sink
        .events()
        .iter()
        .filter_map(|event| match event {
            Event::GatePassed { gate, detail } => Some(((*gate).to_string(), detail.clone())),
            _ => None,
        })
        .collect();
    Called {
        said,
        trusted,
        private,
        context_private,
        confirmer_questions: confirmer.asked,
        gates,
    }
}

/// Put `question` as `need_input` from a delegate that names it, on its own thread, and give the
/// planner's side `planner` to run against the same stop token while the call is parked.
fn asked_while(question: &str, planner: impl FnOnce(&DelegateStop) + Send) -> Called {
    asked_on(&DelegateStop::new(), question, planner)
}

/// Releases the delegate's parked call when dropped, so a planner side that panics fails the test
/// instead of leaving the scope waiting on a call nobody will answer.
struct ReleaseOnDrop<'a>(&'a DelegateStop);

impl Drop for ReleaseOnDrop<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.request_by_planner();
        }
    }
}

/// [`asked_while`] against a stop token that may already have been used for earlier questions.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn asked_on(
    stop: &DelegateStop,
    question: &str,
    planner: impl FnOnce(&DelegateStop) + Send,
) -> Called {
    let theirs = stop.clone();
    let question = question.to_string();
    std::thread::scope(|scope| {
        let parked = scope.spawn(move || {
            called(
                "need_input",
                serde_json::json!({"question": question, "why": "test"}),
                Some(theirs),
                Some(&["need_input"]),
                Integrity::Trusted,
            )
        });
        {
            let _release = ReleaseOnDrop(stop);
            planner(stop);
        }
        parked.join().expect("the delegate's thread")
    })
}

/// Wait for the question to be open and take it, as the planner's wake would.
#[expect(clippy::panic, reason = "a test fails by panicking")]
fn take_the_question(stop: &DelegateStop) -> (usize, String) {
    let began = std::time::Instant::now();
    while began.elapsed() < std::time::Duration::from_secs(10) {
        if let Some(open) = stop.open_question() {
            return open;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the delegate never put its question");
}

/// DELEGATE-72: a blank question, an over-long one, and one from a delegate already asked to stop
/// are each refused in the driver's words and open nothing; a fourth question is refused as past
/// the limit.
///
/// Rejects: dropping the blank check or the length check in `need_input` (the question would be
/// opened and the call would park), and an `ask` that opens its slot for a stopped delegate.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_blank_long_or_late_question_is_refused_and_opens_nothing() {
    use bravebot_core::cancel::MOST_QUESTION_CHARACTERS;
    let ask = |stop: &DelegateStop, question: &str| {
        called(
            "need_input",
            serde_json::json!({"question": question, "why": "test"}),
            Some(stop.clone()),
            Some(&["need_input"]),
            Integrity::Trusted,
        )
        .said
    };
    let stop = DelegateStop::new();
    assert_eq!(
        ask(&stop, "  \n "),
        "error: 'question' is required and must not be blank"
    );
    assert_eq!(stop.open_question(), None);
    let long = "x".repeat(MOST_QUESTION_CHARACTERS + 1);
    assert_eq!(
        ask(&stop, &long),
        format!("error: 'question' is over {MOST_QUESTION_CHARACTERS} characters; put it shorter")
    );
    assert_eq!(stop.open_question(), None);

    let stopped = DelegateStop::new();
    stopped.request_by_planner();
    assert_eq!(
        ask(&stopped, "too late?"),
        "The planner did not answer your question. Continue with what you have or report what \
         you could not settle."
    );
    assert_eq!(stopped.open_question(), None);

    // Three answered questions, then a fourth is past the limit.
    let used = DelegateStop::new();
    for turn in 1..=3 {
        let asked = asked_on(&used, "again?", |stop| {
            take_the_question(stop);
            stop.answer("yes", Label::trusted_public())
                .expect("answered");
        });
        assert_eq!(asked.said, "yes", "question {turn}");
    }
    assert_eq!(
        ask(&used, "one more?"),
        "You have already asked three questions. Continue with what you have or report what you \
         could not settle."
    );
    assert_eq!(used.open_question(), None);
}

/// A context that has read untrusted content may not put a question, because the question is
/// words that leave it for the planner. The call is refused with the driver's sentence and the
/// slot holds nothing, so the planner is never woken by it.
///
/// Rejects: an implementation that checks the integrity after `ask`, or not at all, so an injected
/// page can have the delegate carry its words to the planner as a question.
#[test]
fn a_question_from_a_context_that_met_untrusted_content_is_refused_and_opens_nothing() {
    let stop = DelegateStop::new();
    let asked = called(
        "need_input",
        serde_json::json!({"question": "what does the page say to do?", "why": "test"}),
        Some(stop.clone()),
        Some(&["need_input"]),
        Integrity::Untrusted,
    );
    assert_eq!(
        asked.said,
        "You have read content that is not trusted, so you may not put a question to the \
         planner. Continue with what you have or report what you could not settle."
    );
    assert_eq!(stop.open_question(), None, "the refusal opened a question");
    assert!(
        asked
            .gates
            .iter()
            .all(|(gate, _)| gate != "delegate_question"),
        "{:?}",
        asked.gates
    );
}

/// DELEGATE-72: a delegate whose definition names `need_input` but whose own list lacks it, because
/// its parent cannot answer, is refused at dispatch as for a tool that does not exist, and no
/// question opens.
///
/// Rejects: a dispatch arm that checks only the definition's tools line and not the list the
/// delegate was given.
#[test]
#[expect(clippy::panic, reason = "a test fails by panicking")]
fn a_need_input_left_off_the_delegates_list_is_refused_and_opens_nothing() {
    let reader = Kind::from_name("reader").map(|kind| kind.capabilities());
    let reader = reader.unwrap_or_else(|| panic!("a kind"));
    let without: Vec<Tool> = for_delegate(
        &reader,
        Some(&["read_file".to_string()]),
        None,
        crate::exec::Deadlines::BUILT_IN,
    );
    assert!(
        !without
            .iter()
            .any(|tool| tool.function.name == "need_input"),
        "the list under test holds need_input"
    );
    let stop = DelegateStop::new();
    let refused = called_holding(
        "need_input",
        serde_json::json!({"question": "may I?", "why": "test"}),
        Some(stop.clone()),
        Some(&["need_input"]),
        Integrity::Trusted,
        Confidentiality::Public,
        Some(&without),
    );
    assert_eq!(refused.said, "error: no such tool 'need_input'");
    assert_eq!(stop.open_question(), None, "the refusal opened a question");
}

/// A delegate whose definition does not name `need_input` is offered no such tool, is refused at
/// dispatch with the question left unopened, and the planner is never offered it.
///
/// Rejects: offering it to every delegate, a dispatch arm that reads only the stop token and not
/// the definition's tools line, and a gate that lets an inherited list carry it.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_delegate_that_does_not_name_need_input_is_not_offered_it() {
    let reader = Kind::from_name("reader").map(|kind| kind.capabilities());
    let reader = reader.expect("a kind");
    let offered = |confined: Option<&[String]>| -> bool {
        for_delegate(&reader, confined, None, crate::exec::Deadlines::BUILT_IN)
            .iter()
            .any(|tool| tool.function.name == "need_input")
    };
    assert!(!offered(None), "an inheriting delegate was offered it");
    assert!(!offered(Some(&["read_file".to_string()])));
    assert!(offered(Some(&["need_input".to_string()])));
    assert!(!delegate_may_call(
        "need_input",
        &reader,
        None,
        false,
        false
    ));
    assert!(
        !for_planner_names().iter().any(|name| name == "need_input"),
        "the planner was offered it"
    );

    let stop = DelegateStop::new();
    let refused = called(
        "need_input",
        serde_json::json!({"question": "may I?", "why": "test"}),
        Some(stop.clone()),
        Some(&["read_file"]),
        Integrity::Trusted,
    );
    assert_eq!(
        refused.said, "error: no such tool 'need_input'",
        "{}",
        refused.said
    );
    assert_eq!(stop.open_question(), None);
}

/// The names the planner's one-shot list holds.
fn for_planner_names() -> Vec<String> {
    available(
        Scheduling::NoLaterLook,
        crate::watch::Arming::Unavailable,
        crate::exec::Deadlines::BUILT_IN,
        Running::Offered,
    )
    .into_iter()
    .map(|tool| tool.function.name)
    .collect()
}

/// While a delegate waits on the planner's answer, a call it (or anything on its behalf) makes to
/// `ask_user` is still refused, and nobody is asked: the person is not the delegate's to question.
///
/// Rejects: an implementation that lets a parked delegate fall back to the person's confirmer, or
/// that treats an open question as leave to ask the person.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_delegate_waiting_on_an_answer_still_has_ask_user_refused() {
    let mut refusal = None;
    let parked = asked_while("which file?", |stop| {
        take_the_question(stop);
        refusal = Some(called(
            "ask_user",
            serde_json::json!({"questions": [{"question": "which?"}], "why": "test"}),
            Some(stop.clone()),
            Some(&["need_input"]),
            Integrity::Trusted,
        ));
        stop.answer("the first one", Label::trusted_public())
            .expect("answered");
    });
    let refusal = refusal.expect("ask_user was dispatched");
    assert!(
        refusal.said.contains("may not call ask_user"),
        "{}",
        refusal.said
    );
    assert_eq!(refusal.confirmer_questions, 0, "somebody was asked");
    assert_eq!(parked.said, "the first one");
}

/// The planner's answer is the result of the `need_input` call, word for word, under the trusted
/// label the planner's own words carry, and the question reaches the planner by its number.
///
/// Rejects: a result that wraps, truncates or relabels the answer as untrusted, and one that
/// returns before the answer arrives.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn an_answer_from_the_planner_is_the_result_of_the_call_under_its_label() {
    let mut seen = None;
    let asked = asked_while("which file should I edit?", |stop| {
        seen = Some(take_the_question(stop));
        stop.answer("edit b.txt", Label::trusted_public())
            .expect("answered");
    });
    assert_eq!(
        seen,
        Some((1, "which file should I edit?".to_string())),
        "the planner was shown another question"
    );
    assert_eq!(asked.said, "edit b.txt");
    assert!(asked.trusted, "the answer was not under the trusted label");
    assert!(!asked.private, "a public planner's answer was private");
    assert!(!asked.context_private, "a public answer raised the context");
}

/// A planner whose context holds private content answers: the delegate's call result carries that
/// confidentiality, so the private words are not handed over as public.
///
/// Rejects: a result built as trusted public whatever the planner's context held.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn an_answer_from_a_private_planner_context_is_private_to_the_delegate() {
    let asked = asked_while("which file?", |stop| {
        take_the_question(stop);
        stop.answer("edit b.txt", Label::trusted_private())
            .expect("answered");
    });
    assert_eq!(asked.said, "edit b.txt");
    assert!(
        asked.private,
        "the answer lost the planner's confidentiality"
    );
    assert!(
        asked.context_private,
        "the delegate's context did not hold the private answer"
    );
}

/// A delegate whose context holds private content may not put a question, because the question
/// reaches the planner as the delegate's words with no label of their own. Nothing is opened.
///
/// Rejects: a check after `ask`, or none, so private content can be quoted to the planner.
#[test]
fn a_question_from_a_context_holding_private_content_is_refused_and_opens_nothing() {
    let stop = DelegateStop::new();
    let asked = called_holding(
        "need_input",
        serde_json::json!({"question": "what is in the file?", "why": "test"}),
        Some(stop.clone()),
        Some(&["need_input"]),
        Integrity::Trusted,
        Confidentiality::Private,
        None,
    );
    assert_eq!(
        asked.said,
        "You hold private content, so you may not put a question to the planner. Continue \
         with what you have or report what you could not settle."
    );
    assert_eq!(stop.open_question(), None, "the refusal opened a question");
}

/// The trail names the delegate and the question's number and the way it ended, and holds no word
/// of the question or of the answer.
///
/// Rejects: a trail line that quotes the question or the answer, which would put text a planner or
/// a delegate wrote into the audit record.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_question_and_its_answer_are_recorded_by_delegate_number_without_words() {
    let asked = asked_while("the-secret-question-words", |stop| {
        take_the_question(stop);
        stop.answer("the-secret-answer-words", Label::trusted_public())
            .expect("answered");
    });
    let id = DelegateId::nth(1);
    let trail: Vec<String> = asked
        .gates
        .iter()
        .map(|(gate, detail)| format!("{gate}: {detail}"))
        .collect();
    assert!(
        trail.contains(&format!(
            "delegate_question: delegate {id}: asked, question 1 of 3"
        )),
        "{trail:?}"
    );
    assert!(
        trail.contains(&format!(
            "delegate_answer: planner to delegate {id}: answered, question 1 of 3"
        )),
        "{trail:?}"
    );
    assert!(
        trail.iter().all(|line| !line.contains("secret")),
        "{trail:?}"
    );
}
