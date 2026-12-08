//! `image_generate`: generate an image via a configured OpenAI-style `/images/generations`
//! endpoint and save it directly into the workspace (`docs/specs/tools/image-generate.md`).
//!
//! The prompt is checked for private content before any approval prompt or network request. The
//! `/images/generations` JSON and base64 envelope is decoded in `bravebot-aichat` through
//! `Policy::decode_transport`, returning labelled image bytes that the driver writes through
//! `workspace.write_streamed_endorsed` into a staged file beside the destination, atomically
//! renamed only on completion and recorded as untrusted in the trust map. Neither the image bytes
//! nor any upstream prose (such as `revised_prompt` or server error text) ever reach the planner.

use super::{
    Produced, Purpose, Tools, confirmed, keep_the_note, named_argument, path_argument, what_next,
    workspace_failure, write_is_protected,
};
use crate::confirm::{Confirmer, Intent, WriteRequest};
use crate::diff::Diff;
use bravebot_aichat::images::{ImageError, generate as generate_image};
use bravebot_config::provider::{Credential, Protocol};
use bravebot_core::event::Sink;
use bravebot_core::policy::Policy;
use bravebot_net::EgressError;
use serde_json::Value;
use std::io::Write as _;
use std::time::Duration;

/// How long one `/images/generations` response may take to arrive.
const IMAGE_GENERATE_WITHIN: Duration = Duration::from_secs(300);

/// Driver-worded refusal for an egress failure, never quoting server prose or error bodies.
fn egress_failure(error: &EgressError) -> Produced {
    match error {
        EgressError::Stopped { .. } => {
            Produced::problem("error: image generation was cancelled, so nothing was saved.")
        }
        EgressError::OutOfTime { .. } => Produced::problem(
            "error: the image generation request timed out, so nothing was saved.",
        ),
        EgressError::Status {
            status: status @ (401 | 403),
            ..
        } => Produced::problem(format!(
            "error: the image generation service rejected the credentials (HTTP {status}), so \
             nothing was saved."
        )),
        EgressError::Status { status: 429, .. } => Produced::problem(
            "error: the image generation service rate-limited the request (HTTP 429), so nothing \
             was saved.",
        ),
        EgressError::Status { status, .. } => Produced::problem(format!(
            "error: the image generation service returned HTTP {status}, so nothing was saved."
        )),
        EgressError::Denied(_) => Produced::problem(
            "refused: the image generation endpoint was refused by policy, so nothing was saved.",
        ),
        EgressError::AddressRefused { .. } => Produced::problem(
            "refused: the image generation endpoint resolved to a refused address, so nothing was \
             saved.",
        ),
        EgressError::InvalidUrl { .. }
        | EgressError::TooManyRedirects { .. }
        | EgressError::MissingLocation { .. }
        | EgressError::InsecureRedirect { .. }
        | EgressError::Transport { .. } => Produced::problem(
            "error: the image generation request failed in transit, so nothing was saved.",
        ),
    }
}

pub(super) fn image_generate<S: Sink, C: Confirmer>(
    policy: &mut Policy<'_, S>,
    tools: &mut Tools<'_>,
    confirmer: &mut C,
    arguments: &Value,
) -> Produced {
    let Some(configured_model) = tools.image_model else {
        return Produced::problem("error: no such tool 'image_generate'");
    };
    if named_argument(arguments, "path_ref").is_some() {
        return Produced::problem(
            "error: image_generate takes 'path' and no reference: name the file to save to",
        );
    }
    let Some(prompt_labelled) = named_argument(arguments, "prompt") else {
        return Produced::problem("error: 'prompt' is required and must be a non-empty string");
    };

    // Privacy gate before any approval prompt or network request: a private prompt or a
    // conversation holding private content may not be sent to an image generation service.
    let prompt = match policy.before_image_generate(&prompt_labelled) {
        Ok(prompt) => prompt,
        Err(denial) => return Produced::problem(format!("refused: {denial}")),
    };

    // Model and provider resolution per call, so a bad `imageModel` setting refuses only
    // `image_generate` calls without stopping unrelated turns.
    if let Some((_, why)) = tools.chat.config.model_refused(configured_model) {
        return Produced::problem(match why {
            bravebot_config::ModelRefusal::Retrieves => {
                "refused: the configured image model searches the web before replying, so it is \
                 not used."
            }
            _ => "refused: the settings on this machine do not allow the configured image model.",
        });
    }
    let Some((provider, wire_model)) = tools.chat.config.provider_for(configured_model) else {
        let non_api_route = tools.chat.config.chatgpt_model(configured_model).is_some()
            || tools.chat.config.xai_model(configured_model).is_some()
            || configured_model.starts_with("amazon-bedrock/")
            || configured_model.starts_with("bedrock/");
        if non_api_route {
            return Produced::problem(
                "refused: the configured image model uses a sign-in or non-API-key route that \
                 image_generate does not support. Configure an API-key provider model in \
                 imageModel.",
            );
        }
        return Produced::problem(
            "refused: no configured API-key provider serves the configured image model. Configure \
             an API-key provider and imageModel in settings.json.",
        );
    };
    if !matches!(
        provider.protocol(),
        Protocol::ChatCompletions | Protocol::Responses
    ) {
        return Produced::problem(
            "refused: the configured image model's provider does not serve OpenAI-style \
             /images/generations requests.",
        );
    }
    let credential = match provider.credential(|name| std::env::var(name).ok()) {
        Credential::Token(token) => Some(token),
        Credential::NotNeeded => None,
        Credential::Absent | Credential::KeyFileUnusable(_) => {
            return Produced::problem(
                "refused: the configured image model's provider has no usable API key.",
            );
        }
    };
    let url = provider.images_generations_url();
    let host = bravebot_core::url::host_of(&url).unwrap_or_default();
    let extra_headers = provider.headers.clone();
    let auth_header = credential
        .as_ref()
        .map(|token| provider.credential_header(token.expose()));
    let wire_model = wire_model.to_string();

    let workspace = tools.workspace;
    let found = match path_argument(
        policy,
        workspace,
        "image_generate",
        Purpose::Effect,
        tools.slots,
        arguments,
    ) {
        Ok(found) => found,
        Err(refusal) => return Produced::problem(refusal),
    };
    let (path, shown_path, proposed_path) = (found.path, found.shown, found.released);

    // Before asking the person, as a write's and download's are (TRUST-10).
    if let Err(unreachable) = workspace.resolve(&proposed_path) {
        return Produced::problem(workspace_failure(
            policy,
            "image_generate",
            "path",
            &unreachable,
            &shown_path,
        ));
    }

    // What the file holds now is not read: it is replaced whole, and the person is told so.
    let (replaces, approved_at) = policy.capture_files(|_, capture| {
        (
            workspace.names_a_file(&proposed_path),
            capture.stamp_of(&workspace.trust_key(&proposed_path)),
        )
    });
    let intent = Intent::of_a_write(replaces);
    let reach = workspace.reach_of(&proposed_path);

    // Always put to the person, whatever the trust map would have said about the path: the
    // generated bytes are untrusted and the call spends money at an external service.
    let request = WriteRequest {
        written_since_checkout: false,
        intent,
        existing: replaces.then(String::new),
        path: format!("{configured_model} @ {host} -> {proposed_path}"),
        contents: String::new(),
        diff: Diff::compute("", ""),
        untrusted: true,
        remark: None,
        protected: write_is_protected(workspace, &proposed_path),
        credentials: Vec::new(),
        may_always: false,
        record: None,
        may_edit: false,
    };
    let mode = tools.permission_mode.get();
    let (answer, who) = confirmer.confirm_write_noting_the_mode(&request);
    let answered_by = crate::confirm::answered_by(who, || {
        mode.answers_a_write_unasked(false, request.protected)
            .then(|| mode.name())
    });
    let person_asked = answered_by.is_none();
    policy.record_answer(answered_by);
    keep_the_note(policy, "image_generate", answer.approved(), answer.note());
    if !answer.approved() {
        policy.refuse_unapproved_write("image_generate");
        return Produced::problem(format!(
            "refused: the user did not approve generating an image there. Do not retry the same \
             request{}",
            what_next(answer.note().is_some())
        ));
    }

    let payload = match serde_json::to_vec(&serde_json::json!({
        "model": wire_model,
        "prompt": prompt,
    })) {
        Ok(bytes) => bytes,
        Err(_) => {
            return Produced::problem(
                "error: could not encode the image generation request, so nothing was saved.",
            );
        }
    };

    let mut http = bravebot_net::Request::post(&url, payload)
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .refusing_redirects()
        .with_client_certificate()
        .stream_within(IMAGE_GENERATE_WITHIN);
    if let Some((name, value)) = auth_header {
        http = http.socket_header(name, value);
    }
    for header in &extra_headers {
        http = http.socket_header(&header.name, header.value.expose());
    }

    let generated = match generate_image(
        policy,
        tools.chat.egress,
        http,
        tools.download_cap,
        Some(tools.cancel),
    ) {
        Ok(generated) => generated,
        Err(ImageError::Egress(error)) => return egress_failure(&error),
        Err(ImageError::TooLarge) => {
            return Produced::problem(format!(
                "error: the generated image is larger than the {} bytes allowed, so nothing was \
                 saved. Do not retry; say that the limit is download.maxBytes in settings.json.",
                tools.download_cap
            ));
        }
        Err(ImageError::Cancelled) => {
            return Produced::problem(
                "error: image generation was cancelled, so nothing was saved.",
            );
        }
        Err(ImageError::Malformed) => {
            return Produced::problem(
                "error: the image generation service returned an unusable response, so nothing was \
                 saved.",
            );
        }
        Err(ImageError::Failed) => {
            return Produced::problem(
                "error: receiving the generated image failed part-way, so nothing was saved.",
            );
        }
    };

    // The approval is the path's authority, and it is bound to this exact value (WRITE-3).
    policy.issue_grant("file_write", "path", proposed_path.clone());

    let written_bytes = generated.byte_count;
    let usage = generated.usage;
    let image_bytes = generated.bytes;
    let outcome = workspace.write_streamed_endorsed(
        policy,
        &path,
        image_bytes.label(),
        Some(crate::workspace::Prepared::new(approved_at, person_asked)),
        Some(&reach),
        |file, proof| {
            let bytes = image_bytes.declassify(proof);
            file.write_all(&bytes)
        },
    );

    match outcome {
        Ok(landed) => {
            workspace.record_write(Some(&shown_path));
            policy.record_image_generate(
                configured_model,
                &host,
                usage.total(),
                prompt.chars().count(),
            );
            let verb = if replaces { "replaced" } else { "created" };
            confirmed(
                format!(
                    "{verb} {shown_path} with {written_bytes} bytes generated by \
                     {configured_model}. It is written and quarantined: you cannot read it, and \
                     there is nothing further to do for it."
                ),
                format!("{written_bytes} bytes, {configured_model}"),
            )
            .marked_untrusted(true)
            .costing(usage)
            .having_changed_a_file_at(workspace, &landed)
        }
        Err(e) => Produced::problem(workspace_failure(
            policy,
            "image_generate",
            "path",
            &e,
            &shown_path,
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::confirm::{
        CallDecision, Confirmer, Decision, ExposureRequest, FetchRequest, HostRequest,
        ManifestRequest, McpCallRequest, MessageDecision, MessageRequest, MoveRequest,
        OutputRequest, PathRequest, RunDecision, RunRequest, ServerRequest, ToolListRequest,
        Unattended, VetRequest, VouchRequest, WriteDecision, WriteRequest,
    };
    use crate::exec::Deadlines;
    use crate::processor::Chat;
    use crate::report::IgnoreReports;
    use crate::tools::{
        Beside, CORE, ConfinedFailures, DOWNLOAD_CAP, Deferred, Jobs, OUTPUT_CAP, Objections,
        Output, RunDirectory, Running, Scheduling, available, delegate_may_call, dispatch,
        offer_image_generate,
    };
    use crate::watch::Arming;
    use crate::workspace::Workspace;
    use base64::Engine as _;
    use bravebot_aichat::protocol::{ToolCall, ToolCallFunction};
    use bravebot_config::{Config, Settings};
    use bravebot_core::ask::{Answer, Asking};
    use bravebot_core::cancel::Cancel;
    use bravebot_core::capability::{Capability, CapabilitySet};
    use bravebot_core::delegate::Kind;
    use bravebot_core::event::RecordingSink;
    use bravebot_core::label::Confidentiality;
    use bravebot_core::policy::{Policy, ReleasePlan, Routing};
    use bravebot_core::slot::{SlotId, SlotStore};
    use std::io::Read as _;
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn text_of(policy: &mut Policy<'_, RecordingSink>, output: &Output) -> String {
        let mut slots = SlotStore::new();
        policy
            .present(
                "test",
                SlotId::new("ref:0"),
                "test",
                &output.text,
                &mut slots,
            )
            .expect("present")
            .for_context()
    }

    struct RecordingConfirmer {
        decision: Decision,
        writes: Vec<WriteRequest>,
    }

    impl RecordingConfirmer {
        fn approving() -> Self {
            Self {
                decision: Decision::Approve,
                writes: Vec::new(),
            }
        }

        fn rejecting() -> Self {
            Self {
                decision: Decision::Reject,
                writes: Vec::new(),
            }
        }
    }

    impl Confirmer for RecordingConfirmer {
        fn confirm_write(&mut self, request: &WriteRequest) -> WriteDecision {
            self.writes.push(request.clone());
            match self.decision {
                Decision::Approve => WriteDecision::approve(),
                Decision::Reject => WriteDecision::reject(),
            }
        }
        fn confirm_run(&mut self, request: &RunRequest) -> RunDecision {
            Unattended.confirm_run(request)
        }
        fn confirm_read_output(&mut self, request: &OutputRequest) -> Decision {
            Unattended.confirm_read_output(request)
        }
        fn confirm_vetted_read(&mut self, request: &VetRequest) -> Decision {
            Unattended.confirm_vetted_read(request)
        }
        fn confirm_fetch(&mut self, request: &FetchRequest) -> Decision {
            Unattended.confirm_fetch(request)
        }
        fn confirm_server(&mut self, request: &ServerRequest) -> Decision {
            Unattended.confirm_server(request)
        }
        fn confirm_manifest(&mut self, request: &ManifestRequest) -> Decision {
            Unattended.confirm_manifest(request)
        }
        fn confirm_vouch(&mut self, request: &VouchRequest) -> Decision {
            Unattended.confirm_vouch(request)
        }
        fn confirm_exposing_read(&mut self, request: &ExposureRequest) -> Decision {
            Unattended.confirm_exposing_read(request)
        }
        fn confirm_tool_list(&mut self, request: &ToolListRequest) -> Decision {
            Unattended.confirm_tool_list(request)
        }
        fn confirm_mcp_call(&mut self, request: &McpCallRequest) -> CallDecision {
            Unattended.confirm_mcp_call(request)
        }
        fn confirm_move(&mut self, request: &MoveRequest) -> Decision {
            Unattended.confirm_move(request)
        }
        fn confirm_path(&mut self, request: &PathRequest) -> Decision {
            Unattended.confirm_path(request)
        }
        fn confirm_host(&mut self, request: &HostRequest) -> Decision {
            Unattended.confirm_host(request)
        }
        fn confirm_message(&mut self, request: &MessageRequest) -> MessageDecision {
            Unattended.confirm_message(request)
        }
        fn ask_user(&mut self, asking: &Asking) -> Vec<Answer> {
            Unattended.ask_user(asking)
        }
        fn interjection(&mut self) -> Option<String> {
            Unattended.interjection()
        }
    }

    struct StubResponse {
        status: u16,
        body: String,
    }

    struct StubServer {
        base_url: String,
        hits: Arc<AtomicUsize>,
        captured_auth: Arc<std::sync::Mutex<Vec<String>>>,
        captured_path: Arc<std::sync::Mutex<Vec<String>>>,
        captured_body: Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl StubServer {
        fn start(responses: Vec<StubResponse>) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
            let addr = listener.local_addr().expect("local_addr");
            let hits = Arc::new(AtomicUsize::new(0));
            let captured_auth = Arc::new(std::sync::Mutex::new(Vec::new()));
            let captured_path = Arc::new(std::sync::Mutex::new(Vec::new()));
            let captured_body = Arc::new(std::sync::Mutex::new(Vec::new()));

            let hits_bg = Arc::clone(&hits);
            let auth_bg = Arc::clone(&captured_auth);
            let path_bg = Arc::clone(&captured_path);
            let body_bg = Arc::clone(&captured_body);

            std::thread::spawn(move || {
                for response in responses {
                    let Ok((mut stream, _)) = listener.accept() else {
                        break;
                    };
                    hits_bg.fetch_add(1, Ordering::SeqCst);
                    let mut buf = Vec::new();
                    let mut tmp = [0u8; 4096];
                    let mut header_end = None;
                    let mut content_length = 0usize;
                    while let Ok(n) = stream.read(&mut tmp) {
                        if n == 0 {
                            break;
                        }
                        buf.extend_from_slice(&tmp[..n]);
                        if header_end.is_none()
                            && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                        {
                            header_end = Some(pos + 4);
                            let head = String::from_utf8_lossy(&buf[..pos]);
                            for line in head.lines() {
                                if let Some((k, v)) = line.split_once(':')
                                    && k.eq_ignore_ascii_case("content-length")
                                {
                                    content_length = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                        if let Some(end) = header_end
                            && buf.len() >= end + content_length
                        {
                            break;
                        }
                    }
                    let req_str = String::from_utf8_lossy(&buf);
                    if let Some(first) = req_str.lines().next() {
                        path_bg.lock().unwrap().push(first.to_string());
                    }
                    for line in req_str.lines() {
                        if let Some((k, v)) = line.split_once(':')
                            && k.eq_ignore_ascii_case("authorization")
                        {
                            auth_bg.lock().unwrap().push(v.trim().to_string());
                        }
                    }
                    if let Some(end) = header_end {
                        body_bg
                            .lock()
                            .unwrap()
                            .push(String::from_utf8_lossy(&buf[end..]).to_string());
                    }
                    let reason = match response.status {
                        200 => "OK",
                        500 => "Internal Server Error",
                        _ => "Error",
                    };
                    let reply = format!(
                        "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nContent-Length: \
                         {}\r\nConnection: close\r\n\r\n{}",
                        response.status,
                        reason,
                        response.body.len(),
                        response.body
                    );
                    let _ = stream.write_all(reply.as_bytes());
                }
            });

            Self {
                base_url: format!("http://{addr}/v1"),
                hits,
                captured_auth,
                captured_path,
                captured_body,
            }
        }
    }

    fn config_with_openai_stub(base_url: &str, api_key: Option<&str>) -> Config {
        let options = match api_key {
            Some(key) => serde_json::json!({ "baseURL": base_url, "apiKey": key }),
            None => serde_json::json!({ "baseURL": base_url }),
        };
        let raw = serde_json::json!({
            "imageModel": "openai/gpt-image-1",
            "provider": {
                "openai": {
                    "options": options,
                    "models": {
                        "gpt-image-1": {}
                    }
                }
            }
        })
        .to_string();
        let settings = Settings::parse(&raw);
        let mut config = Config::from_lookup(|key| match key {
            bravebot_config::env_var::SIGNING_KEY => Some("test-signing-key".to_string()),
            bravebot_config::env_var::KEY_ID => Some("test-key-id".to_string()),
            bravebot_config::env_var::ENDPOINT => Some("https://example.invalid".to_string()),
            _ => None,
        })
        .expect("config");
        config.providers = settings.providers().to_vec();
        config.image_model = settings.image_model().map(str::to_string);
        config
    }

    fn call_json(name: &str, args: serde_json::Value) -> ToolCall {
        ToolCall {
            id: Some("call_1".to_string()),
            function: ToolCallFunction {
                name: name.to_string(),
                arguments: Some(args.to_string()),
            },
            extra_content: None,
        }
    }

    fn open_policy<'a>(sink: &'a mut RecordingSink) -> Policy<'a, RecordingSink> {
        let mut routing = Routing::new();
        routing.insert_trusted("task", "test image_generate");
        Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([
                Capability::FileRead,
                Capability::FileWrite,
                Capability::WebFetch,
            ]),
            sink,
        )
        .expect("policy")
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "test helper forwards every dispatch input explicitly"
    )]
    fn run_dispatch<C: Confirmer>(
        policy: &mut Policy<'_, RecordingSink>,
        workspace: &Workspace,
        config: &Config,
        egress: &bravebot_net::Egress,
        confirmer: &mut C,
        image_model: Option<&str>,
        offered: Option<&[bravebot_aichat::protocol::Tool]>,
        mode: crate::PermissionMode,
        confine_runs: bool,
        sandbox: bravebot_sandbox::SandboxMode,
        download_cap: usize,
        cancel: &Cancel,
        call: ToolCall,
    ) -> Output {
        let skills = crate::skills::Catalogue::default();
        let mut slots = SlotStore::new();
        let mut reads = crate::conversation::ShownReads::default();
        let mut armed = 0usize;
        let mut jobs = Jobs::default();
        let mut run_directory = RunDirectory::at(workspace.root());
        let mut confined_failures = ConfinedFailures::default();
        let mut objections = Objections::default();
        let account = crate::chatgpt::AccountSession::begin();
        let live_mode = crate::LiveMode::new(mode);
        let mut tools = Tools {
            workspace,
            output_cap: OUTPUT_CAP,
            download_cap,
            deadlines: Deadlines::BUILT_IN,
            skills: &skills,
            slots: &mut slots,
            reads: &mut reads,
            chat: Chat::new(config, egress, &account),
            cancel,
            arrival: crate::interjections::Arrival::never(),
            scheduling: Scheduling::ArrangingALook,
            arming: Arming::Allowed { free: 1 },
            running: Running::Offered,
            beside: Beside::every(),
            armed: &mut armed,
            home: None,
            profile: None,
            cache: None,
            delegated: false,
            confined_to: None,
            delegate: None,
            offered,
            servers: None,
            mcp: None,
            deferred: None,
            jobs: &mut jobs,
            permission_mode: live_mode,
            vouched_channel: false,
            auto_vetting: false,
            run_directory: &mut run_directory,
            confined_failures: &mut confined_failures,
            objections: &mut objections,
            confine_runs,
            sandbox,
            asks_about_unconfined: false,
            remembering: None,
            budget_left: None,
            advising: None,
            image_model,
            classifying: None,
            typed: &[],
            messaging: None,
            keeping_links: true,
            default_repository: None,
            found: Vec::new(),
        };
        let mut reporter = IgnoreReports;
        dispatch(policy, &mut tools, confirmer, &mut reporter, &call)
    }

    #[test]
    fn image_generate_is_offered_outside_core_and_never_to_a_delegate() {
        assert!(
            !CORE.contains(&"image_generate"),
            "image_generate must stay outside CORE"
        );
        let mut table = available(
            Scheduling::ArrangingALook,
            Arming::Allowed { free: 1 },
            Deadlines::BUILT_IN,
            Running::Offered,
        );
        assert!(
            !table.iter().any(|t| t.function.name == "image_generate"),
            "image_generate must not be in default table when unconfigured"
        );
        offer_image_generate(&mut table);
        let mut offered = table;
        let deferred = Deferred::split(&mut offered, &[]);
        assert!(
            !offered.iter().any(|t| t.function.name == "image_generate"),
            "image_generate must be deferred under load_tool"
        );
        assert!(
            deferred.is_unloaded("image_generate"),
            "image_generate must be listed in Deferred"
        );

        let all_caps = Kind::Worker.capabilities();
        assert!(
            !delegate_may_call("image_generate", &all_caps, None, true, false),
            "delegates must never be allowed to call image_generate"
        );
    }

    #[test]
    fn image_generate_refused_as_unknown_when_unconfigured_even_in_plan_mode() {
        let dir = tempfile::tempdir().expect("tempdir");
        let workspace = Workspace::new(dir.path()).expect("workspace");
        let config = Config::from_lookup(|key| match key {
            bravebot_config::env_var::SIGNING_KEY => Some("test-signing-key".to_string()),
            bravebot_config::env_var::KEY_ID => Some("test-key-id".to_string()),
            bravebot_config::env_var::ENDPOINT => Some("https://example.invalid".to_string()),
            _ => None,
        })
        .expect("config");
        let egress = bravebot_net::Egress::new();
        let cancel = Cancel::new();

        for (mode, confine, sandbox) in [
            (
                crate::PermissionMode::default(),
                false,
                bravebot_sandbox::SandboxMode::default(),
            ),
            (
                crate::PermissionMode::Plan,
                false,
                bravebot_sandbox::SandboxMode::default(),
            ),
            (
                crate::PermissionMode::default(),
                true,
                bravebot_sandbox::SandboxMode::ReadOnly,
            ),
        ] {
            let mut sink = RecordingSink::new();
            let mut policy = open_policy(&mut sink);
            let mut confirmer = RecordingConfirmer::approving();
            let out = run_dispatch(
                &mut policy,
                &workspace,
                &config,
                &egress,
                &mut confirmer,
                None,
                None,
                mode,
                confine,
                sandbox,
                DOWNLOAD_CAP,
                &cancel,
                call_json(
                    "image_generate",
                    serde_json::json!({
                        "path": "out.png",
                        "prompt": "a cat",
                        "why": "test"
                    }),
                ),
            );
            let text = text_of(&mut policy, &out);
            assert!(
                text.contains("no such tool 'image_generate'"),
                "expected unknown-tool refusal, got: {text}"
            );
            assert!(confirmer.writes.is_empty());
        }
    }

    #[test]
    fn image_generate_schema_rejects_model_path_ref_plan_mode_and_read_only_sandbox() {
        let mut offered = Vec::new();
        offer_image_generate(&mut offered);
        let schema = &offered[0].function.parameters;
        let props = schema["properties"].as_object().expect("properties");
        assert!(props.contains_key("path"));
        assert!(props.contains_key("prompt"));
        assert!(props.contains_key("why"));
        assert!(!props.contains_key("model"));

        let dir = tempfile::tempdir().expect("tempdir");
        let workspace = Workspace::new(dir.path()).expect("workspace");
        let config = config_with_openai_stub("http://127.0.0.1:9/v1", Some("k"));
        let egress = bravebot_net::Egress::new();
        let cancel = Cancel::new();

        // Undeclared `model` argument refused.
        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink);
        let mut confirmer = RecordingConfirmer::approving();
        let out = run_dispatch(
            &mut policy,
            &workspace,
            &config,
            &egress,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            Some(&offered),
            crate::PermissionMode::default(),
            false,
            bravebot_sandbox::SandboxMode::default(),
            DOWNLOAD_CAP,
            &cancel,
            call_json(
                "image_generate",
                serde_json::json!({
                    "path": "out.png",
                    "prompt": "a cat",
                    "model": "other/model",
                    "why": "test"
                }),
            ),
        );
        let text = text_of(&mut policy, &out);
        assert!(text.contains("model"), "{text}");
        assert!(confirmer.writes.is_empty());

        // `path_ref` refused with its own message.
        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink);
        let mut confirmer = RecordingConfirmer::approving();
        let out = run_dispatch(
            &mut policy,
            &workspace,
            &config,
            &egress,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            Some(&offered),
            crate::PermissionMode::default(),
            false,
            bravebot_sandbox::SandboxMode::default(),
            DOWNLOAD_CAP,
            &cancel,
            call_json(
                "image_generate",
                serde_json::json!({
                    "path": "out.png",
                    "path_ref": "ref:1",
                    "prompt": "a cat",
                    "why": "test"
                }),
            ),
        );
        let text = text_of(&mut policy, &out);
        assert!(
            text.contains("image_generate takes 'path' and no reference"),
            "{text}"
        );
        assert!(confirmer.writes.is_empty());

        // Plan mode refused before asking.
        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink);
        let mut confirmer = RecordingConfirmer::approving();
        let out = run_dispatch(
            &mut policy,
            &workspace,
            &config,
            &egress,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            Some(&offered),
            crate::PermissionMode::Plan,
            false,
            bravebot_sandbox::SandboxMode::default(),
            DOWNLOAD_CAP,
            &cancel,
            call_json(
                "image_generate",
                serde_json::json!({
                    "path": "out.png",
                    "prompt": "a cat",
                    "why": "test"
                }),
            ),
        );
        let text = text_of(&mut policy, &out);
        assert!(text.contains("plan mode"), "{text}");
        assert!(confirmer.writes.is_empty());

        // Read-only sandbox refused before asking.
        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink);
        let mut confirmer = RecordingConfirmer::approving();
        let out = run_dispatch(
            &mut policy,
            &workspace,
            &config,
            &egress,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            Some(&offered),
            crate::PermissionMode::default(),
            true,
            bravebot_sandbox::SandboxMode::ReadOnly,
            DOWNLOAD_CAP,
            &cancel,
            call_json(
                "image_generate",
                serde_json::json!({
                    "path": "out.png",
                    "prompt": "a cat",
                    "why": "test"
                }),
            ),
        );
        let text = text_of(&mut policy, &out);
        assert!(text.contains("read-only"), "{text}");
        assert!(confirmer.writes.is_empty());
    }

    #[test]
    fn image_generate_refuses_private_context_before_prompting_or_sending_http() {
        let server = StubServer::start(vec![]);
        let dir = tempfile::tempdir().expect("tempdir");
        let workspace = Workspace::new(dir.path()).expect("workspace");
        let config = config_with_openai_stub(&server.base_url, Some("test-key"));
        let egress = bravebot_net::Egress::new();
        let cancel = Cancel::new();

        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink).holding(Confidentiality::Private);
        let mut confirmer = RecordingConfirmer::approving();
        let out = run_dispatch(
            &mut policy,
            &workspace,
            &config,
            &egress,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            None,
            crate::PermissionMode::default(),
            false,
            bravebot_sandbox::SandboxMode::default(),
            DOWNLOAD_CAP,
            &cancel,
            call_json(
                "image_generate",
                serde_json::json!({
                    "path": "out.png",
                    "prompt": "secret-project-apollo diagram",
                    "why": "test"
                }),
            ),
        );
        let text = text_of(&mut policy, &out);
        assert!(text.contains("refused:"), "{text}");
        assert!(!text.contains("secret-project-apollo"), "{text}");
        assert!(confirmer.writes.is_empty());
        assert_eq!(server.hits.load(Ordering::SeqCst), 0);
        let trail = format!("{:?}", sink.events());
        assert!(!trail.contains("secret-project-apollo"), "{trail}");
    }

    #[test]
    fn image_generate_refuses_unconfigured_and_non_api_key_models() {
        let dir = tempfile::tempdir().expect("tempdir");
        let workspace = Workspace::new(dir.path()).expect("workspace");
        let raw = serde_json::json!({
            "provider": {
                "chatgpt": {
                    "models": { "gpt-image-1": {} }
                },
                "anthropic": {
                    "options": { "baseURL": "https://api.anthropic.com/v1", "apiKey": "k" },
                    "models": { "claude-image": {} }
                },
                "openai-nokey": {
                    "env": ["BRAVEBOT_TEST_IMAGE_KEY_UNSET"],
                    "options": { "baseURL": "https://api.openai.com/v1" },
                    "models": { "gpt-image-1": {} }
                },
                "openai-denied": {
                    "options": { "baseURL": "https://api.openai.com/v1", "apiKey": "k" },
                    "models": { "blocked-image": {} }
                }
            }
        })
        .to_string();
        let settings = Settings::parse(&raw);
        let mut config = Config::from_lookup(|key| match key {
            bravebot_config::env_var::SIGNING_KEY => Some("test-signing-key".to_string()),
            bravebot_config::env_var::KEY_ID => Some("test-key-id".to_string()),
            bravebot_config::env_var::ENDPOINT => Some("https://example.invalid".to_string()),
            _ => None,
        })
        .expect("config");
        config.providers = settings.providers().to_vec();
        config.chatgpt_models = settings.chatgpt_models().to_vec();
        let managed = dir.path().join("managed.json");
        std::fs::write(
            &managed,
            r#"{"models": {"deny": ["openai-denied/blocked-image"]}}"#,
        )
        .expect("write managed");
        config.models = bravebot_config::Managed::at(&managed).models().clone();
        let egress = bravebot_net::Egress::new();
        let cancel = Cancel::new();

        for (model, expected_fragment) in [
            ("chatgpt/gpt-image-1", "sign-in or non-API-key"),
            ("amazon-bedrock/titan-image", "sign-in or non-API-key"),
            ("unknown-provider/foo", "no configured API-key provider"),
            ("anthropic/claude-image", "/images/generations"),
            ("openai-nokey/gpt-image-1", "no usable API key"),
            (
                "openai-denied/blocked-image",
                "settings on this machine do not allow",
            ),
        ] {
            let mut sink = RecordingSink::new();
            let mut policy = open_policy(&mut sink);
            let mut confirmer = RecordingConfirmer::approving();
            let out = run_dispatch(
                &mut policy,
                &workspace,
                &config,
                &egress,
                &mut confirmer,
                Some(model),
                None,
                crate::PermissionMode::default(),
                false,
                bravebot_sandbox::SandboxMode::default(),
                DOWNLOAD_CAP,
                &cancel,
                call_json(
                    "image_generate",
                    serde_json::json!({
                        "path": "out.png",
                        "prompt": "a cat",
                        "why": "test"
                    }),
                ),
            );
            let text = text_of(&mut policy, &out);
            assert!(
                text.contains(expected_fragment),
                "model {model}: expected '{expected_fragment}', got '{text}'"
            );
            assert!(confirmer.writes.is_empty());
        }
    }

    #[test]
    fn image_generate_checks_reach_prompts_with_model_host_path_and_respects_decline() {
        let server = StubServer::start(vec![]);
        let dir = tempfile::tempdir().expect("tempdir");
        let workspace = Workspace::new(dir.path()).expect("workspace");
        std::fs::write(dir.path().join("existing.png"), b"old").expect("seed");
        let config = config_with_openai_stub(&server.base_url, Some("test-key"));
        let egress = bravebot_net::Egress::new();
        let cancel = Cancel::new();

        // Outside workspace refused before prompting.
        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink);
        let mut confirmer = RecordingConfirmer::approving();
        let out = run_dispatch(
            &mut policy,
            &workspace,
            &config,
            &egress,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            None,
            crate::PermissionMode::default(),
            false,
            bravebot_sandbox::SandboxMode::default(),
            DOWNLOAD_CAP,
            &cancel,
            call_json(
                "image_generate",
                serde_json::json!({
                    "path": "../escape.png",
                    "prompt": "a cat",
                    "why": "test"
                }),
            ),
        );
        let text = text_of(&mut policy, &out);
        assert!(text.contains("outside the workspace"), "{text}");
        assert!(confirmer.writes.is_empty());
        assert_eq!(server.hits.load(Ordering::SeqCst), 0);

        // Decline sends no HTTP and leaves existing file untouched.
        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink);
        let mut confirmer = RecordingConfirmer::rejecting();
        let out = run_dispatch(
            &mut policy,
            &workspace,
            &config,
            &egress,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            None,
            crate::PermissionMode::default(),
            false,
            bravebot_sandbox::SandboxMode::default(),
            DOWNLOAD_CAP,
            &cancel,
            call_json(
                "image_generate",
                serde_json::json!({
                    "path": "existing.png",
                    "prompt": "a cat",
                    "why": "test"
                }),
            ),
        );
        let text = text_of(&mut policy, &out);
        assert!(text.contains("did not approve"), "{text}");
        assert_eq!(confirmer.writes.len(), 1);
        let req = &confirmer.writes[0];
        assert!(req.untrusted);
        assert!(!req.may_always);
        assert!(!req.may_edit);
        assert!(req.existing.is_some(), "overwrite state must be shown");
        assert!(
            req.path.contains("openai/gpt-image-1")
                && req.path.contains("127.0.0.1")
                && req.path.contains("existing.png"),
            "WriteRequest path must show model, host, and destination: {}",
            req.path
        );
        assert_eq!(server.hits.load(Ordering::SeqCst), 0);
        assert_eq!(
            std::fs::read(dir.path().join("existing.png")).expect("read"),
            b"old"
        );
    }

    #[test]
    fn image_generate_posts_writes_atomically_and_quarantines_written_file() {
        let png_bytes = b"\x89PNG\r\n\x1a\nFAKE_PNG_PAYLOAD_BYTES";
        let b64 = base64::engine::general_purpose::STANDARD.encode(png_bytes);
        let body = serde_json::json!({
            "data": [{
                "b64_json": b64,
                "revised_prompt": "SECRET_REVISED_PROMPT_NEVER_SHOWN"
            }],
            "usage": {
                "input_tokens": 12,
                "output_tokens": 34
            }
        })
        .to_string();
        let server = StubServer::start(vec![StubResponse { status: 200, body }]);
        let dir = tempfile::tempdir().expect("tempdir");
        let workspace = Workspace::new(dir.path()).expect("workspace");
        let config = config_with_openai_stub(&server.base_url, Some("secret-bearer-token"));
        let egress = bravebot_net::Egress::new();
        let cancel = Cancel::new();

        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink);
        let mut confirmer = RecordingConfirmer::approving();
        let out = run_dispatch(
            &mut policy,
            &workspace,
            &config,
            &egress,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            None,
            crate::PermissionMode::default(),
            false,
            bravebot_sandbox::SandboxMode::default(),
            DOWNLOAD_CAP,
            &cancel,
            call_json(
                "image_generate",
                serde_json::json!({
                    "path": "art/cat.png",
                    "prompt": "a watercolor cat",
                    "why": "test"
                }),
            ),
        );
        let text = text_of(&mut policy, &out);
        assert!(text.contains("art/cat.png"), "{text}");
        assert!(text.contains(&png_bytes.len().to_string()), "{text}");
        assert!(
            !text.contains("SECRET_REVISED_PROMPT_NEVER_SHOWN"),
            "{text}"
        );
        assert!(!text.contains("FAKE_PNG_PAYLOAD_BYTES"), "{text}");
        assert_eq!(out.usage.prompt_tokens, 12);
        assert_eq!(out.usage.completion_tokens, 34);
        assert_eq!(out.usage.total(), 46);

        // Verify HTTP request details.
        assert_eq!(server.hits.load(Ordering::SeqCst), 1);
        assert_eq!(
            server.captured_auth.lock().unwrap()[0],
            "Bearer secret-bearer-token"
        );
        assert!(
            server.captured_path.lock().unwrap()[0].starts_with("POST /v1/images/generations "),
            "{:?}",
            server.captured_path.lock().unwrap()
        );
        let sent_body: Value =
            serde_json::from_str(&server.captured_body.lock().unwrap()[0]).expect("json");
        assert_eq!(sent_body["model"], "gpt-image-1");
        assert_eq!(sent_body["prompt"], "a watercolor cat");

        // Verify file bytes and no leftover staging files.
        let saved = std::fs::read(dir.path().join("art/cat.png")).expect("saved file");
        assert_eq!(saved, png_bytes);
        let entries: Vec<_> = std::fs::read_dir(dir.path().join("art"))
            .expect("read_dir")
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(entries, vec!["cat.png"]);

        // Verify the trust map recorded the file as untrusted so a later `read_file` quarantines it.
        let read_out = run_dispatch(
            &mut policy,
            &workspace,
            &config,
            &egress,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            None,
            crate::PermissionMode::default(),
            false,
            bravebot_sandbox::SandboxMode::default(),
            DOWNLOAD_CAP,
            &cancel,
            call_json(
                "read_file",
                serde_json::json!({
                    "path": "art/cat.png",
                    "why": "check quarantine"
                }),
            ),
        );
        let read_text = text_of(&mut policy, &read_out);
        assert!(
            !read_text.contains("FAKE_PNG_PAYLOAD_BYTES"),
            "read_file must not expose untrusted image bytes: {read_text}"
        );
        assert!(
            read_out.deferred.is_some() || read_text.contains("ref:"),
            "expected quarantined reference for written image, got: {read_text}"
        );

        // Verify trail entry records model, host, and cost without quoting the prompt.
        let trail = format!("{:?}", sink.events());
        assert!(trail.contains("openai/gpt-image-1"), "{trail}");
        assert!(trail.contains("127.0.0.1"), "{trail}");
        assert!(trail.contains("46 tokens"), "{trail}");
        assert!(
            !trail.contains("watercolor"),
            "trail must not record prompt words: {trail}"
        );
    }

    #[test]
    fn image_generate_failures_leave_destination_untouched_and_hide_server_prose() {
        let oversized_b64 = base64::engine::general_purpose::STANDARD.encode(vec![0xABu8; 256]);
        let server = StubServer::start(vec![
            StubResponse {
                status: 500,
                body: r#"{"error":{"message":"SENSITIVE_UPSTREAM_ERROR_PROSE"}}"#.to_string(),
            },
            StubResponse {
                status: 200,
                body: r#"{"data":[{"url":"https://evil.example/a.png"}]}"#.to_string(),
            },
            StubResponse {
                status: 200,
                body: serde_json::json!({"data": [{"b64_json": oversized_b64}]}).to_string(),
            },
        ]);

        let dir = tempfile::tempdir().expect("tempdir");
        let workspace = Workspace::new(dir.path()).expect("workspace");
        let dest = dir.path().join("out.png");
        std::fs::write(&dest, b"original-bytes").expect("seed");
        let config = config_with_openai_stub(&server.base_url, Some("k"));
        let egress = bravebot_net::Egress::new();
        let cancel = Cancel::new();

        // 1. HTTP 500 hides upstream prose.
        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink);
        let mut confirmer = RecordingConfirmer::approving();
        let out = run_dispatch(
            &mut policy,
            &workspace,
            &config,
            &egress,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            None,
            crate::PermissionMode::default(),
            false,
            bravebot_sandbox::SandboxMode::default(),
            128,
            &cancel,
            call_json(
                "image_generate",
                serde_json::json!({ "path": "out.png", "prompt": "a cat", "why": "test" }),
            ),
        );
        let text = text_of(&mut policy, &out);
        assert!(text.contains("HTTP 500"), "{text}");
        assert!(!text.contains("SENSITIVE_UPSTREAM_ERROR_PROSE"), "{text}");
        assert_eq!(std::fs::read(&dest).unwrap(), b"original-bytes");

        // 2. Malformed response (missing b64_json) leaves destination untouched and no staging file.
        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink);
        let mut confirmer = RecordingConfirmer::approving();
        let out = run_dispatch(
            &mut policy,
            &workspace,
            &config,
            &egress,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            None,
            crate::PermissionMode::default(),
            false,
            bravebot_sandbox::SandboxMode::default(),
            128,
            &cancel,
            call_json(
                "image_generate",
                serde_json::json!({ "path": "out.png", "prompt": "a cat", "why": "test" }),
            ),
        );
        let text = text_of(&mut policy, &out);
        assert!(text.contains("unusable response"), "{text}");
        assert_eq!(std::fs::read(&dest).unwrap(), b"original-bytes");

        // 3. Oversized decoded image (256 > cap 128) leaves destination untouched.
        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink);
        let mut confirmer = RecordingConfirmer::approving();
        let out = run_dispatch(
            &mut policy,
            &workspace,
            &config,
            &egress,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            None,
            crate::PermissionMode::default(),
            false,
            bravebot_sandbox::SandboxMode::default(),
            128,
            &cancel,
            call_json(
                "image_generate",
                serde_json::json!({ "path": "out.png", "prompt": "a cat", "why": "test" }),
            ),
        );
        let text = text_of(&mut policy, &out);
        assert!(text.contains("larger than the 128 bytes"), "{text}");
        assert_eq!(std::fs::read(&dest).unwrap(), b"original-bytes");

        // 4. Pre-cancelled token leaves destination untouched.
        let stopped = Cancel::new();
        stopped.cancel();
        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink);
        let mut confirmer = RecordingConfirmer::approving();
        let out = run_dispatch(
            &mut policy,
            &workspace,
            &config,
            &egress,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            None,
            crate::PermissionMode::default(),
            false,
            bravebot_sandbox::SandboxMode::default(),
            128,
            &stopped,
            call_json(
                "image_generate",
                serde_json::json!({ "path": "out.png", "prompt": "a cat", "why": "test" }),
            ),
        );
        let text = text_of(&mut policy, &out);
        assert!(text.contains("cancelled"), "{text}");
        assert_eq!(std::fs::read(&dest).unwrap(), b"original-bytes");

        // Verify no leftover staging files in workspace root.
        let entries: Vec<_> = std::fs::read_dir(dir.path())
            .expect("read_dir")
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(entries, vec!["out.png"]);
    }
}
