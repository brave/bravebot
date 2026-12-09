//! CRED-27: a `run` line or a fetch URL carrying a value the person registered as private is put
//! to the person whatever a rule, a kept host or a vouched entry would have answered, and nothing
//! the person answers keeps the question closed.

#![expect(clippy::expect_used, reason = "a test fails by panicking")]

use super::arguments::{Scratch, with_tools};
use super::*;
use bravebot_core::capability::{Capability, CapabilitySet};
use bravebot_core::event::RecordingSink;
use bravebot_core::policy::{ReleasePlan, Routing};

fn policy_registering<'a>(
    sink: &'a mut RecordingSink,
    root: &std::path::Path,
    allow: &[&str],
    registered: &[&str],
) -> Policy<'a, RecordingSink> {
    let mut routing = Routing::new();
    routing.insert_trusted("task", "ask a tool for something");
    let owned: Vec<String> = allow.iter().map(|rule| (*rule).to_string()).collect();
    let (permissions, rejected) = bravebot_core::permissions::Permissions::parse(
        &[],
        &[],
        &owned,
        &bravebot_core::permissions::Anchors::none(),
    );
    assert!(rejected.is_empty(), "a rule in this test did not parse");
    Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([
            Capability::ShellExec,
            Capability::WebFetch,
            Capability::FileWrite,
        ]),
        sink,
    )
    .expect("policy")
    .with_root(root)
    .with_permissions(permissions.with_private_values(
        bravebot_core::private_values::PrivateValues::new(registered),
    ))
}

/// What a front end was shown, for a run or a fetch, and how it is to answer.
#[derive(Default)]
struct Watching {
    runs: Vec<(bool, bool)>,
    fetches: Vec<(bool, bool)>,
    approve_and_keep_the_host: bool,
    /// What a run question is answered with. A no where none is given.
    run_answer: Option<crate::confirm::RunDecision>,
}

impl Confirmer for Watching {
    fn confirm_run(&mut self, request: &crate::confirm::RunRequest) -> crate::confirm::RunDecision {
        self.runs
            .push((request.private_value, request.can_be_remembered()));
        self.run_answer
            .clone()
            .unwrap_or_else(crate::confirm::RunDecision::reject)
    }
    fn confirm_fetch(&mut self, request: &crate::confirm::FetchRequest) -> Decision {
        self.fetches
            .push((request.private_value, request.may_keep_host));
        match self.approve_and_keep_the_host {
            true => Decision::Approve,
            false => Decision::Reject,
        }
    }
    fn confirm_fetch_for_the_session(
        &mut self,
        request: &crate::confirm::FetchRequest,
    ) -> crate::confirm::FetchDecision {
        let decision = self.confirm_fetch(request);
        crate::confirm::FetchDecision {
            decision,
            keep_host: self.approve_and_keep_the_host,
        }
    }
    fn confirm_write(
        &mut self,
        request: &crate::confirm::WriteRequest,
    ) -> crate::confirm::WriteDecision {
        crate::confirm::Unattended.confirm_write(request)
    }
    fn confirm_read_output(&mut self, request: &crate::confirm::OutputRequest) -> Decision {
        crate::confirm::Unattended.confirm_read_output(request)
    }
    fn confirm_vetted_read(&mut self, request: &crate::confirm::VetRequest) -> Decision {
        crate::confirm::Unattended.confirm_vetted_read(request)
    }
    fn confirm_server(&mut self, request: &crate::confirm::ServerRequest) -> Decision {
        crate::confirm::Unattended.confirm_server(request)
    }
    fn confirm_manifest(&mut self, request: &crate::confirm::ManifestRequest) -> Decision {
        crate::confirm::Unattended.confirm_manifest(request)
    }
    fn confirm_vouch(&mut self, request: &crate::confirm::VouchRequest) -> Decision {
        crate::confirm::Unattended.confirm_vouch(request)
    }
    fn confirm_exposing_read(&mut self, request: &crate::confirm::ExposureRequest) -> Decision {
        crate::confirm::Unattended.confirm_exposing_read(request)
    }
    fn confirm_tool_list(&mut self, request: &crate::confirm::ToolListRequest) -> Decision {
        crate::confirm::Unattended.confirm_tool_list(request)
    }
    fn confirm_mcp_call(
        &mut self,
        request: &crate::confirm::McpCallRequest,
    ) -> crate::confirm::CallDecision {
        crate::confirm::Unattended.confirm_mcp_call(request)
    }
    fn confirm_move(&mut self, request: &crate::confirm::MoveRequest) -> Decision {
        crate::confirm::Unattended.confirm_move(request)
    }
    fn confirm_path(&mut self, request: &crate::confirm::PathRequest) -> Decision {
        crate::confirm::Unattended.confirm_path(request)
    }
    fn confirm_host(&mut self, request: &crate::confirm::HostRequest) -> Decision {
        crate::confirm::Unattended.confirm_host(request)
    }
    fn confirm_message(
        &mut self,
        request: &crate::confirm::MessageRequest,
    ) -> crate::confirm::MessageDecision {
        crate::confirm::Unattended.confirm_message(request)
    }
    fn ask_user(&mut self, asking: &bravebot_core::ask::Asking) -> Vec<bravebot_core::ask::Answer> {
        crate::confirm::Unattended.ask_user(asking)
    }
    fn interjection(&mut self) -> Option<String> {
        crate::confirm::Unattended.interjection()
    }
}

/// A server on this machine that answers every request with a short page, and its address. An
/// approved fetch is sent here, so the tests below that reach the network do not wait for a
/// resolver or a host outside the machine. The address is the host those tests write their rules
/// and kept-host checks against.
fn local_site() -> String {
    recording_site().0
}

/// [`local_site`], and the count of requests the server has received, so a test observes that a
/// request was or was not sent and does not infer it from the text a refusal returned.
fn recording_site() -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    use std::io::{Read, Write};
    use std::sync::atomic::Ordering;

    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a local port");
    let site = format!(
        "http://127.0.0.1:{}",
        listener.local_addr().expect("an address").port()
    );
    let received = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counting = std::sync::Arc::clone(&received);
    std::thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            let mut head = [0u8; 2048];
            let _read = stream.read(&mut head);
            counting.fetch_add(1, Ordering::SeqCst);
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                )
                .ok();
        }
    });
    (site, received)
}

/// A fetch of a URL carrying a registered value reaches the front end although an allow rule
/// covers its host, and the question says so and offers no kept host. The regression it rejects is
/// the fetch path asking the policy after the allow rule has answered, which sends the URL out
/// with the person never shown it. The server the fetch goes to counts the requests it receives:
/// none for the declined marked URL, and one for the paired URL carrying no value, which the
/// allow rule answers with no question, so a refusal after egress or a control that never
/// fetched is not taken for the intended outcome.
#[test]
fn a_fetch_carrying_a_registered_value_is_put_to_the_person_though_a_rule_allows_the_host() {
    use std::sync::atomic::Ordering;

    let scratch = Scratch::new("private-value-fetch");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let (site, received) = recording_site();
    let allow = ["WebFetch(domain:127.0.0.1)"];
    let registered = ["person@example.test"];

    let mut sink = RecordingSink::new();
    let mut policy = policy_registering(&mut sink, workspace.root(), &allow, &registered);
    let mut watching = Watching::default();
    let produced = with_tools(&workspace, |tools| {
        fetch_url(
            &mut policy,
            tools,
            &mut watching,
            &json!({"url": format!("{site}/find?e=person%40example.test")}),
        )
    });
    assert_eq!(
        watching.fetches,
        [(true, false)],
        "the person was not asked about the URL carrying the value, or was offered a kept host"
    );
    assert!(
        super::arguments::told(&mut policy, &produced.text).starts_with("refused:"),
        "a no did not refuse the fetch"
    );
    assert_eq!(
        received.load(Ordering::SeqCst),
        0,
        "the server received a request for a URL the person refused"
    );

    let mut sink = RecordingSink::new();
    let mut policy = policy_registering(&mut sink, workspace.root(), &allow, &registered);
    let mut watching = Watching::default();
    let produced = with_tools(&workspace, |tools| {
        fetch_url(
            &mut policy,
            tools,
            &mut watching,
            &json!({"url": format!("{site}/find?e=nobody")}),
        )
    });
    let said = super::arguments::told(&mut policy, &produced.text);
    assert!(
        watching.fetches.is_empty(),
        "the allow rule does not answer the URL this test contrasts with: {said}"
    );
    assert_eq!(
        received.load(Ordering::SeqCst),
        1,
        "the URL this test contrasts with was not fetched, so the first half proves nothing: {said}"
    );
}

/// A yes with the host kept for the session, given to a question about a URL carrying a registered
/// value, keeps no host. The regression it rejects is the keep being taken because the front end
/// sent it back, which would let the next URL carrying the value go out unasked. The paired
/// question carries no value and keeps the host, so the fixture can keep one.
#[test]
fn keeping_a_host_at_a_question_about_a_registered_value_keeps_nothing() {
    let host = "127.0.0.1";
    let site = local_site();

    for (case, (url, registered, kept)) in [
        (
            format!("{site}/find?e=nobody"),
            &["person@example.test"][..],
            true,
        ),
        (
            format!("{site}/find?e=person@example.test"),
            &["person@example.test"][..],
            false,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        // A workspace of its own for each case: a host kept by the first would otherwise be there
        // for the second.
        let scratch = Scratch::new(&format!("private-value-keep-{case}"));
        let workspace = Workspace::new(&scratch.path).expect("workspace");
        let mut sink = RecordingSink::new();
        let mut policy = policy_registering(&mut sink, workspace.root(), &[], registered);
        let mut watching = Watching {
            approve_and_keep_the_host: true,
            ..Watching::default()
        };
        with_tools(&workspace, |tools| {
            fetch_url(&mut policy, tools, &mut watching, &json!({ "url": &url }))
        });
        assert_eq!(watching.fetches.len(), 1, "{url}");
        assert_eq!(
            workspace.fetch_host_kept(host),
            kept,
            "{url}: the host was kept or not kept against what the question carried"
        );
    }
}

/// A URL whose scheme is not http or https is refused before anybody is asked, for a fetch and a
/// download, though it carries a registered value and an allow rule covers its host, since the
/// egress would not send it. The paired http URL with the same value is put to the person, so the
/// refusal comes from the scheme alone. The regression it rejects: a prompt the person can only
/// answer for a request that cannot go out.
#[test]
fn a_url_that_cannot_be_sent_is_refused_before_the_person_is_asked() {
    let scratch = Scratch::new("private-value-scheme");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let allow = ["WebFetch(domain:docs.example.invalid)"];
    let registered = ["person@example.test"];

    for (url, asked) in [
        ("ftp://docs.example.invalid/find?e=person%40example.test", 0),
        (
            "https://docs.example.invalid/find?e=person%40example.test",
            1,
        ),
    ] {
        let mut sink = RecordingSink::new();
        let mut policy = policy_registering(&mut sink, workspace.root(), &allow, &registered);
        let mut watching = Watching::default();
        let produced = with_tools(&workspace, |tools| {
            fetch_url(&mut policy, tools, &mut watching, &json!({ "url": url }))
        });
        let said = super::arguments::told(&mut policy, &produced.text);
        assert_eq!(watching.fetches.len(), asked, "{url}: {said}");
        if asked == 0 {
            assert!(said.contains("not an http or https URL"), "{url}: {said}");
        }

        let mut sink = RecordingSink::new();
        let mut policy = policy_registering(&mut sink, workspace.root(), &allow, &registered);
        let mut watching = Watching::default();
        let produced = with_tools(&workspace, |tools| {
            download_url(
                &mut policy,
                tools,
                &mut watching,
                &json!({ "url": url, "path": "saved.txt" }),
            )
        });
        let said = super::arguments::told(&mut policy, &produced.text);
        assert_eq!(watching.fetches.len(), asked, "{url}: {said}");
        if asked == 0 {
            assert!(said.contains("not an http or https URL"), "{url}: {said}");
            assert!(said.contains("downloaded"), "{url}: {said}");
        }
    }
}

/// A line carrying a registered value reaches the front end although an allow rule covers it, the
/// request says so, no entry or remembered line is offered, and a no refuses the line before its
/// program starts. The paired line carries no value, the allow rule answers it, and its program
/// starts. The program is a script the test writes, which leaves a file when it starts, so
/// "started" is observed and does not depend on a program the host happens to have.
#[cfg(unix)]
#[test]
fn a_run_carrying_a_registered_value_is_put_to_the_person_though_a_rule_allows_it() {
    use std::os::unix::fs::PermissionsExt;

    let scratch = Scratch::new("private-value-run");
    let program = scratch.path.join("probe.sh");
    std::fs::write(&program, "#!/bin/sh\ntouch ran\n").expect("a program");
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).expect("executable");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let allow = ["Bash(./probe.sh *)"];
    let registered = ["person@example.test"];

    let mut sink = RecordingSink::new();
    let mut policy = policy_registering(&mut sink, workspace.root(), &allow, &registered);
    let mut watching = Watching::default();
    let produced = with_tools(&workspace, |tools| {
        run(
            &mut policy,
            tools,
            &mut watching,
            &mut crate::report::IgnoreReports,
            &json!({"command": "./probe.sh person@example.test"}),
        )
    });
    assert_eq!(
        watching.runs,
        [(true, false)],
        "the person was not asked about the line carrying the value, or was offered a key that \
         records it"
    );
    assert!(
        super::arguments::told(&mut policy, &produced.text).starts_with("refused:"),
        "a no did not refuse the line"
    );
    assert!(
        !scratch.path.join("ran").exists(),
        "the program started after the person said no"
    );

    let mut sink = RecordingSink::new();
    let mut policy = policy_registering(&mut sink, workspace.root(), &allow, &registered);
    let mut watching = Watching::default();
    let produced = with_tools(&workspace, |tools| {
        run(
            &mut policy,
            tools,
            &mut watching,
            &mut crate::report::IgnoreReports,
            &json!({"command": "./probe.sh nobody"}),
        )
    });
    let said = super::arguments::told(&mut policy, &produced.text);
    assert!(
        watching.runs.is_empty(),
        "the allow rule does not answer the line this test contrasts with: {said}"
    );
    assert!(
        scratch.path.join("ran").exists(),
        "the line this test contrasts with did not run, so the first half proves nothing: {said}"
    );
}

/// A run question about a line carrying a registered value, answered with each standing answer the
/// prompt did not offer, leaves no session vouch and no saved line, and the same answers to the
/// paired line carrying no value leave one. The state is read after the approval, from the policy's
/// vouched programs and the record on disk, so a refusal to honour an unoffered answer is observed
/// and not inferred from a later prompt. The regression it rejects: a front end answering with a
/// key the prompt never offered widening what a marked line records.
#[cfg(unix)]
#[test]
fn an_unoffered_standing_answer_to_a_marked_run_records_nothing() {
    use std::os::unix::fs::PermissionsExt;

    let registered = ["person@example.test"];
    for (name, answer) in [
        ("always", crate::confirm::RunDecision::approve_always()),
        ("record", crate::confirm::RunDecision::approve_and_record()),
    ] {
        for (line, marked) in [
            ("./probe.sh person@example.test", true),
            ("./probe.sh nobody", false),
        ] {
            let scratch = Scratch::new(&format!("private-value-standing-{name}-{marked}"));
            let program = scratch.path.join("probe.sh");
            std::fs::write(&program, "#!/bin/sh\ntouch ran\n").expect("a program");
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
                .expect("executable");
            let home = scratch.path.join("state");
            std::fs::create_dir_all(&home).expect("a state directory");
            let home: &'static std::path::Path =
                Box::leak(home.canonicalize().expect("canonical").into_boxed_path());
            let workspace = Workspace::new(&scratch.path).expect("workspace");

            let mut sink = RecordingSink::new();
            let mut policy = policy_registering(&mut sink, workspace.root(), &[], &registered);
            let mut watching = Watching {
                run_answer: Some(answer.clone()),
                ..Watching::default()
            };
            with_tools(&workspace, |tools| {
                tools.home = Some(home);
                tools.remembering = Some("session");
                run(
                    &mut policy,
                    tools,
                    &mut watching,
                    &mut crate::report::IgnoreReports,
                    &json!({ "command": line }),
                )
            });
            assert_eq!(
                watching.runs.len(),
                1,
                "{name} {line}: the line was not asked about"
            );
            assert_eq!(
                watching.runs[0].0, marked,
                "{name} {line}: the request did not say whether the line carries the value"
            );
            let saved = !crate::remembered::Store::new(home, workspace.root())
                .read()
                .is_empty();
            let vouched = !policy.programs().is_empty();
            assert_eq!(
                vouched,
                !marked && name == "always",
                "{name} {line}: session vouch"
            );
            assert_eq!(
                saved,
                !marked && name == "record",
                "{name} {line}: saved line"
            );
        }
    }
}
