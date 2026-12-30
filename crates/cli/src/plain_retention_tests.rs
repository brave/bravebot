use super::*;
#[path = "plain_test_endpoint.rs"]
mod endpoint;

// The CLI integration tests use owned directories under target/test-scratch too.
struct Scratch(std::path::PathBuf);
impl Scratch {
    fn new(name: &str) -> Self {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-scratch")
            .join(name);
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }
    fn path(&self) -> &std::path::Path {
        &self.0
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn running<'a>(config: &'a Config, workspace: &'a Workspace, trust: TrustStore) -> Running<'a> {
    Running {
        config,
        workspace,
        answers: Answers::opening(trust, TrustedPrograms::new(), ()),
        egress: bravebot_net::Egress::new(),
        permissions: Default::default(),
        mode: bravebot_agent::PermissionMode::default(),
        attribution: Default::default(),
        prompts: Default::default(),
        output_cap: None,
        download_cap: None,
        deadlines: bravebot_agent::exec::Deadlines::BUILT_IN,
        agent: None,
        model: None,
        in_force: config.default_model.clone(),
        reads_effort: false,
        service_tier_told: Vec::new(),
        effort: None,
        account: bravebot_agent::chatgpt::AccountSession::begin_with(None),
        complained: None,
        home: None,
        profile: None,
        conversation: Default::default(),
        mcp: None,
        beside: None,
        inbox: None,
        courier: None,
        auto_vetting: false,
        quarantine_off: false,
        kept: None,
        injected_facts: Default::default(),
        loaded_tools: Vec::new(),
        event_read: None,
    }
}

/// A plain session continues after a returned error and must not reuse its pre-write grant.
#[test]
fn failed_plain_turn_excludes_replacement_from_the_next_request() {
    for success in [false, true] {
        const SENTINEL: &str = "This is untrusted replacement text number 47291.";
        let directory = Scratch::new("plain-retention-files");
        let workspace = Workspace::new(directory.path()).unwrap();
        std::fs::write(directory.path().join("source.txt"), SENTINEL).unwrap();
        std::fs::write(directory.path().join("target.txt"), "original").unwrap();
        let mut trust = TrustStore::new(workspace.root());
        trust.trust(".");
        trust.distrust("source.txt");
        let (config, requests, server) = endpoint::endpoint(vec![
            endpoint::tool("read_file", r#"{"path":"source.txt"}"#),
            endpoint::tool(
                "write_file",
                r#"{"path":"target.txt","contents_ref":"ref:1"}"#,
            ),
            if success {
                endpoint::answer()
            } else {
                "fail".into()
            },
            endpoint::tool("read_file", r#"{"path":"target.txt"}"#),
            endpoint::answer(),
        ]);
        let mut session = running(&config, &workspace, trust);
        let said = session.take("copy", &mut bravebot_agent::confirm::ApproveWrites);
        assert_eq!(said.failure.is_none(), success);
        assert_eq!(
            std::fs::read_to_string(directory.path().join("target.txt")).unwrap(),
            SENTINEL
        );
        let next = session.take("read", &mut bravebot_agent::confirm::ApproveWrites);
        assert!(next.failure.is_none());
        server.join().unwrap();
        let sent: Vec<_> = requests.try_iter().collect();
        assert_eq!(sent.len(), 5);
        assert!(
            !sent[4].contains(SENTINEL),
            "replacement reached the next planner request"
        );
        assert_eq!(
            session.answers.trust.integrity_of("target.txt"),
            Some(bravebot_core::label::Integrity::Untrusted)
        );
    }
}

/// CLI-15: a session in lines that asks releases a file nobody vouched for to the planner after a
/// vet only where `--vet` is given and the check finds nothing. The planner reads `notes.txt`,
/// asks to vet the reference, and the request after the vet either holds the file's words or does
/// not. With the flag a check that finds nothing answers the release question and one that objects
/// leaves the words out. Without the flag the question goes to the confirmer, which here declines,
/// so the words stay out whatever the check said. The regression it rejects is a task built with
/// `.with_auto_vetting(false)`: a check that finds nothing would not release the words. The
/// session under bypass is the next two tests.
#[test]
fn a_session_in_lines_that_asks_releases_a_vetted_file_only_with_the_vet_flag_and_a_safe_check() {
    const WORDS: &str = "NOTES-WORDS-47291";
    // (auto-vetting, what the check says, whether the planner is shown the file afterwards)
    let mode = bravebot_agent::PermissionMode::Ask;
    for (vetting, word, released) in [
        (true, "safe", true),
        (false, "safe", false),
        (true, "unsafe", false),
    ] {
        let directory = Scratch::new(&format!("plain-vet-{mode:?}-{vetting}-{word}"));
        let workspace = Workspace::new(directory.path()).unwrap();
        std::fs::write(directory.path().join("notes.txt"), WORDS).unwrap();
        let trust = TrustStore::new(workspace.root());
        let (config, requests, server) = endpoint::endpoint_answering_checks_with(
            endpoint::verdict(word),
            vec![
                endpoint::tool("read_file", r#"{"path":"notes.txt"}"#),
                endpoint::tool("vet_content", r#"{"ref":"ref:1","expects":"some notes"}"#),
                endpoint::answer(),
            ],
        );
        let mut session = running(&config, &workspace, trust);
        session.mode = mode;
        session.auto_vetting = vetting;
        let said = session.take(
            "look at the notes",
            &mut bravebot_agent::confirm::Unattended,
        );
        assert!(said.failure.is_none(), "{:?}", said.failure);
        server.join().unwrap();

        let sent: Vec<_> = requests.try_iter().collect();
        let case = format!("vetting {vetting}, check {word}");
        assert_eq!(sent.len(), 3, "{case}");
        assert!(
            !sent[1].contains(WORDS),
            "{case}: the planner was shown the file before any vet"
        );
        assert_eq!(sent[2].contains(WORDS), released, "{case}: {}", sent[2]);
    }
}

/// SERVERS-29, I6: the read a person asked for with `/event` is carried by the next prompt's task and
/// by no later one. A prompt typed before the request carries none.
///
/// The wrong implementations it rejects: a task built without the stored read (the request is
/// accepted and never acted on), and one that copies it instead of taking it (every later prompt
/// reads another event).
#[test]
fn the_read_a_person_asked_for_is_carried_by_the_next_prompts_task_and_by_no_later_one() {
    use bravebot_core::processor::EventQuestion;
    let directory = Scratch::new("plain-event-read");
    let workspace = Workspace::new(directory.path()).unwrap();
    let config = Config::from_lookup(|key| match key {
        "SERVICES_KEY_AICHAT" => Some("test-key".into()),
        "BRAVE_SERVICES_KEY_ID" => Some("test-id".into()),
        "BRAVE_AI_CHAT_ENDPOINT" => Some("http://127.0.0.1:9/never-asked".into()),
        _ => None,
    })
    .unwrap();
    let mut session = running(&config, &workspace, TrustStore::new(workspace.root()));
    assert_eq!(session.next_task("before").event_read, None);
    <Running<'_> as Turns<bravebot_agent::confirm::Unattended>>::ask_for_an_event(
        &mut session,
        "weather".to_string(),
        EventQuestion::Kind,
    );
    assert_eq!(
        session.next_task("asks").event_read,
        Some(("weather".to_string(), EventQuestion::Kind))
    );
    assert_eq!(
        session.next_task("after").event_read,
        None,
        "the read was kept for a later prompt"
    );
}

/// CLI-15: under bypass the flag is what lets a check refuse. The planner runs `cat notes.txt` and
/// asks to read the output back. With the flag and a check that objects the output is kept back,
/// with the flag and a check that finds nothing it is returned, and without the flag the prompt is
/// answered yes unshown, so the output is returned whatever a check would have said. The
/// regression it rejects is a task built with auto-vetting off, which makes no check and so
/// returns the words under a check that objects.
#[test]
fn a_session_in_lines_given_the_vet_flag_under_bypass_is_screened_by_the_check() {
    const WORDS: &str = "OUTPUT-WORDS-83716";
    // A `run` is refused where the platform has a base and no way to apply it.
    if bravebot_sandbox::base::Prelude::current().is_some()
        && !bravebot_sandbox::confinement_works_here()
    {
        return;
    }
    for (vetting, word, released) in [
        (true, "unsafe", false),
        (true, "safe", true),
        (false, "unsafe", true),
    ] {
        let directory = Scratch::new(&format!("plain-vet-bypass-{vetting}-{word}"));
        let workspace = Workspace::new(directory.path()).unwrap();
        std::fs::write(directory.path().join("notes.txt"), WORDS).unwrap();
        let (config, requests, server) = endpoint::endpoint_answering_checks_with(
            endpoint::verdict(word),
            vec![
                endpoint::tool("run", r#"{"command":"cat notes.txt","read":true}"#),
                endpoint::answer(),
            ],
        );
        let mut session = running(&config, &workspace, TrustStore::new(workspace.root()));
        session.mode = bravebot_agent::PermissionMode::Bypass;
        session.auto_vetting = vetting;
        let said = session.take("show the notes", &mut bravebot_agent::confirm::Unattended);
        assert!(said.failure.is_none(), "{:?}", said.failure);
        server.join().unwrap();

        let sent: Vec<_> = requests.try_iter().collect();
        let case = format!("vetting {vetting}, check {word}");
        assert_eq!(sent.len(), 2, "{case}");
        assert_eq!(sent[1].contains(WORDS), released, "{case}: {}", sent[1]);
    }
}

/// CLI-15: under bypass the confirmer a session in lines builds screens with the flag too. The
/// planner runs `cat notes.txt` without `read`, so the output is a reference, and then calls
/// `read_output` on it. With the flag and a check that objects, the question that call raises is
/// answered by the confirmer, which refuses it, so the output is kept back. With the flag and a
/// check that finds nothing the output is returned, and without the flag the question is answered
/// yes whatever the check said. The task's flag decides that the check is made and the confirmer's
/// flag decides what the check's word answers, so the regression it rejects is a confirmer built
/// with screening off (`Confining::new(.., false)`) beside a task built with it on: the check is
/// made and objects, and the confirmer approves the release anyway.
#[test]
fn a_session_in_lines_given_the_vet_flag_keeps_back_a_read_output_an_objecting_check_flagged_under_bypass()
 {
    const WORDS: &str = "OUTPUT-WORDS-52917";
    // A `run` is refused where the platform has a base and no way to apply it.
    if bravebot_sandbox::base::Prelude::current().is_some()
        && !bravebot_sandbox::confinement_works_here()
    {
        return;
    }
    for (vetting, word, released) in [
        (true, "unsafe", false),
        (true, "safe", true),
        (false, "unsafe", true),
    ] {
        let directory = Scratch::new(&format!("plain-vet-bypass-read-{vetting}-{word}"));
        let workspace = Workspace::new(directory.path()).unwrap();
        std::fs::write(directory.path().join("notes.txt"), WORDS).unwrap();
        let (config, requests, server) = endpoint::endpoint_answering_checks_with(
            endpoint::verdict(word),
            vec![
                endpoint::tool("run", r#"{"command":"cat notes.txt"}"#),
                endpoint::tool("read_output", r#"{"ref":"ref:1"}"#),
                endpoint::answer(),
            ],
        );
        let mut session = running(&config, &workspace, TrustStore::new(workspace.root()));
        session.mode = bravebot_agent::PermissionMode::Bypass;
        session.auto_vetting = vetting;
        let said = session.take("show the notes", &mut bravebot_agent::confirm::Unattended);
        assert!(said.failure.is_none(), "{:?}", said.failure);
        server.join().unwrap();

        let sent: Vec<_> = requests.try_iter().collect();
        let case = format!("vetting {vetting}, check {word}");
        assert_eq!(sent.len(), 3, "{case}");
        assert!(
            !sent[1].contains(WORDS),
            "{case}: the planner was shown the output before it asked to read it"
        );
        assert_eq!(sent[2].contains(WORDS), released, "{case}: {}", sent[2]);
    }
}

/// CHATGPT-10: every prompt of a plain session, which is what a background session runs, is built
/// in the session, so its requests to the ChatGPT account carry one identifier, and another session
/// carries its own. The regression it rejects is a task built with an identifier for the prompt.
#[test]
fn every_prompt_of_a_plain_session_is_built_in_it_and_another_session_has_its_own() {
    let directory = Scratch::new("plain-account-session");
    let workspace = Workspace::new(directory.path()).unwrap();
    let config = Config::from_lookup(|key| match key {
        "SERVICES_KEY_AICHAT" => Some("test-key".into()),
        "BRAVE_SERVICES_KEY_ID" => Some("test-id".into()),
        "BRAVE_AI_CHAT_ENDPOINT" => Some("http://127.0.0.1:9/never-asked".into()),
        _ => None,
    })
    .unwrap();
    let session = running(&config, &workspace, TrustStore::new(workspace.root()));
    let another = running(&config, &workspace, TrustStore::new(workspace.root()));

    let first = session.task("one");
    let second = session.task("two");

    assert_eq!(
        first.account_session().identifier(),
        second.account_session().identifier()
    );
    assert_eq!(
        first.account_session().identifier(),
        session.account.identifier()
    );
    assert_ne!(
        another.task("three").account_session().identifier(),
        first.account_session().identifier()
    );
}

#[path = "../../agent/test-support/answers.rs"]
mod answers;

/// The real plain caller must adopt grants, advice and exposure answers even without an outcome.
#[test]
fn failed_plain_turn_keeps_exact_approvals_advice_and_exposure() {
    // A `run` is refused where the platform has a base and no way to apply it.
    if bravebot_sandbox::base::Prelude::current().is_some()
        && !bravebot_sandbox::confinement_works_here()
    {
        return;
    }
    let directory = Scratch::new("plain-retention-decisions");
    let home = Scratch::new("plain-retention-home");
    let workspace = Workspace::new(directory.path()).unwrap();
    std::fs::create_dir(directory.path().join("sub")).unwrap();
    std::fs::write(
        directory.path().join(".env"),
        "AWS_ACCESS_KEY_ID=AKIAIOSFODNN7EXAMPLE\n",
    )
    .unwrap();
    let mut trust = TrustStore::new(workspace.root());
    trust.trust(".");
    let (config, requests, server) = endpoint::endpoint(vec![
        endpoint::tool("read_file", r#"{"path":".env"}"#),
        endpoint::tool("run", r#"{"command":"touch approved.txt"}"#),
        "fail".into(),
        endpoint::tool("run", r#"{"command":"touch changed.txt"}"#),
        endpoint::tool(
            "run",
            r#"{"command":"touch approved.txt","directory":"sub"}"#,
        ),
        endpoint::tool("run", r#"{"command":"touch approved.txt","directory":"."}"#),
        endpoint::tool("read_file", r#"{"path":".env"}"#),
        endpoint::answer(),
    ]);
    let mut session = running(&config, &workspace, trust);
    session.home = Some(home.path().to_path_buf());
    let mut first = answers::Answers::new(bravebot_agent::RunDecision::approve_always());
    assert!(session.take("read and run", &mut first).failure.is_some());
    assert_eq!(first.exposures, 1);
    assert_eq!(first.runs.len(), 1);
    std::fs::remove_file(directory.path().join("approved.txt")).unwrap();
    let mut later = answers::Answers::new(bravebot_agent::RunDecision::reject());
    assert!(session.take("continue", &mut later).failure.is_none());
    server.join().unwrap();
    assert_eq!(later.exposures, 0);
    assert_eq!(later.runs.len(), 2);
    assert_eq!(
        later.runs[0].pattern,
        Some(home.path().join("settings.json"))
    );
    assert_eq!(later.runs[1].plan.directory, workspace.root().join("sub"));
    assert!(directory.path().join("approved.txt").exists());
    assert!(!directory.path().join("changed.txt").exists());
    assert!(!directory.path().join("sub/approved.txt").exists());
    assert_eq!(requests.try_iter().count(), 8);
}

/// PROMPT-11, "programs vouched for": the end of a turn adopts what that turn decided, seeded
/// from what the session already held, so a program vouched for before a turn that never touches
/// it is still vouched for after. The regression this rejects is an end of turn that replaces the
/// session's programs with the turn's own rather than carrying the seed forward.
#[test]
fn a_plain_sessions_second_turn_keeps_the_program_the_session_already_vouched_for() {
    let directory = Scratch::new("plain-retention-programs");
    let workspace = Workspace::new(directory.path()).unwrap();
    let trust = TrustStore::new(workspace.root());
    let (config, requests, server) =
        endpoint::endpoint(vec![endpoint::answer(), endpoint::answer()]);
    let mut session = running(&config, &workspace, trust);
    let command = bravebot_core::programs::Command::new("/bin/ls", Vec::new(), workspace.root());
    session.answers.programs.trust(command.clone());

    let first = session.take("one", &mut bravebot_agent::confirm::Unattended);
    assert!(first.failure.is_none(), "{:?}", first.failure);
    assert!(
        session.answers.programs.iter().any(|held| *held == command),
        "the end of a turn that vouched for nothing forgot a program already vouched for"
    );

    let second = session.take("two", &mut bravebot_agent::confirm::Unattended);
    assert!(second.failure.is_none(), "{:?}", second.failure);
    assert!(
        session.answers.programs.iter().any(|held| *held == command),
        "a second turn forgot a program the session already vouched for"
    );
    server.join().unwrap();
    assert_eq!(requests.try_iter().count(), 2);
}

/// MSG-6: a message waiting in the inbox of a hosted session is in front of the planner on the next
/// turn's first request, once, and is not a prompt: the turn that took it was started by the line
/// the person typed.
#[test]
fn a_message_waiting_for_a_hosted_session_reaches_the_planner_of_its_next_turn_once() {
    use bravebot_session::jobs::{Job, Mode, Roster};
    const SENDER: &str = "22222222-2222-4222-8222-222222222222";

    let directory = Scratch::new("plain-session-message");
    let roster = Scratch::new("plain-session-message-roster");
    let workspace = Workspace::new(directory.path()).unwrap();
    let roster = Roster::at(roster.path().to_path_buf());
    roster
        .publish(&Job::starting(
            SENDER.to_string(),
            std::path::Path::new("/elsewhere"),
            "fix the build",
            Mode::Ask,
        ))
        .unwrap();
    let hosted = Job::starting(
        "11111111-1111-4111-8111-111111111111".to_string(),
        directory.path(),
        "wait",
        Mode::Ask,
    );
    let shared = crate::host::Shared::new(roster, hosted, None);
    assert_eq!(
        shared.message(SENDER, "(T,pub)", "ADVICE-FROM-ELSEWHERE".to_string()),
        crate::host::Messaged::Queued
    );

    let (config, requests, server) =
        endpoint::endpoint(vec![endpoint::answer(), endpoint::answer()]);
    let mut session = running(&config, &workspace, TrustStore::new(workspace.root()));
    session.inbox = Some(shared);
    let first = session.take("what is new?", &mut bravebot_agent::confirm::Unattended);
    assert!(first.failure.is_none(), "{:?}", first.failure);
    let second = session.take("and now?", &mut bravebot_agent::confirm::Unattended);
    assert!(second.failure.is_none(), "{:?}", second.failure);
    server.join().unwrap();

    let sent: Vec<_> = requests.try_iter().collect();
    assert_eq!(sent.len(), 2);
    assert!(
        sent[0].contains("> ADVICE-FROM-ELSEWHERE")
            && sent[0].contains("Sender: session 22222222, named \\\"fix the build\\\"."),
        "{}",
        sent[0]
    );
    // The conversation keeps the first turn's, so what the second sends still holds it once.
    assert_eq!(
        sent[1].matches("> ADVICE-FROM-ELSEWHERE").count(),
        1,
        "{}",
        sent[1]
    );
}

/// A courier that finds one session and counts the lookups.
#[derive(Debug, Default)]
struct FindsBuild(std::sync::atomic::AtomicUsize);

impl bravebot_agent::messages::Courier for FindsBuild {
    fn own_id(&self) -> &str {
        "11111111-1111-4111-8111-111111111111"
    }

    fn find(&self, _name: &str) -> bravebot_agent::messages::Found {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        bravebot_agent::messages::Found::Session(bravebot_agent::messages::Target {
            id: "22222222-2222-4222-8222-222222222222".to_string(),
            name: "build".to_string(),
            state: "idle".to_string(),
            directory: "/work".to_string(),
        })
    }

    fn deliver(
        &self,
        _to: &bravebot_agent::messages::Target,
        _label: &str,
        _text: &str,
    ) -> bravebot_agent::messages::Delivery {
        bravebot_agent::messages::Delivery::Queued
    }
}

/// MSG-1, MSG-12: the planner of a hosted session is offered `message_session` and its call reaches
/// the session's courier, and a session without one is offered nothing. Nobody is at the end of this
/// session's input, so the person's question is declined and the planner is told only that the
/// message was not sent.
#[test]
fn the_planner_of_a_hosted_session_is_offered_message_session_and_its_call_reaches_the_courier() {
    for hosted in [true, false] {
        let directory = Scratch::new(if hosted {
            "plain-session-sends"
        } else {
            "plain-session-cannot-send"
        });
        let workspace = Workspace::new(directory.path()).unwrap();
        // A hosted session holds `message_session` back for `load_tool`, so its model loads the
        // tool before calling it. A session with no courier offers it nowhere, so its model calls
        // it directly and is told there is no such tool.
        let mut script = Vec::new();
        if hosted {
            script.push(endpoint::tool(
                "load_tool",
                r#"{"name":"message_session","why":"to tell build"}"#,
            ));
        }
        script.push(endpoint::tool(
            "message_session",
            r#"{"target":"build","text":"hi"}"#,
        ));
        script.push(endpoint::answer());
        let loads = usize::from(hosted);
        let (config, requests, server) = endpoint::endpoint(script);
        let courier = std::sync::Arc::new(FindsBuild::default());
        let mut session = running(&config, &workspace, TrustStore::new(workspace.root()));
        session.courier = hosted.then(|| {
            std::sync::Arc::clone(&courier) as std::sync::Arc<dyn bravebot_agent::messages::Courier>
        });
        let turn = session.take("tell build", &mut bravebot_agent::confirm::Unattended);
        assert!(turn.failure.is_none(), "{:?}", turn.failure);
        server.join().unwrap();

        let sent: Vec<_> = requests.try_iter().collect();
        assert_eq!(sent.len(), 2 + loads, "hosted {hosted}");
        assert_eq!(
            sent[loads].contains(r#""name":"message_session""#),
            hosted,
            "hosted {hosted}: {}",
            sent[loads]
        );
        assert_eq!(
            courier.0.load(std::sync::atomic::Ordering::SeqCst),
            usize::from(hosted),
            "hosted {hosted}"
        );
        assert_eq!(
            sent[loads + 1].contains("the message was not sent"),
            hosted,
            "hosted {hosted}: {}",
            sent[loads + 1]
        );
        assert_eq!(
            sent[loads + 1].contains("error: no such tool 'message_session'"),
            !hosted,
            "hosted {hosted}: {}",
            sent[loads + 1]
        );
    }
}

/// BACKEND-82: a plain session says once that the service refused the service tier the entry asks
/// for, on the first turn that finds the model recorded as refusing it. Nothing is said before the
/// refusal, for a model whose entry states no tier, or on a later turn.
///
/// Rejects a session that never asks, one that says it on every turn, and one that says it for a
/// model whose entry asks for no tier.
#[test]
fn a_plain_session_says_once_that_the_service_tier_was_refused() {
    let directory = Scratch::new("plain-service-tier-notice");
    let workspace = Workspace::new(directory.path()).unwrap();
    let model = "plain-tier-notice-bedrock-arn";
    let other = "plain-tier-notice-other-bedrock-arn";
    let mut config = bravebot_config::Config::from_lookup(|key| match key {
        bravebot_config::env_var::USE_BEDROCK => Some("1".into()),
        bravebot_config::env_var::AWS_REGION => Some("us-west-2".into()),
        bravebot_config::env_var::BEDROCK_OPUS_MODEL => Some("opus-arn".into()),
        _ => None,
    })
    .unwrap();
    let entry = |options: &str| {
        let text = r#"{"provider": {"amazon-bedrock": {"options": {OPTIONS}, "models": {"MODEL": {}, "OTHER": {}}}}}"#
            .replace("OPTIONS", options)
            .replace("MODEL", model)
            .replace("OTHER", other);
        bravebot_config::Settings::parse(&text).providers().to_vec()
    };
    config.default_model = model.to_string();

    config.providers = entry(r#""region": "us-east-1""#);
    let mut session = running(&config, &workspace, TrustStore::new(workspace.root()));
    bravebot_agent::backend::record_service_tier_refused_for_test(model);
    assert_eq!(session.a_service_tier_refused_this_turn(), None);

    config.providers = entry(r#""region": "us-east-1", "serviceTier": "flex""#);
    assert!(config.bedrock_for(model).is_some());
    let mut session = running(&config, &workspace, TrustStore::new(workspace.root()));
    let said = session.a_service_tier_refused_this_turn();
    assert_eq!(
        said.as_deref(),
        Some(
            bravebot_i18n::t!(session_service_tier_refused)
                .to_string()
                .as_str()
        )
    );
    assert_eq!(session.a_service_tier_refused_this_turn(), None);

    // Once for each model: a second model the entry serves, refused too, is said once more, and
    // going back to the first says nothing.
    let notice = bravebot_i18n::t!(session_service_tier_refused).to_string();
    bravebot_agent::backend::record_service_tier_refused_for_test(other);
    session.in_force = other.to_string();
    assert_eq!(
        session.a_service_tier_refused_this_turn().as_deref(),
        Some(notice.as_str()),
        "a second refused model was not said"
    );
    assert_eq!(session.a_service_tier_refused_this_turn(), None);
    session.in_force = model.to_string();
    assert_eq!(session.a_service_tier_refused_this_turn(), None);
}

/// BACKEND-82: the end of a plain turn carries the notice, whether the turn was answered or failed,
/// once for the session. The turn here fails, since its endpoint takes no connection, and the tier
/// is already recorded as refused for the process.
///
/// Rejects a turn whose end does not ask for the notice, and one that says it on every turn.
#[test]
fn a_plain_turn_ends_with_the_refused_service_tier_once() {
    let directory = Scratch::new("plain-service-tier-turn");
    let workspace = Workspace::new(directory.path()).unwrap();
    let model = "plain-tier-turn-bedrock-arn";
    let mut config = bravebot_config::Config::from_lookup(|key| match key {
        bravebot_config::env_var::USE_BEDROCK => Some("1".into()),
        bravebot_config::env_var::AWS_REGION => Some("us-west-2".into()),
        bravebot_config::env_var::BEDROCK_OPUS_MODEL => Some("opus-arn".into()),
        bravebot_config::env_var::BEDROCK_BEARER_TOKEN => Some("a-test-key".into()),
        _ => None,
    })
    .unwrap();
    let text = r#"{"provider": {"amazon-bedrock": {"options": {"region": "us-east-1", "serviceTier": "flex", "endpoint": "https://127.0.0.1:1"}, "models": {"MODEL": {}}}}}"#
        .replace("MODEL", model);
    config.providers = bravebot_config::Settings::parse(&text).providers().to_vec();
    // Only `from_lookup` copies the key onto an entry, so the parsed one gets it here; without it the
    // turn would resolve credentials through the `aws` command.
    for entry in &mut config.providers {
        entry.bedrock = entry.bedrock.take().map(|bedrock| {
            bedrock.with_bearer_token(Some(bravebot_config::Secret::new("a-test-key")))
        });
    }
    assert!(
        config.providers.iter().any(|entry| entry.bedrock.is_some()),
        "the block configured no AWS entry"
    );
    config.default_model = model.to_string();
    bravebot_agent::backend::record_service_tier_refused_for_test(model);
    let notice = bravebot_i18n::t!(session_service_tier_refused).to_string();

    let mut session = running(&config, &workspace, TrustStore::new(workspace.root()));
    let first = session.take("hello", &mut bravebot_agent::confirm::Unattended);
    assert!(
        first.notices.contains(&notice),
        "the turn did not say the tier was refused: {:?} {:?}",
        first.notices,
        first.failure
    );
    let second = session.take("again", &mut bravebot_agent::confirm::Unattended);
    assert!(
        !second.notices.contains(&notice),
        "a later turn said it again: {:?}",
        second.notices
    );
}
