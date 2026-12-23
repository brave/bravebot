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
    Produced, Purpose, Tools, confirmed, keep_the_note, named_argument, names, path_argument,
    refuse_denied_path, untrusted_argument, what_next, workspace_failure, write_is_protected,
};
use crate::confirm::{Confirmer, Intent, WriteRequest};
use crate::diff::Diff;
use bravebot_aichat::images::{
    EditBodyError, ImageError, MAX_EDIT_REQUEST_BYTES, ReferenceImage, edit_body,
    generate as generate_image, needs_b64_json_response_format,
};
use bravebot_config::provider::Credential;
use bravebot_core::event::Sink;
use bravebot_core::policy::Policy;
use bravebot_net::EgressError;
use serde_json::Value;
use std::io::Write as _;
use std::time::Duration;

/// How long one `/images/generations` response may take to arrive.
const IMAGE_GENERATE_WITHIN: Duration = Duration::from_secs(300);

/// The frames an animated GIF may have (IMAGEGEN-11).
const FRAME_COUNTS: std::ops::RangeInclusive<u64> = 2..=16;

/// The milliseconds one frame of an animated GIF may last (IMAGEGEN-11).
const FRAME_DURATIONS_MS: std::ops::RangeInclusive<u64> = 20..=2000;

/// The most reference images one edit may name (IMAGEGEN-12).
const MAX_REFERENCE_IMAGES: usize = 4;

/// The most bytes one reference image may hold (IMAGEGEN-12).
const MAX_REFERENCE_IMAGE_BYTES: usize = 8 * 1024 * 1024;

/// The media types a reference image may have, taken from its extension and never from its bytes.
const REFERENCE_MEDIA: [&str; 3] = ["image/png", "image/jpeg", "image/webp"];

/// One reference image a call names, checked before the person is asked (IMAGEGEN-12).
struct Reference {
    /// The path as the planner wrote it, which is what the person is shown and what is endorsed.
    shown: String,
    /// The same path promoted for a confined read.
    path: bravebot_core::Labelled<String>,
    file_name: String,
    media: &'static str,
}

/// Read `reference_paths` from the call: each a confined workspace file the rules do not deny, a
/// picture by its extension, and within the size limits, decided before the person is asked and
/// before any file is opened for its bytes.
///
/// `Ok` of an empty list is a call that edits nothing. The paths are routing and the person approves
/// each one by name, so a path the planner wrote cannot reach a file the person was not shown.
fn references_requested<S: Sink>(
    policy: &mut Policy<'_, S>,
    workspace: &crate::workspace::Workspace,
    arguments: &Value,
) -> Result<Vec<Reference>, Box<Produced>> {
    let refuse = |text: String| Box::new(Produced::problem(text));
    let items = match arguments.get("reference_paths") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(items)) => items,
        Some(_) => {
            return Err(refuse(
                "error: 'reference_paths' is a list of workspace file paths".to_string(),
            ));
        }
    };
    if items.is_empty() || items.len() > MAX_REFERENCE_IMAGES {
        return Err(refuse(format!(
            "error: 'reference_paths' names from 1 to {MAX_REFERENCE_IMAGES} files, or is left out \
             for an image made from the prompt alone"
        )));
    }
    let mut found: Vec<Reference> = Vec::with_capacity(items.len());
    for item in items {
        let Some(text) = item.as_str().filter(|text| !text.trim().is_empty()) else {
            return Err(refuse(
                "error: 'reference_paths' is a list of workspace file paths".to_string(),
            ));
        };
        let field = "reference_paths";
        let shown = policy
            .read_planner_argument(
                "image_generate",
                field,
                &untrusted_argument(text.to_string()),
            )
            .map_err(|denial| refuse(format!("refused: {denial}")))?;
        refuse_denied_path(policy, workspace, Purpose::Read, &shown).map_err(refuse)?;
        let shown = workspace.climbed_to(&shown).unwrap_or(shown);
        let media = bravebot_filetype::by_name::media_for(&shown)
            .filter(|media| REFERENCE_MEDIA.contains(media))
            .ok_or_else(|| {
                refuse(
                    "error: a reference image is a .png, .jpg, .jpeg or .webp file, so nothing \
                     was sent"
                        .to_string(),
                )
            })?;
        if found.iter().any(|earlier| earlier.shown == shown) {
            return Err(refuse(
                "error: 'reference_paths' names the same file twice, so nothing was sent"
                    .to_string(),
            ));
        }
        let _len = workspace
            .reference_image_len(&shown, MAX_REFERENCE_IMAGE_BYTES)
            .map_err(|failure| {
                refuse(workspace_failure(
                    policy,
                    "image_generate",
                    field,
                    &failure,
                    &shown,
                ))
            })?;
        let path = policy
            .promote_confined_read("image_generate", field, &untrusted_argument(shown.clone()))
            .map_err(|denial| refuse(format!("refused: {denial}")))?;
        let file_name = shown
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(shown.as_str())
            .to_string();
        found.push(Reference {
            shown,
            path,
            file_name,
            media,
        });
    }
    Ok(found)
}

/// The animated GIF a call asks for: how many frames and how long each lasts.
///
/// Both numbers are JSON literals read off the call, held to a fixed range, and shown to the person
/// with the model and host, so nothing here is content (IMAGEGEN-11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Animation {
    frame_count: u64,
    frame_duration_ms: u64,
}

/// Read `output_format`, `frame_count` and `frame_duration_ms` from the call.
///
/// `Ok(None)` is a still image. A GIF is asked for only where the person's own settings allow it
/// (`imageGif`), the destination ends in `.gif`, and both numbers are given inside their range. The
/// refusal is decided from the call and the settings alone, before the person is asked and before
/// any request is sent.
fn animation_requested(
    config: &bravebot_config::Config,
    arguments: &Value,
    proposed_path: &str,
) -> Result<Option<Animation>, Box<Produced>> {
    let refuse = |text: String| Box::new(Produced::problem(text));
    let count = arguments.get("frame_count").filter(|v| !v.is_null());
    let duration = arguments.get("frame_duration_ms").filter(|v| !v.is_null());
    let wants_gif = match arguments.get("output_format") {
        None | Some(Value::Null) => false,
        Some(Value::String(word)) if word == "gif" => true,
        Some(_) => {
            return Err(refuse(
                "error: 'output_format' is \"gif\", or left out for a still image".to_string(),
            ));
        }
    };
    if !wants_gif {
        if count.is_some() || duration.is_some() {
            return Err(refuse(
                "error: 'frame_count' and 'frame_duration_ms' apply only with \
                 output_format \"gif\""
                    .to_string(),
            ));
        }
        return Ok(None);
    }
    if !config.image_gif {
        return Err(refuse(
            "refused: animated GIF output is not enabled. The person turns it on with imageGif \
             in ~/.bravebot/settings.json; do not retry until they have."
                .to_string(),
        ));
    }
    if !proposed_path.to_ascii_lowercase().ends_with(".gif") {
        return Err(refuse(
            "error: an animated GIF is saved to a path ending in .gif, so nothing was sent"
                .to_string(),
        ));
    }
    let within = |value: Option<&Value>, range: &std::ops::RangeInclusive<u64>| {
        value.and_then(Value::as_u64).filter(|n| range.contains(n))
    };
    let Some(frame_count) = within(count, &FRAME_COUNTS) else {
        return Err(refuse(format!(
            "error: 'frame_count' is required with output_format \"gif\" and is a whole number \
             from {} to {}",
            FRAME_COUNTS.start(),
            FRAME_COUNTS.end()
        )));
    };
    let Some(frame_duration_ms) = within(duration, &FRAME_DURATIONS_MS) else {
        return Err(refuse(format!(
            "error: 'frame_duration_ms' is required with output_format \"gif\" and is a whole \
             number of milliseconds from {} to {}",
            FRAME_DURATIONS_MS.start(),
            FRAME_DURATIONS_MS.end()
        )));
    };
    Ok(Some(Animation {
        frame_count,
        frame_duration_ms,
    }))
}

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

struct ImageEndpoint {
    url: String,
    /// Where an edit request goes, for a call that names reference images (IMAGEGEN-12).
    edits_url: String,
    host: String,
    wire_model: String,
    auth_header: Option<(&'static str, String)>,
    extra_headers: Vec<(String, bravebot_config::Secret)>,
}

fn resolve_image_endpoint(
    config: &bravebot_config::Config,
    configured_model: &str,
) -> Result<ImageEndpoint, Box<Produced>> {
    resolve_image_endpoint_with(config, configured_model, |name| std::env::var(name))
}

/// Resolve the endpoint, reading each environment variable the provider names through `lookup`.
///
/// A variable that is set to something that is not text is told apart from one that is not set: the
/// provider's header and credential interfaces carry text only, so a value that cannot be carried is
/// refused here, before the person is asked, rather than dropped from the request.
fn resolve_image_endpoint_with(
    config: &bravebot_config::Config,
    configured_model: &str,
    lookup: impl Fn(&str) -> Result<String, std::env::VarError>,
) -> Result<ImageEndpoint, Box<Produced>> {
    let (provider, wire_model) = match config.image_provider_for(configured_model) {
        Ok(found) => found,
        Err(bravebot_config::ImageProviderError::Refused(_, why)) => {
            return Err(Box::new(Produced::problem(match why {
                bravebot_config::ModelRefusal::Retrieves => {
                    "refused: the configured image model searches the web before replying, so it \
                     is not used."
                }
                _ => {
                    "refused: the settings on this machine do not allow the configured image model."
                }
            })));
        }
        Err(bravebot_config::ImageProviderError::NonApiKeyRoute) => {
            return Err(Box::new(Produced::problem(
                "refused: the configured image model uses a sign-in or non-API-key route that \
                 image_generate does not support. Configure an API-key provider model in \
                 imageModel.",
            )));
        }
        Err(bravebot_config::ImageProviderError::NoProvider) => {
            return Err(Box::new(Produced::problem(
                "refused: no configured API-key provider serves the configured image model. \
                 Configure an API-key provider and imageModel in settings.json.",
            )));
        }
        Err(bravebot_config::ImageProviderError::UnsupportedProtocol) => {
            return Err(Box::new(Produced::problem(
                "refused: the configured image model's provider does not serve OpenAI-style \
                 /images/generations requests.",
            )));
        }
    };
    let not_text = std::cell::Cell::new(false);
    let reading = |name: &str| match lookup(name) {
        Ok(value) => Some(value),
        Err(std::env::VarError::NotPresent) => None,
        Err(std::env::VarError::NotUnicode(_)) => {
            not_text.set(true);
            None
        }
    };
    let credential = provider.credential(reading);
    let extra_headers = provider.request_headers(reading);
    if not_text.get() {
        return Err(Box::new(Produced::problem(
            "refused: an environment variable the configured image model's provider reads holds \
             a value that is not text, so nothing was sent.",
        )));
    }
    let credential = match credential {
        Credential::Token(token) => Some(token),
        Credential::NotNeeded => None,
        Credential::Absent | Credential::KeyFileUnusable(_) => {
            return Err(Box::new(Produced::problem(
                "refused: the configured image model's provider has no usable API key.",
            )));
        }
    };
    let url = provider.images_generations_url_in(reading).map_err(|_| {
        Box::new(Produced::problem(
            "refused: the configured image model's provider names a host variable that is \
             unset or is not an http URL, so nothing was sent.",
        )) as Box<Produced>
    })?;
    let edits_url = provider.images_edits_url_in(reading).map_err(|_| {
        Box::new(Produced::problem(
            "refused: the configured image model's provider names a host variable that is \
             unset or is not an http URL, so nothing was sent.",
        )) as Box<Produced>
    })?;
    let host = bravebot_core::url::host_of(&url).unwrap_or_default();
    let auth_header = credential
        .as_ref()
        .map(|token| provider.credential_header(token.expose()));
    Ok(ImageEndpoint {
        url,
        edits_url,
        host,
        wire_model: wire_model.to_string(),
        auth_header,
        extra_headers,
    })
}

/// The fields an image request carries beside the prompt: the model, the base64 reply where the
/// family needs it asked for, and the GIF controls where a GIF is wanted.
fn image_fields(
    endpoint: &ImageEndpoint,
    prompt: &str,
    animation: Option<Animation>,
) -> Vec<(&'static str, String)> {
    let mut fields = vec![
        ("model", endpoint.wire_model.clone()),
        ("prompt", prompt.to_string()),
    ];
    if needs_b64_json_response_format(&endpoint.wire_model) {
        fields.push(("response_format", "b64_json".to_string()));
    }
    if let Some(animation) = animation {
        fields.push(("output_format", "gif".to_string()));
        fields.push(("frame_count", animation.frame_count.to_string()));
        fields.push(("frame_duration_ms", animation.frame_duration_ms.to_string()));
    }
    fields
}

/// The `/images/edits` request for a call that names reference images: the same fields as a
/// generation, as `multipart/form-data`, with one `image[]` part for each file (IMAGEGEN-12).
fn build_edit_request(
    endpoint: &ImageEndpoint,
    prompt: &str,
    animation: Option<Animation>,
    images: &[ReferenceImage],
) -> Result<bravebot_net::Request, Box<Produced>> {
    let fields = image_fields(endpoint, prompt, animation);
    let borrowed: Vec<(&str, &str)> = fields
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    let body = match edit_body(&borrowed, images, MAX_EDIT_REQUEST_BYTES) {
        Ok(body) => body,
        Err(EditBodyError::TooLarge { cap }) => {
            return Err(Box::new(Produced::problem(format!(
                "error: the edit request is larger than the {cap} bytes one edit may send, so \
                 nothing was sent."
            ))));
        }
    };
    let mut http = bravebot_net::Request::post(&endpoint.edits_url, body.bytes)
        .for_purpose(bravebot_net::Purpose::ImageGeneration)
        .header("content-type", body.content_type)
        .header("accept", "application/json")
        .refusing_redirects()
        .with_client_certificate()
        .stream_within(IMAGE_GENERATE_WITHIN);
    if let Some((name, value)) = &endpoint.auth_header {
        http = http.socket_header(*name, value);
    }
    for (name, value) in &endpoint.extra_headers {
        http = http.socket_header(name, value.expose());
    }
    Ok(http)
}

fn build_image_request(
    endpoint: &ImageEndpoint,
    prompt: &str,
    animation: Option<Animation>,
) -> Result<bravebot_net::Request, Box<Produced>> {
    let mut body = if needs_b64_json_response_format(&endpoint.wire_model) {
        serde_json::json!({
            "model": endpoint.wire_model,
            "prompt": prompt,
            "response_format": "b64_json",
        })
    } else {
        serde_json::json!({
            "model": endpoint.wire_model,
            "prompt": prompt,
        })
    };
    if let (Some(animation), Some(fields)) = (animation, body.as_object_mut()) {
        fields.insert("output_format".into(), "gif".into());
        fields.insert("frame_count".into(), animation.frame_count.into());
        fields.insert(
            "frame_duration_ms".into(),
            animation.frame_duration_ms.into(),
        );
    }
    let Ok(payload) = serde_json::to_vec(&body) else {
        return Err(Box::new(Produced::problem(
            "error: could not encode the image generation request, so nothing was saved.",
        )));
    };

    let mut http = bravebot_net::Request::post(&endpoint.url, payload)
        .for_purpose(bravebot_net::Purpose::ImageGeneration)
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .refusing_redirects()
        .with_client_certificate()
        .stream_within(IMAGE_GENERATE_WITHIN);
    if let Some((name, value)) = &endpoint.auth_header {
        http = http.socket_header(*name, value);
    }
    for (name, value) in &endpoint.extra_headers {
        http = http.socket_header(name, value.expose());
    }
    Ok(http)
}

fn image_error_problem(error: ImageError, download_cap: usize) -> Produced {
    match error {
        ImageError::Egress(error) => egress_failure(&error),
        ImageError::TooLarge { .. } => Produced::problem(format!(
            "error: the generated image is larger than the {download_cap} bytes allowed, so \
             nothing was saved. Do not retry; say that the limit is download.maxBytes in \
             settings.json."
        )),
        ImageError::Cancelled { .. } => {
            Produced::problem("error: image generation was cancelled, so nothing was saved.")
        }
        ImageError::Malformed { .. } => Produced::problem(
            "error: the image generation service returned an unusable response, so nothing was \
             saved.",
        ),
        ImageError::Failed => Produced::problem(
            "error: receiving the generated image failed part-way, so nothing was saved.",
        ),
    }
}

/// What the person is asked to approve for one call: where the request goes, what it sends, and the
/// file the result replaces or creates.
struct Approval<'a> {
    configured_model: &'a str,
    host: &'a str,
    proposed_path: &'a str,
    replaces: bool,
    prompt: &'a str,
    animation: Option<Animation>,
    /// The reference images the request sends, by path, shown beside the model and host.
    references: &'a [Reference],
}

fn confirm_image_generate<S: Sink, C: Confirmer>(
    policy: &mut Policy<'_, S>,
    tools: &Tools<'_>,
    confirmer: &mut C,
    approval: &Approval<'_>,
) -> Result<bool, Box<Produced>> {
    let Approval {
        configured_model,
        host,
        proposed_path,
        replaces,
        prompt,
        animation,
        references,
    } = *approval;
    // Every file the request uploads is named, so the yes covers exactly those files.
    let edit = if references.is_empty() {
        String::new()
    } else {
        let names: Vec<&str> = references.iter().map(|r| r.shown.as_str()).collect();
        format!(" [reference_paths={}]", names.join(", "))
    };
    // The format and both numbers are part of what the person approves, beside the model and host.
    let format = animation
        .map(|a| {
            format!(
                " [output_format=gif frame_count={} frame_duration_ms={}]",
                a.frame_count, a.frame_duration_ms
            )
        })
        .unwrap_or_default();
    // Always put to the person, whatever the trust map would have said about the path: the
    // generated bytes are untrusted and the call spends money at an external service.
    let request = WriteRequest {
        written_since_checkout: false,
        intent: Intent::of_a_write(replaces),
        existing: replaces.then(String::new),
        // The destination alone, so every front end draws it as it draws any other path. The
        // model and the host are on the outgoing request's destination.
        path: proposed_path.to_string(),
        contents: String::new(),
        diff: Diff::compute("", ""),
        untrusted: true,
        remark: None,
        protected: write_is_protected(tools.workspace, proposed_path),
        credentials: Vec::new(),
        may_always: false,
        record: None,
        may_edit: false,
        // The prompt is what the approval sends, so it is on the screen the person answers.
        outgoing: Some(crate::confirm::Outgoing {
            to: format!("{configured_model} @ {host}{format}{edit}"),
            text: prompt.to_string(),
        }),
    };
    let mode = tools.permission_mode.get();
    let (answer, who) = confirmer.confirm_personal_write_noting_the_mode(&request);
    let answered_by = crate::confirm::answered_by(who, || {
        crate::permission_mode::Unasked::for_mode(mode)
            .personal_write_noting_the_mode()
            .map(|(_, name)| name)
    });
    let person_asked = answered_by.is_none();
    policy.record_answer(answered_by);
    keep_the_note(policy, "image_generate", answer.approved(), answer.note());
    if !answer.approved() {
        policy.refuse_unapproved_write("image_generate");
        return Err(Box::new(Produced::problem(format!(
            "refused: the user did not approve generating an image there. Do not retry the same \
             request{}",
            what_next(answer.note().is_some())
        ))));
    }
    Ok(person_asked)
}

struct WriteContext<'a> {
    configured_model: &'a str,
    host: &'a str,
    path: &'a bravebot_core::Labelled<String>,
    shown_path: &'a str,
    proposed_path: &'a str,
    replaces: bool,
    prepared: crate::workspace::Prepared,
    reach: &'a crate::workspace::Aimed,
    prompt_chars: usize,
}

#[cfg(test)]
std::thread_local! {
    static AFTER_GENERATE_HOOK: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
    static AFTER_WRITE_HOOK: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
fn run_after_generate_hook() {
    let hook = AFTER_GENERATE_HOOK.with(|cell| cell.borrow_mut().take());
    if let Some(hook) = hook {
        hook();
    }
}

#[cfg(test)]
fn run_after_write_hook() {
    let hook = AFTER_WRITE_HOOK.with(|cell| cell.borrow_mut().take());
    if let Some(hook) = hook {
        hook();
    }
}

fn write_generated_image<S: Sink>(
    policy: &mut Policy<'_, S>,
    workspace: &crate::workspace::Workspace,
    cancel: &bravebot_core::cancel::Cancel,
    ctx: &WriteContext<'_>,
    generated: bravebot_aichat::images::GeneratedImage,
) -> Produced {
    let written_bytes = generated.byte_count;
    let usage = generated.usage;
    // The provider already completed generation and billed tokens, so record the trail entry
    // and attach usage even if cancellation or a local write failure prevents saving.
    policy.record_image_generate(
        ctx.configured_model,
        ctx.host,
        usage.total(),
        ctx.prompt_chars,
    );

    if cancel.is_cancelled() {
        return image_error_problem(ImageError::Cancelled { usage: None }, 0)
            .costing(crate::outcome::Purpose::Image, usage);
    }

    // The approval is the path's authority, and it is bound to this exact value (WRITE-3).
    policy.issue_grant("file_write", "path", ctx.proposed_path.to_string());

    let image_bytes = generated.bytes;
    let outcome = workspace.write_streamed_endorsed(
        policy,
        ctx.path,
        image_bytes.label(),
        Some(ctx.prepared),
        Some(ctx.reach),
        |file, proof| {
            let bytes = image_bytes.declassify(proof);
            file.write_all(&bytes)?;
            #[cfg(test)]
            run_after_write_hook();
            if cancel.is_cancelled() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Interrupted,
                    "image generation cancelled",
                ));
            }
            Ok(())
        },
    );

    match outcome {
        Ok(landed) => {
            workspace.record_write(Some(ctx.shown_path));
            let verb = if ctx.replaces { "replaced" } else { "created" };
            confirmed(
                format!(
                    "{verb} {} with {written_bytes} bytes generated by {}. It is written and \
                     quarantined: you cannot read it, and there is nothing further to do for it.",
                    ctx.shown_path, ctx.configured_model
                ),
                format!("{written_bytes} bytes, {}", ctx.configured_model),
            )
            .marked_untrusted(true)
            .costing(crate::outcome::Purpose::Image, usage)
            .having_changed_a_file_at(workspace, &landed)
        }
        Err(_) if cancel.is_cancelled() => {
            image_error_problem(ImageError::Cancelled { usage: None }, 0)
                .costing(crate::outcome::Purpose::Image, usage)
        }
        Err(e) => Produced::problem(workspace_failure(
            policy,
            "image_generate",
            "path",
            &e,
            ctx.shown_path,
        ))
        .costing(crate::outcome::Purpose::Image, usage),
    }
}

/// Turn a failed [`generate_image`] call into a tool problem, recording any token usage the
/// endpoint reported before the failure (IMAGEGEN-9).
fn record_failed_image_generate<S: Sink>(
    policy: &mut Policy<'_, S>,
    error: bravebot_aichat::images::ImageError,
    download_cap: usize,
    configured_model: &str,
    host: &str,
    prompt_chars: usize,
) -> Produced {
    let usage = error.completed_usage();
    let mut problem = image_error_problem(error, download_cap);
    if let Some(usage) = usage {
        policy.record_image_generate(configured_model, host, usage.total(), prompt_chars);
        problem = problem.costing(crate::outcome::Purpose::Image, usage);
    }
    problem
}

/// Refuse a destination the person could not be asked about: one outside the workspace, or one
/// that is already a directory and so cannot take the staged file (TRUST-10).
///
/// Decided before the person is asked and before the request is sent, so a billed generation is
/// never spent on a path that cannot hold it. A destination that changes while the request is in
/// flight is still handled when the file is written.
fn refuse_a_destination_that_cannot_be_saved<S: Sink>(
    policy: &mut Policy<'_, S>,
    workspace: &crate::workspace::Workspace,
    proposed_path: &str,
    shown_path: &str,
) -> Option<Produced> {
    let failure = match workspace.resolve(proposed_path) {
        Err(unreachable) => unreachable,
        Ok(resolved) if resolved.is_dir() => crate::workspace::WorkspaceError::Invalid {
            path: shown_path.to_string(),
            reason: "is a directory, not a file",
        },
        Ok(_) => return None,
    };
    Some(Produced::problem(workspace_failure(
        policy,
        "image_generate",
        "path",
        &failure,
        shown_path,
    )))
}

#[expect(
    clippy::too_many_lines,
    reason = "one call's checks in the order the spec gives them, each before the next can run"
)]
pub(super) fn image_generate<S: Sink, C: Confirmer>(
    policy: &mut Policy<'_, S>,
    tools: &mut Tools<'_>,
    confirmer: &mut C,
    configured_model: &str,
    arguments: &Value,
) -> Produced {
    // Decided on the call as it arrived: a reference of any type is a reference, and reading it
    // as text first would turn a value that is not a string into an absent one.
    if names(arguments, "path_ref") {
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
    let endpoint = match resolve_image_endpoint(tools.chat.config, configured_model) {
        Ok(endpoint) => endpoint,
        Err(refusal) => return *refusal,
    };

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

    if let Some(refusal) =
        refuse_a_destination_that_cannot_be_saved(policy, workspace, &proposed_path, &shown_path)
    {
        return refusal;
    }

    let animation = match animation_requested(tools.chat.config, arguments, &proposed_path) {
        Ok(animation) => animation,
        Err(refusal) => return *refusal,
    };

    let references = match references_requested(policy, workspace, arguments) {
        Ok(references) => references,
        Err(refusal) => return *refusal,
    };

    // What the file holds now is not read: it is replaced whole, and the person is told so.
    let (replaces, approved_at) = policy.capture_files(|_, capture| {
        (
            workspace.names_a_file(&proposed_path),
            capture.stamp_of(&workspace.trust_key(&proposed_path)),
        )
    });
    let reach = workspace.reach_of(&proposed_path);

    let person_asked = match confirm_image_generate(
        policy,
        tools,
        confirmer,
        &Approval {
            configured_model,
            host: &endpoint.host,
            proposed_path: &proposed_path,
            replaces,
            prompt: &prompt,
            animation,
            references: &references,
        },
    ) {
        Ok(asked) => asked,
        Err(refusal) => return *refusal,
    };

    let http = if references.is_empty() {
        build_image_request(&endpoint, &prompt, animation)
    } else {
        // The yes named each of these files. One endorsement for each exact path is what lets its
        // bytes out, and the person's answer is the only thing that issues them.
        let mut images = Vec::with_capacity(references.len());
        for reference in &references {
            policy.issue_grant("image_generate", "reference_paths", reference.shown.clone());
        }
        for reference in &references {
            let read =
                workspace.read_reference_image(policy, &reference.path, MAX_REFERENCE_IMAGE_BYTES);
            let bytes = match read {
                Ok(bytes) => bytes,
                Err(failure) => {
                    return Produced::problem(workspace_failure(
                        policy,
                        "image_generate",
                        "reference_paths",
                        &failure,
                        &reference.shown,
                    ));
                }
            };
            let bytes = match policy.release_reference_image(
                "image_generate",
                "reference_paths",
                &reference.shown,
                bytes,
            ) {
                Ok(bytes) => bytes,
                Err(denial) => return Produced::problem(format!("refused: {denial}")),
            };
            images.push(ReferenceImage {
                file_name: reference.file_name.clone(),
                media: reference.media,
                bytes,
            });
        }
        build_edit_request(&endpoint, &prompt, animation, &images)
    };
    let http = match http {
        Ok(http) => http,
        Err(problem) => return *problem,
    };

    let prompt_chars = prompt.chars().count();
    let generated = match generate_image(
        policy,
        tools.chat.egress,
        http,
        tools.download_cap,
        Some(tools.cancel),
    ) {
        Ok(generated) => generated,
        Err(error) => {
            return record_failed_image_generate(
                policy,
                error,
                tools.download_cap,
                configured_model,
                &endpoint.host,
                prompt_chars,
            );
        }
    };
    #[cfg(test)]
    run_after_generate_hook();

    write_generated_image(
        policy,
        workspace,
        tools.cancel,
        &WriteContext {
            configured_model,
            host: &endpoint.host,
            path: &path,
            shown_path: &shown_path,
            proposed_path: &proposed_path,
            replaces,
            prepared: crate::workspace::Prepared::new(approved_at, person_asked),
            reach: &reach,
            prompt_chars,
        },
        generated,
    )
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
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

    #[track_caller]
    fn assert_image_charge(output: &Output, tokens: u64) {
        assert_eq!(output.usage.total(), tokens);
        assert_eq!(output.purpose, crate::outcome::Purpose::Image);
    }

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
        extra_headers: Vec<(String, String)>,
        before_reply: Option<Box<dyn FnOnce() + Send>>,
    }

    impl StubResponse {
        fn new(status: u16, body: String) -> Self {
            Self {
                status,
                body,
                extra_headers: Vec::new(),
                before_reply: None,
            }
        }

        fn redirect(location: String) -> Self {
            Self {
                status: 302,
                body: String::new(),
                extra_headers: vec![("Location".to_string(), location)],
                before_reply: None,
            }
        }

        fn with_before_reply(
            status: u16,
            body: String,
            hook: impl FnOnce() + Send + 'static,
        ) -> Self {
            Self {
                status,
                body,
                extra_headers: Vec::new(),
                before_reply: Some(Box::new(hook)),
            }
        }
    }

    type CapturedHeaders = Arc<std::sync::Mutex<Vec<Vec<(String, String)>>>>;

    struct StubServer {
        addr: std::net::SocketAddr,
        base_url: String,
        hits: Arc<AtomicUsize>,
        captured_auth: Arc<std::sync::Mutex<Vec<String>>>,
        captured_headers: CapturedHeaders,
        captured_path: Arc<std::sync::Mutex<Vec<String>>>,
        captured_body: Arc<std::sync::Mutex<Vec<String>>>,
        stop: Arc<std::sync::atomic::AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    impl Drop for StubServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(handle) = self.thread.take() {
                drop(handle.join());
            }
        }
    }

    impl StubServer {
        #[expect(clippy::too_many_lines, reason = "local HTTP test stub")]
        fn start(responses: Vec<StubResponse>) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
            listener.set_nonblocking(true).expect("nonblocking stub");
            let addr = listener.local_addr().expect("local_addr");
            let hits = Arc::new(AtomicUsize::new(0));
            let captured_auth = Arc::new(std::sync::Mutex::new(Vec::new()));
            let captured_headers = Arc::new(std::sync::Mutex::new(Vec::new()));
            let captured_path = Arc::new(std::sync::Mutex::new(Vec::new()));
            let captured_body = Arc::new(std::sync::Mutex::new(Vec::new()));
            let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));

            let hits_bg = Arc::clone(&hits);
            let auth_bg = Arc::clone(&captured_auth);
            let headers_bg = Arc::clone(&captured_headers);
            let path_bg = Arc::clone(&captured_path);
            let body_bg = Arc::clone(&captured_body);
            let stop_bg = Arc::clone(&stop);

            let thread = std::thread::spawn(move || {
                let mut responses = responses.into_iter();
                loop {
                    if stop_bg.load(Ordering::SeqCst) {
                        break;
                    }
                    let mut stream = match listener.accept() {
                        Ok((stream, _)) => stream,
                        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(5));
                            continue;
                        }
                        Err(_) => break,
                    };
                    drop(stream.set_nonblocking(false));
                    drop(stream.set_read_timeout(Some(Duration::from_secs(2))));
                    drop(stream.set_write_timeout(Some(Duration::from_secs(2))));
                    if stop_bg.load(Ordering::SeqCst) {
                        break;
                    }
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
                    let mut req_headers = Vec::new();
                    for line in req_str.lines().skip(1) {
                        if line.is_empty() {
                            break;
                        }
                        if let Some((k, v)) = line.split_once(':') {
                            let name = k.trim().to_ascii_lowercase();
                            let value = v.trim().to_string();
                            if name == "authorization" {
                                auth_bg.lock().unwrap().push(value.clone());
                            }
                            req_headers.push((name, value));
                        }
                    }
                    headers_bg.lock().unwrap().push(req_headers);
                    if let Some(end) = header_end {
                        body_bg
                            .lock()
                            .unwrap()
                            .push(String::from_utf8_lossy(&buf[end..]).to_string());
                    }
                    let response = responses.next().unwrap_or_else(|| {
                        StubResponse::new(500, r#"{"error":"unexpected request"}"#.to_string())
                    });
                    if let Some(hook) = response.before_reply {
                        hook();
                    }
                    let reason = match response.status {
                        200 => "OK",
                        302 => "Found",
                        500 => "Internal Server Error",
                        _ => "Error",
                    };
                    let mut extra = String::new();
                    for (k, v) in &response.extra_headers {
                        extra.push_str(&format!("{k}: {v}\r\n"));
                    }
                    let reply = format!(
                        "HTTP/1.1 {} {}\r\n{}Content-Type: application/json\r\nContent-Length: \
                         {}\r\nConnection: close\r\n\r\n{}",
                        response.status,
                        reason,
                        extra,
                        response.body.len(),
                        response.body
                    );
                    drop(stream.write_all(reply.as_bytes()));
                }
            });

            Self {
                addr,
                base_url: format!("http://{addr}/v1"),
                hits,
                captured_auth,
                captured_headers,
                captured_path,
                captured_body,
                stop,
                thread: Some(thread),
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
                        "gpt-image-1": {},
                        "dall-e-3": {}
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

    fn call_json(name: &str, args: &serde_json::Value) -> ToolCall {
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
        delegated: bool,
        offered: Option<&[bravebot_aichat::protocol::Tool]>,
        mode: crate::PermissionMode,
        confine_runs: bool,
        sandbox: bravebot_sandbox::SandboxMode,
        download_cap: usize,
        cancel: &Cancel,
        call: &ToolCall,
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
            delegated,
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
            board_running: false,
            board: None,
            team: None,
            remembering: None,
            budget_left: None,
            deadline: None,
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
        dispatch(policy, &mut tools, confirmer, &mut reporter, call)
    }

    struct Harness<'a> {
        workspace: &'a Workspace,
        config: &'a Config,
        egress: &'a bravebot_net::Egress,
        cancel: &'a Cancel,
    }

    impl Harness<'_> {
        fn call<C: Confirmer>(
            &self,
            policy: &mut Policy<'_, RecordingSink>,
            confirmer: &mut C,
            image_model: Option<&str>,
            call: &ToolCall,
        ) -> Output {
            run_dispatch(
                policy,
                self.workspace,
                self.config,
                self.egress,
                confirmer,
                image_model,
                false,
                None,
                crate::PermissionMode::default(),
                false,
                bravebot_sandbox::SandboxMode::default(),
                DOWNLOAD_CAP,
                self.cancel,
                call,
            )
        }

        fn call_with_cap<C: Confirmer>(
            &self,
            policy: &mut Policy<'_, RecordingSink>,
            confirmer: &mut C,
            download_cap: usize,
            cancel: &Cancel,
            call: &ToolCall,
        ) -> Output {
            run_dispatch(
                policy,
                self.workspace,
                self.config,
                self.egress,
                confirmer,
                Some("openai/gpt-image-1"),
                false,
                None,
                crate::PermissionMode::default(),
                false,
                bravebot_sandbox::SandboxMode::default(),
                download_cap,
                cancel,
                call,
            )
        }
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
                false,
                None,
                mode,
                confine,
                sandbox,
                DOWNLOAD_CAP,
                &cancel,
                &call_json(
                    "image_generate",
                    &serde_json::json!({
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

    #[expect(clippy::too_many_lines, reason = "a test of one clause with its setup")]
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

        let cases = [
            // Undeclared `model` argument refused.
            (
                crate::PermissionMode::default(),
                false,
                bravebot_sandbox::SandboxMode::default(),
                serde_json::json!({
                    "path": "out.png",
                    "prompt": "a cat",
                    "model": "other/model",
                    "why": "test"
                }),
                "model",
            ),
            // `path_ref` refused with its own message.
            (
                crate::PermissionMode::default(),
                false,
                bravebot_sandbox::SandboxMode::default(),
                serde_json::json!({
                    "path": "out.png",
                    "path_ref": "ref:1",
                    "prompt": "a cat",
                    "why": "test"
                }),
                "image_generate takes 'path' and no reference",
            ),
            // A `path_ref` that is not a string is a reference too, not an absent one.
            (
                crate::PermissionMode::default(),
                false,
                bravebot_sandbox::SandboxMode::default(),
                serde_json::json!({
                    "path": "out.png",
                    "path_ref": 123,
                    "prompt": "a cat",
                    "why": "test"
                }),
                "image_generate takes 'path' and no reference",
            ),
            (
                crate::PermissionMode::default(),
                false,
                bravebot_sandbox::SandboxMode::default(),
                serde_json::json!({
                    "path": "out.png",
                    "path_ref": ["ref:1"],
                    "prompt": "a cat",
                    "why": "test"
                }),
                "image_generate takes 'path' and no reference",
            ),
            // Plan mode refused before asking.
            (
                crate::PermissionMode::Plan,
                false,
                bravebot_sandbox::SandboxMode::default(),
                serde_json::json!({ "path": "out.png", "prompt": "a cat", "why": "test" }),
                "plan mode",
            ),
            // Read-only sandbox refused before asking.
            (
                crate::PermissionMode::default(),
                true,
                bravebot_sandbox::SandboxMode::ReadOnly,
                serde_json::json!({ "path": "out.png", "prompt": "a cat", "why": "test" }),
                "read-only",
            ),
            // Omitted `prompt` refused before asking.
            (
                crate::PermissionMode::default(),
                false,
                bravebot_sandbox::SandboxMode::default(),
                serde_json::json!({ "path": "out.png", "why": "test" }),
                "'prompt' is required",
            ),
            // Non-string `prompt` refused before asking.
            (
                crate::PermissionMode::default(),
                false,
                bravebot_sandbox::SandboxMode::default(),
                serde_json::json!({ "path": "out.png", "prompt": 123, "why": "test" }),
                "'prompt' is required",
            ),
            // Empty `prompt` refused before asking.
            (
                crate::PermissionMode::default(),
                false,
                bravebot_sandbox::SandboxMode::default(),
                serde_json::json!({ "path": "out.png", "prompt": "", "why": "test" }),
                "'prompt' is required",
            ),
        ];

        for (mode, confine, sandbox, args, expected) in cases {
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
                false,
                Some(&offered),
                mode,
                confine,
                sandbox,
                DOWNLOAD_CAP,
                &cancel,
                &call_json("image_generate", &args),
            );
            let text = text_of(&mut policy, &out);
            assert!(text.contains(expected), "{text}");
            assert!(confirmer.writes.is_empty());
        }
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
            false,
            None,
            crate::PermissionMode::default(),
            false,
            bravebot_sandbox::SandboxMode::default(),
            DOWNLOAD_CAP,
            &cancel,
            &call_json(
                "image_generate",
                &serde_json::json!({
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
        // The credential of `openai-nokey` is a key file that does not exist, which no process
        // environment can supply, and every endpoint is local so that a call that got past the
        // refusal could reach no public service.
        let missing_key_file = dir.path().join("no-such-key.txt");
        let raw = serde_json::json!({
            "provider": {
                "chatgpt": {
                    "models": { "gpt-image-1": {} }
                },
                "anthropic": {
                    "options": { "baseURL": "http://127.0.0.1:9/v1", "apiKey": "k" },
                    "models": { "claude-image": {} }
                },
                "openai-nokey": {
                    "options": {
                        "baseURL": "http://127.0.0.1:9/v1",
                        "keyFile": missing_key_file
                    },
                    "models": { "gpt-image-1": {} }
                },
                "openai-denied": {
                    "options": { "baseURL": "http://127.0.0.1:9/v1", "apiKey": "k" },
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
                false,
                None,
                crate::PermissionMode::default(),
                false,
                bravebot_sandbox::SandboxMode::default(),
                DOWNLOAD_CAP,
                &cancel,
                &call_json(
                    "image_generate",
                    &serde_json::json!({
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
            false,
            None,
            crate::PermissionMode::default(),
            false,
            bravebot_sandbox::SandboxMode::default(),
            DOWNLOAD_CAP,
            &cancel,
            &call_json(
                "image_generate",
                &serde_json::json!({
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
            false,
            None,
            crate::PermissionMode::default(),
            false,
            bravebot_sandbox::SandboxMode::default(),
            DOWNLOAD_CAP,
            &cancel,
            &call_json(
                "image_generate",
                &serde_json::json!({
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
        let outgoing = req
            .outgoing
            .as_ref()
            .expect("the approval must carry the request it sends");
        assert_eq!(outgoing.text, "a cat");
        assert!(
            outgoing.to.contains("openai/gpt-image-1") && outgoing.to.contains("127.0.0.1"),
            "{}",
            outgoing.to
        );
        assert_eq!(
            req.path, "existing.png",
            "the path field is the destination alone, so every front end draws it as a name"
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
            "usage": { "input_tokens": 12, "output_tokens": 34 }
        })
        .to_string();
        let server = StubServer::start(vec![StubResponse::new(200, body)]);
        let dir = tempfile::tempdir().expect("tempdir");
        let workspace = Workspace::new(dir.path()).expect("workspace");
        let config = config_with_openai_stub(&server.base_url, Some("secret-bearer-token"));
        let egress = bravebot_net::Egress::new();
        let cancel = Cancel::new();
        let harness = Harness {
            workspace: &workspace,
            config: &config,
            egress: &egress,
            cancel: &cancel,
        };

        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink);
        let mut confirmer = RecordingConfirmer::approving();
        let call = call_json(
            "image_generate",
            &serde_json::json!({
                "path": "art/cat.png",
                "prompt": "a watercolor cat",
                "why": "test"
            }),
        );
        let out = harness.call(
            &mut policy,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            &call,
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
        assert_image_charge(&out, 46);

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
        let read_call = call_json(
            "read_file",
            &serde_json::json!({ "path": "art/cat.png", "why": "check quarantine" }),
        );
        let read_out = harness.call(
            &mut policy,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            &read_call,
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
    fn image_generate_over_a_trusted_destination_records_it_untrusted() {
        let b64 = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nNEW");
        let body = serde_json::json!({ "data": [{ "b64_json": b64 }] }).to_string();
        let server = StubServer::start(vec![StubResponse::new(200, body)]);
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(dir.path().join("art")).expect("art dir");
        std::fs::write(dir.path().join("art/cat.png"), b"vouched-for-old").expect("seed");
        let workspace = Workspace::new(dir.path()).expect("workspace");
        let config = config_with_openai_stub(&server.base_url, Some("k"));
        let egress = bravebot_net::Egress::new();
        let cancel = Cancel::new();
        let harness = Harness {
            workspace: &workspace,
            config: &config,
            egress: &egress,
            cancel: &cancel,
        };

        let mut sink = RecordingSink::new();
        let mut policy =
            open_policy(&mut sink).with_trust(crate::trusted::trusting_the_workspace(dir.path()));
        assert!(
            !policy.read_is_quarantined("art/cat.png"),
            "the fixture must start with the destination trusted"
        );
        let mut confirmer = RecordingConfirmer::approving();
        let call = call_json(
            "image_generate",
            &serde_json::json!({ "path": "art/cat.png", "prompt": "a cat", "why": "test" }),
        );
        let out = harness.call(
            &mut policy,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            &call,
        );
        let text = text_of(&mut policy, &out);
        assert!(text.contains("replaced art/cat.png"), "{text}");
        assert!(
            policy.read_is_quarantined("art/cat.png"),
            "the generated image replaced a trusted file and left it trusted"
        );
    }

    #[test]
    fn image_generate_failures_leave_destination_untouched_and_hide_server_prose() {
        let oversized_b64 = base64::engine::general_purpose::STANDARD.encode(vec![0xABu8; 256]);
        let small_b64 = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\n");
        let raw_oversized_envelope = serde_json::json!({
            "data": [{ "b64_json": small_b64 }],
            "padding": "x".repeat(70 * 1024),
        })
        .to_string();
        let server = StubServer::start(vec![
            StubResponse::new(
                500,
                r#"{"error":{"message":"SENSITIVE_UPSTREAM_ERROR_PROSE"}}"#.to_string(),
            ),
            StubResponse::new(
                200,
                r#"{"data":[{"url":"https://evil.example/a.png"}]}"#.to_string(),
            ),
            StubResponse::new(
                200,
                serde_json::json!({
                    "data": [{ "b64_json": oversized_b64 }],
                    "usage": { "input_tokens": 15, "output_tokens": 40 }
                })
                .to_string(),
            ),
            StubResponse::new(200, raw_oversized_envelope),
        ]);

        let dir = tempfile::tempdir().expect("tempdir");
        let workspace = Workspace::new(dir.path()).expect("workspace");
        let dest = dir.path().join("out.png");
        std::fs::write(&dest, b"original-bytes").expect("seed");
        let config = config_with_openai_stub(&server.base_url, Some("k"));
        let egress = bravebot_net::Egress::new();
        let cancel = Cancel::new();
        let stopped = Cancel::new();
        stopped.cancel();
        let harness = Harness {
            workspace: &workspace,
            config: &config,
            egress: &egress,
            cancel: &cancel,
        };
        let call = call_json(
            "image_generate",
            &serde_json::json!({ "path": "out.png", "prompt": "a cat", "why": "test" }),
        );

        let cases: [(&Cancel, &str, Option<&str>, u64); 5] = [
            // 1. HTTP 500 hides upstream prose.
            (
                &cancel,
                "HTTP 500",
                Some("SENSITIVE_UPSTREAM_ERROR_PROSE"),
                0,
            ),
            // 2. Malformed response (missing b64_json) leaves destination untouched.
            (&cancel, "unusable response", None, 0),
            // 3. Oversized decoded image (256 > cap 128) leaves destination untouched and still
            //    charges reported usage.
            (&cancel, "larger than the 128 bytes", None, 55),
            // 4. Raw JSON envelope exceeding raw response cap (while decoded image is 8 bytes)
            //    refuses on size and leaves destination untouched.
            (&cancel, "larger than the 128 bytes", None, 0),
            // 5. Pre-cancelled token leaves destination untouched.
            (&stopped, "cancelled", None, 0),
        ];

        for (token, expected, forbidden, expected_tokens) in cases {
            let mut sink = RecordingSink::new();
            let mut policy = open_policy(&mut sink);
            let mut confirmer = RecordingConfirmer::approving();
            let out = harness.call_with_cap(&mut policy, &mut confirmer, 128, token, &call);
            let text = text_of(&mut policy, &out);
            assert!(text.contains(expected), "{text}");
            if let Some(secret) = forbidden {
                assert!(!text.contains(secret), "{text}");
            }
            assert_eq!(out.usage.total(), expected_tokens, "{text}");
            if expected_tokens > 0 {
                assert_eq!(
                    out.purpose,
                    crate::outcome::Purpose::Image,
                    "the cost a failed call reported was charged to another purpose: {text}"
                );
                let trail = format!("{:?}", sink.events());
                assert!(
                    trail.contains(&format!("{expected_tokens} tokens")),
                    "{trail}"
                );
            }
            assert_eq!(std::fs::read(&dest).unwrap(), b"original-bytes");
        }

        // Verify no leftover staging files in workspace root.
        let entries: Vec<_> = std::fs::read_dir(dir.path())
            .expect("read_dir")
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(entries, vec!["out.png"]);
    }

    /// IMAGEGEN-7 on the path that writes in place: out.png has a hard link the lookup of its names
    /// does not find, so the write goes in place (WRITE-10). A cancellation after the whole picture
    /// is out leaves both names holding the old bytes, still one file, with no stage beside them. A
    /// write that opens the file in place before the picture is complete leaves the whole new
    /// picture there while the call reports that it was cancelled.
    #[cfg(unix)]
    #[test]
    fn image_generate_cancelled_after_the_write_leaves_a_file_written_in_place_untouched() {
        use std::os::unix::fs::MetadataExt;
        let b64 = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nNEW_IMG");
        let server = StubServer::start(vec![StubResponse::new(
            200,
            serde_json::json!({ "data": [{ "b64_json": b64 }] }).to_string(),
        )]);
        let dir = tempfile::tempdir().expect("tempdir");
        let dest = dir.path().join("out.png");
        std::fs::write(&dest, b"original-bytes").expect("seed");
        std::fs::hard_link(&dest, dir.path().join("linked.png")).expect("hard link");
        let workspace = Workspace::new(dir.path()).expect("workspace");
        workspace.stop_link_walks_after(0);
        let config = config_with_openai_stub(&server.base_url, Some("k"));
        let egress = bravebot_net::Egress::new();
        let cancel = Cancel::new();
        let cancel_after_write = cancel.clone();
        AFTER_WRITE_HOOK.with(|cell| {
            *cell.borrow_mut() = Some(Box::new(move || {
                cancel_after_write.cancel();
            }));
        });
        let harness = Harness {
            workspace: &workspace,
            config: &config,
            egress: &egress,
            cancel: &cancel,
        };
        let call = call_json(
            "image_generate",
            &serde_json::json!({ "path": "out.png", "prompt": "a cat", "why": "test" }),
        );
        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink);
        let mut confirmer = RecordingConfirmer::approving();

        let out = harness.call(
            &mut policy,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            &call,
        );

        let text = text_of(&mut policy, &out);
        assert!(text.contains("cancelled"), "{text}");
        for name in ["out.png", "linked.png"] {
            assert_eq!(
                std::fs::read(dir.path().join(name)).unwrap(),
                b"original-bytes",
                "{name} was changed by a call that was cancelled"
            );
        }
        assert_eq!(
            std::fs::metadata(&dest).unwrap().ino(),
            std::fs::metadata(dir.path().join("linked.png"))
                .unwrap()
                .ino()
        );
        let mut entries: Vec<_> = std::fs::read_dir(dir.path())
            .expect("read_dir")
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        entries.sort();
        assert_eq!(entries, vec!["linked.png", "out.png"]);
    }

    /// The credential (401, 403) and rate-limit (429) refusals have wording of their own, hide the
    /// upstream prose and leave the destination as it was. Rejects: handling either through the
    /// generic status arm, which says only "returned HTTP <status>".
    #[test]
    fn image_generate_tells_a_credential_rejection_and_a_rate_limit_from_other_statuses() {
        let prose = || r#"{"error":{"message":"SENSITIVE_UPSTREAM_ERROR_PROSE"}}"#.to_string();
        let server = StubServer::start(vec![
            StubResponse::new(401, prose()),
            StubResponse::new(403, prose()),
            StubResponse::new(429, prose()),
        ]);
        let dir = tempfile::tempdir().expect("tempdir");
        let workspace = Workspace::new(dir.path()).expect("workspace");
        let dest = dir.path().join("out.png");
        std::fs::write(&dest, b"original-bytes").expect("seed");
        let config = config_with_openai_stub(&server.base_url, Some("k"));
        let egress = bravebot_net::Egress::new();
        let cancel = Cancel::new();
        let harness = Harness {
            workspace: &workspace,
            config: &config,
            egress: &egress,
            cancel: &cancel,
        };
        let call = call_json(
            "image_generate",
            &serde_json::json!({ "path": "out.png", "prompt": "a cat", "why": "test" }),
        );
        for expected in [
            "rejected the credentials (HTTP 401)",
            "rejected the credentials (HTTP 403)",
            "rate-limited the request (HTTP 429)",
        ] {
            let mut sink = RecordingSink::new();
            let mut policy = open_policy(&mut sink);
            let mut confirmer = RecordingConfirmer::approving();
            let out = harness.call_with_cap(&mut policy, &mut confirmer, 128, &cancel, &call);
            let text = text_of(&mut policy, &out);
            assert!(text.contains(expected), "{text}");
            assert!(!text.contains("SENSITIVE_UPSTREAM_ERROR_PROSE"), "{text}");
            assert_eq!(out.usage.total(), 0, "{text}");
            assert_eq!(std::fs::read(&dest).unwrap(), b"original-bytes");
        }
    }

    #[test]
    fn stub_server_with_empty_responses_records_attempted_connection() {
        let server = StubServer::start(vec![]);
        let mut stream = std::net::TcpStream::connect(server.addr).expect("connect to stub");
        drop(stream.set_read_timeout(Some(Duration::from_secs(2))));
        drop(stream.set_write_timeout(Some(Duration::from_secs(2))));
        stream
            .write_all(b"POST /v1/images/generations HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\n\r\n")
            .expect("write request");
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while server.hits.load(Ordering::SeqCst) < 1 && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            server.hits.load(Ordering::SeqCst),
            1,
            "stub server did not record the connection before the deadline"
        );
    }

    #[test]
    fn image_generate_asks_person_in_accept_edits_auto_and_accept_runs() {
        let server = StubServer::start(vec![]);
        let dir = tempfile::tempdir().expect("tempdir");
        let workspace = Workspace::new(dir.path()).expect("workspace");
        let config = config_with_openai_stub(&server.base_url, Some("test-key"));
        let egress = bravebot_net::Egress::new();
        let cancel = Cancel::new();
        let call = call_json(
            "image_generate",
            &serde_json::json!({
                "path": "art/cat.png",
                "prompt": "a cat",
                "why": "test"
            }),
        );

        for mode in [
            crate::PermissionMode::AcceptEdits,
            crate::PermissionMode::Auto,
            crate::PermissionMode::AcceptRuns,
        ] {
            let mut sink = RecordingSink::new();
            let mut policy = open_policy(&mut sink);
            let mut inner = RecordingConfirmer::rejecting();
            let mut confining = crate::Confining::new(&mut inner, mode, false);
            let out = run_dispatch(
                &mut policy,
                &workspace,
                &config,
                &egress,
                &mut confining,
                Some("openai/gpt-image-1"),
                false,
                None,
                mode,
                false,
                bravebot_sandbox::SandboxMode::default(),
                DOWNLOAD_CAP,
                &cancel,
                &call,
            );
            let text = text_of(&mut policy, &out);
            assert!(
                text.contains("did not approve"),
                "mode {mode:?} must ask the person and respect refusal, got: {text}"
            );
            assert_eq!(
                inner.writes.len(),
                1,
                "mode {mode:?} must forward WriteRequest to the person"
            );
            assert_eq!(
                server.hits.load(Ordering::SeqCst),
                0,
                "mode {mode:?} must not send HTTP when the person declines"
            );
        }
    }

    #[test]
    fn image_generate_sends_response_format_b64_json_for_dalle_and_grok_image_models() {
        let b64 = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nOK");
        let body = serde_json::json!({ "data": [{ "b64_json": b64 }] }).to_string();
        let server = StubServer::start(vec![
            StubResponse::new(200, body.clone()),
            StubResponse::new(200, body.clone()),
            StubResponse::new(200, body),
        ]);
        let dir = tempfile::tempdir().expect("tempdir");
        let workspace = Workspace::new(dir.path()).expect("workspace");
        let raw = serde_json::json!({
            "imageModel": "openai/gpt-image-1",
            "provider": {
                "openai": {
                    "options": { "baseURL": server.base_url, "apiKey": "k" },
                    "models": {
                        "gpt-image-1": {},
                        "dall-e-3": {}
                    }
                },
                "xai": {
                    "options": { "baseURL": server.base_url, "apiKey": "k" },
                    "models": {
                        "grok-imagine-image": {}
                    }
                }
            }
        })
        .to_string();
        let settings = Settings::parse(&raw);
        let mut config = config_with_openai_stub(&server.base_url, Some("k"));
        config.providers = settings.providers().to_vec();
        let egress = bravebot_net::Egress::new();
        let cancel = Cancel::new();
        let harness = Harness {
            workspace: &workspace,
            config: &config,
            egress: &egress,
            cancel: &cancel,
        };

        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink);
        let mut confirmer = RecordingConfirmer::approving();
        let dalle_call = call_json(
            "image_generate",
            &serde_json::json!({ "path": "dalle.png", "prompt": "a dog", "why": "test" }),
        );
        let out = harness.call(
            &mut policy,
            &mut confirmer,
            Some("openai/dall-e-3"),
            &dalle_call,
        );
        assert!(text_of(&mut policy, &out).contains("dalle.png"));

        let grok_call = call_json(
            "image_generate",
            &serde_json::json!({ "path": "grok.png", "prompt": "a fox", "why": "test" }),
        );
        let out = harness.call(
            &mut policy,
            &mut confirmer,
            Some("xai/grok-imagine-image"),
            &grok_call,
        );
        assert!(text_of(&mut policy, &out).contains("grok.png"));

        let gpt_call = call_json(
            "image_generate",
            &serde_json::json!({ "path": "gpt.png", "prompt": "a cat", "why": "test" }),
        );
        let out = harness.call(
            &mut policy,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            &gpt_call,
        );
        assert!(text_of(&mut policy, &out).contains("gpt.png"));

        let bodies = server.captured_body.lock().unwrap();
        assert_eq!(bodies.len(), 3);
        let dalle_req: Value = serde_json::from_str(&bodies[0]).expect("dalle json");
        assert_eq!(dalle_req["model"], "dall-e-3");
        assert_eq!(dalle_req["response_format"], "b64_json");

        let grok_req: Value = serde_json::from_str(&bodies[1]).expect("grok json");
        assert_eq!(grok_req["model"], "grok-imagine-image");
        assert_eq!(grok_req["response_format"], "b64_json");

        let gpt_req: Value = serde_json::from_str(&bodies[2]).expect("gpt json");
        assert_eq!(gpt_req["model"], "gpt-image-1");
        assert!(
            gpt_req.get("response_format").is_none(),
            "gpt-image-* must omit response_format: {gpt_req}"
        );
    }

    #[test]
    fn image_generate_cancellation_after_response_leaves_destination_untouched_and_records_usage() {
        let b64 = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nNEW_IMG");
        let body1 = serde_json::json!({
            "data": [{ "b64_json": b64 }],
            "usage": { "input_tokens": 10, "output_tokens": 20 }
        })
        .to_string();
        let body2 = serde_json::json!({
            "data": [{ "b64_json": b64 }],
            "usage": { "input_tokens": 7, "output_tokens": 13 }
        })
        .to_string();
        let server = StubServer::start(vec![
            StubResponse::new(200, body1),
            StubResponse::new(200, body2),
        ]);

        let dir = tempfile::tempdir().expect("tempdir");
        let workspace = Workspace::new(dir.path()).expect("workspace");
        let dest = dir.path().join("keep.png");
        std::fs::write(&dest, b"original-keep").expect("seed");
        let config = config_with_openai_stub(&server.base_url, Some("k"));
        let egress = bravebot_net::Egress::new();
        let call = call_json(
            "image_generate",
            &serde_json::json!({ "path": "keep.png", "prompt": "a bird", "why": "test" }),
        );

        // Case 1: cancel after full HTTP response is read and decoded, right before
        // write_generated_image's pre-write cancellation check.
        let cancel1 = Cancel::new();
        let cancel_after_gen = cancel1.clone();
        AFTER_GENERATE_HOOK.with(|cell| {
            *cell.borrow_mut() = Some(Box::new(move || {
                cancel_after_gen.cancel();
            }));
        });
        let harness1 = Harness {
            workspace: &workspace,
            config: &config,
            egress: &egress,
            cancel: &cancel1,
        };
        let mut sink1 = RecordingSink::new();
        let mut policy1 = open_policy(&mut sink1);
        let mut confirmer1 = RecordingConfirmer::approving();
        let out1 = harness1.call(
            &mut policy1,
            &mut confirmer1,
            Some("openai/gpt-image-1"),
            &call,
        );
        let text1 = text_of(&mut policy1, &out1);
        assert!(text1.contains("cancelled"), "{text1}");
        assert_image_charge(&out1, 30);
        assert_eq!(std::fs::read(&dest).unwrap(), b"original-keep");
        let trail1 = format!("{:?}", sink1.events());
        assert!(trail1.contains("30 tokens"), "{trail1}");
        assert!(
            !trail1.contains("file_write"),
            "pre-write cancellation must stop before issuing file_write grant: {trail1}"
        );
        let entries1: Vec<_> = std::fs::read_dir(dir.path())
            .expect("read_dir")
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(entries1, vec!["keep.png"]);

        // Case 2: cancel after file.write_all completes inside the staged file, right before
        // the post-write cancellation check prevents staged.keep_as from replacing the destination.
        let cancel2 = Cancel::new();
        let cancel_after_write = cancel2.clone();
        AFTER_WRITE_HOOK.with(|cell| {
            *cell.borrow_mut() = Some(Box::new(move || {
                cancel_after_write.cancel();
            }));
        });
        let harness2 = Harness {
            workspace: &workspace,
            config: &config,
            egress: &egress,
            cancel: &cancel2,
        };
        let mut sink2 = RecordingSink::new();
        let mut policy2 = open_policy(&mut sink2);
        let mut confirmer2 = RecordingConfirmer::approving();
        let out2 = harness2.call(
            &mut policy2,
            &mut confirmer2,
            Some("openai/gpt-image-1"),
            &call,
        );
        let text2 = text_of(&mut policy2, &out2);
        assert!(text2.contains("cancelled"), "{text2}");
        assert_image_charge(&out2, 20);
        assert_eq!(std::fs::read(&dest).unwrap(), b"original-keep");
        let trail2 = format!("{:?}", sink2.events());
        assert!(trail2.contains("20 tokens"), "{trail2}");
        assert!(
            trail2.contains("file_write"),
            "post-write cancellation must have entered write_streamed_endorsed: {trail2}"
        );
        let entries2: Vec<_> = std::fs::read_dir(dir.path())
            .expect("read_dir")
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(entries2, vec!["keep.png"]);
    }

    #[test]
    fn image_generate_refuses_redirect_without_contacting_target_or_writing() {
        let redirect_target = StubServer::start(vec![]);
        let server = StubServer::start(vec![StubResponse::redirect(format!(
            "http://{}/redirected",
            redirect_target.addr
        ))]);
        let dir = tempfile::tempdir().expect("tempdir");
        let workspace = Workspace::new(dir.path()).expect("workspace");
        let dest = dir.path().join("out.png");
        let config = config_with_openai_stub(&server.base_url, Some("k"));
        let egress = bravebot_net::Egress::new();
        let cancel = Cancel::new();
        let harness = Harness {
            workspace: &workspace,
            config: &config,
            egress: &egress,
            cancel: &cancel,
        };

        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink);
        let mut confirmer = RecordingConfirmer::approving();
        let call = call_json(
            "image_generate",
            &serde_json::json!({ "path": "out.png", "prompt": "a cat", "why": "test" }),
        );
        let out = harness.call(
            &mut policy,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            &call,
        );
        let text = text_of(&mut policy, &out);
        assert!(text.contains("HTTP 302"), "{text}");
        assert_eq!(server.hits.load(Ordering::SeqCst), 1);
        assert_eq!(
            redirect_target.hits.load(Ordering::SeqCst),
            0,
            "redirect target must not be contacted"
        );
        assert!(!dest.exists(), "redirect refusal must not write any file");
    }

    #[test]
    fn image_generate_resolves_env_backed_provider_headers_on_the_wire() {
        let b64 = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nOK");
        let body = serde_json::json!({ "data": [{ "b64_json": b64 }] }).to_string();
        let server = StubServer::start(vec![StubResponse::new(200, body)]);
        let raw = serde_json::json!({
            "imageModel": "openai/gpt-image-1",
            "provider": {
                "openai": {
                    "options": {
                        "baseURL": server.base_url,
                        "apiKey": "k",
                        "headers": {
                            "x-route": "{env:GW_ROUTE}"
                        }
                    },
                    "models": {
                        "gpt-image-1": {}
                    }
                }
            }
        })
        .to_string();
        let settings = Settings::parse(&raw);
        let mut config = config_with_openai_stub(&server.base_url, Some("k"));
        config.providers = settings.providers().to_vec();

        let endpoint = resolve_image_endpoint_with(&config, "openai/gpt-image-1", |name| {
            if name == "GW_ROUTE" {
                Ok("eu".to_string())
            } else {
                Err(std::env::VarError::NotPresent)
            }
        })
        .ok()
        .expect("endpoint");
        let http = build_image_request(&endpoint, "a mountain", None)
            .ok()
            .expect("http");

        let egress = bravebot_net::Egress::new();
        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink);
        let generated =
            generate_image(&mut policy, &egress, http, DOWNLOAD_CAP, None).expect("generated");
        assert_eq!(generated.byte_count, 10);

        let captured = server.captured_headers.lock().unwrap();
        assert_eq!(captured.len(), 1);
        assert!(
            captured[0].iter().any(|(k, v)| k == "x-route" && v == "eu"),
            "expected resolved x-route: eu header, got {:?}",
            captured[0]
        );
        assert!(
            !captured[0]
                .iter()
                .any(|(_, v)| v.contains("{env:GW_ROUTE}")),
            "literal env reference must never be sent on the wire: {:?}",
            captured[0]
        );
    }

    #[test]
    fn image_generate_refuses_a_retrieving_image_model_before_prompting_or_sending() {
        let server = StubServer::start(vec![]);
        let dir = tempfile::tempdir().expect("tempdir");
        let workspace = Workspace::new(dir.path()).expect("workspace");
        let raw = serde_json::json!({
            "provider": {
                "openai": {
                    "npm": "@ai-sdk/openai-compatible",
                    "options": { "baseURL": server.base_url, "apiKey": "k" },
                    "models": { "gpt-5-search-api": {}, "gpt-image-1": {} }
                }
            }
        })
        .to_string();
        let mut config = config_with_openai_stub(&server.base_url, Some("k"));
        config.providers = Settings::parse(&raw).providers().to_vec();
        assert!(
            matches!(
                config.model_refused("openai/gpt-5-search-api"),
                Some((None, bravebot_config::ModelRefusal::Retrieves))
            ),
            "the fixture must make the model a retrieving one"
        );
        let egress = bravebot_net::Egress::new();
        let cancel = Cancel::new();
        let harness = Harness {
            workspace: &workspace,
            config: &config,
            egress: &egress,
            cancel: &cancel,
        };
        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink);
        let mut confirmer = RecordingConfirmer::approving();
        let call = call_json(
            "image_generate",
            &serde_json::json!({ "path": "out.png", "prompt": "a cat", "why": "test" }),
        );
        let out = harness.call(
            &mut policy,
            &mut confirmer,
            Some("openai/gpt-5-search-api"),
            &call,
        );
        let text = text_of(&mut policy, &out);
        assert!(text.contains("searches the web before replying"), "{text}");
        assert!(
            !text.contains("do not allow the configured image model"),
            "the generic managed-refusal wording was used: {text}"
        );
        assert!(confirmer.writes.is_empty(), "the person was asked");
        assert_eq!(server.hits.load(Ordering::SeqCst), 0);
        assert!(!dir.path().join("out.png").exists());
    }

    #[test]
    fn image_generate_refuses_an_existing_directory_before_prompting_or_sending() {
        let server = StubServer::start(vec![]);
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(dir.path().join("taken")).expect("seed directory");
        let workspace = Workspace::new(dir.path()).expect("workspace");
        let config = config_with_openai_stub(&server.base_url, Some("k"));
        let egress = bravebot_net::Egress::new();
        let cancel = Cancel::new();
        let harness = Harness {
            workspace: &workspace,
            config: &config,
            egress: &egress,
            cancel: &cancel,
        };
        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink);
        let mut confirmer = RecordingConfirmer::approving();
        let call = call_json(
            "image_generate",
            &serde_json::json!({ "path": "taken", "prompt": "a cat", "why": "test" }),
        );
        let out = harness.call(
            &mut policy,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            &call,
        );
        let text = text_of(&mut policy, &out);
        assert!(text.contains("directory"), "{text}");
        assert!(confirmer.writes.is_empty(), "the person was asked");
        assert_eq!(server.hits.load(Ordering::SeqCst), 0);
        assert!(dir.path().join("taken").is_dir());
    }

    /// An image model whose host is `{env:NAME}` and that variable holds nothing sends no request.
    /// The note names the kind of failure and not the variable, which is the person's own text.
    #[cfg(unix)]
    #[test]
    fn image_generate_sends_nothing_for_an_unset_host_variable() {
        let unset_host = serde_json::json!({
            "imageModel": "openai/gpt-image-1",
            "provider": {
                "openai": {
                    "options": {
                        "baseURL": "{env:GATEWAY_HOST_UNSET}",
                        "apiKey": "k"
                    },
                    "models": { "gpt-image-1": {} }
                }
            }
        })
        .to_string();
        let mut config = config_with_openai_stub("http://127.0.0.1:9/v1", Some("k"));
        config.providers = Settings::parse(&unset_host).providers().to_vec();
        let problem = resolve_image_endpoint_with(&config, "openai/gpt-image-1", |_| {
            Err(std::env::VarError::NotPresent)
        })
        .err()
        .expect("an unset host was an endpoint");
        assert!(
            problem.note.contains("host variable") && !problem.note.contains("GATEWAY_HOST_UNSET"),
            "{}",
            problem.note
        );
    }

    #[cfg(unix)]
    #[test]
    fn image_generate_refuses_a_provider_variable_that_is_not_text_and_omits_an_unset_one() {
        use std::os::unix::ffi::OsStringExt as _;
        let raw = serde_json::json!({
            "imageModel": "openai/gpt-image-1",
            "provider": {
                "openai": {
                    "options": {
                        "baseURL": "http://127.0.0.1:9/v1",
                        "apiKey": "k",
                        "headers": { "x-route": "{env:GW_ROUTE}" }
                    },
                    "models": { "gpt-image-1": {} }
                }
            }
        })
        .to_string();
        let mut config = config_with_openai_stub("http://127.0.0.1:9/v1", Some("k"));
        config.providers = Settings::parse(&raw).providers().to_vec();

        let invalid = resolve_image_endpoint_with(&config, "openai/gpt-image-1", |name| {
            if name == "GW_ROUTE" {
                Err(std::env::VarError::NotUnicode(
                    std::ffi::OsString::from_vec(vec![0x66, 0xff, 0x6f]),
                ))
            } else {
                Err(std::env::VarError::NotPresent)
            }
        });
        let refusal = invalid
            .err()
            .expect("a header value that is not text must be refused, not dropped");

        assert!(refusal.note.contains("not text"), "{}", refusal.note);

        let unset = resolve_image_endpoint_with(
            &config_with_openai_stub("http://127.0.0.1:9/v1", Some("k")),
            "openai/gpt-image-1",
            |_| Err(std::env::VarError::NotPresent),
        )
        .ok()
        .expect("an unset variable only omits the header");
        assert!(unset.extra_headers.is_empty());

        // The text that U+FFFD makes of those bytes is valid text, so it is not refused as the
        // bytes are. A header value carries ASCII only, so the provider omits it as it omits any
        // non-ASCII value: the refusal tells the invalid bytes from their lossy lookalike, and the
        // lookalike is never sent as if it were the value.
        let lookalike = resolve_image_endpoint_with(
            &config_with_openai_stub("http://127.0.0.1:9/v1", Some("k")),
            "openai/gpt-image-1",
            |name| {
                if name == "GW_ROUTE" {
                    Ok("f\u{fffd}o".to_string())
                } else {
                    Err(std::env::VarError::NotPresent)
                }
            },
        )
        .ok()
        .expect("a value that is valid text is not refused as a value that is not text");
        assert!(
            lookalike.extra_headers.is_empty(),
            "the lossy rendering of invalid bytes was sent as a header value"
        );
    }

    /// PATH-003: a credential variable that holds the replacement character as valid text keeps it
    /// in the authorization header the resolver builds, and the same bytes that are not text are
    /// refused. An implementation that rewrites the replacement character, or that refuses valid
    /// text because it looks like the lossy rendering of bytes, fails here.
    #[cfg(unix)]
    #[test]
    fn image_generate_keeps_a_credential_variable_that_holds_the_replacement_character() {
        use std::os::unix::ffi::OsStringExt as _;
        let raw = serde_json::json!({
            "imageModel": "openai/gpt-image-1",
            "provider": {
                "openai": {
                    "env": ["GW_KEY"],
                    "options": { "baseURL": "http://127.0.0.1:9/v1" },
                    "models": { "gpt-image-1": {} }
                }
            }
        })
        .to_string();
        let mut config = config_with_openai_stub("http://127.0.0.1:9/v1", None);
        config.providers = Settings::parse(&raw).providers().to_vec();

        let valid = resolve_image_endpoint_with(&config, "openai/gpt-image-1", |name| {
            if name == "GW_KEY" {
                Ok("f\u{fffd}o".to_string())
            } else {
                Err(std::env::VarError::NotPresent)
            }
        })
        .ok()
        .expect("a credential that is valid text is not refused as one that is not text");
        assert_eq!(
            valid.auth_header,
            Some(("authorization", "Bearer f\u{fffd}o".to_string())),
            "the replacement character in the variable's text was not carried as it is"
        );

        let invalid = resolve_image_endpoint_with(&config, "openai/gpt-image-1", |name| {
            if name == "GW_KEY" {
                Err(std::env::VarError::NotUnicode(
                    std::ffi::OsString::from_vec(vec![0x66, 0xff, 0x6f]),
                ))
            } else {
                Err(std::env::VarError::NotPresent)
            }
        });
        let refusal = invalid
            .err()
            .expect("a credential that is not text was treated as the lookalike text");
        assert!(
            refusal.note.contains("not text"),
            "a credential that is not text was refused for another reason: {}",
            refusal.note
        );
    }

    #[test]
    fn image_generate_local_write_failure_still_records_trail_and_usage() {
        let b64 = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nOK");
        let body = serde_json::json!({
            "data": [{ "b64_json": b64 }],
            "usage": { "input_tokens": 15, "output_tokens": 31 }
        })
        .to_string();

        let dir = tempfile::tempdir().expect("tempdir");
        let dest = dir.path().join("conflict.png");
        let dest_for_hook = dest.clone();
        // Turn the destination into a directory while the HTTP request is in flight so the local
        // staged rename fails after the provider has returned a valid response with usage.
        let server = StubServer::start(vec![StubResponse::with_before_reply(
            200,
            body,
            move || {
                std::fs::create_dir_all(&dest_for_hook).expect("create conflicting dir");
            },
        )]);

        let workspace = Workspace::new(dir.path()).expect("workspace");
        let config = config_with_openai_stub(&server.base_url, Some("k"));
        let egress = bravebot_net::Egress::new();
        let cancel = Cancel::new();
        let harness = Harness {
            workspace: &workspace,
            config: &config,
            egress: &egress,
            cancel: &cancel,
        };

        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink);
        let mut confirmer = RecordingConfirmer::approving();
        let call = call_json(
            "image_generate",
            &serde_json::json!({ "path": "conflict.png", "prompt": "a tree", "why": "test" }),
        );
        let out = harness.call(
            &mut policy,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            &call,
        );
        let text = text_of(&mut policy, &out);
        assert!(
            text.contains("'conflict.png'"),
            "the local save failure must be reported against the destination: {text}"
        );
        assert!(
            !text.contains("created") && !text.contains("replaced"),
            "a failed local save was reported as a success: {text}"
        );
        assert!(
            dest.is_dir(),
            "the conflicting directory must remain in place"
        );
        assert!(
            !out.changed_a_file,
            "a save that failed was reported as having changed a file"
        );
        assert_eq!(out.usage.prompt_tokens, 15);
        assert_eq!(out.usage.completion_tokens, 31);
        assert_image_charge(&out, 46);
        let trail = format!("{:?}", sink.events());
        assert!(trail.contains("openai/gpt-image-1"), "{trail}");
        assert!(trail.contains("127.0.0.1"), "{trail}");
        assert!(trail.contains("46 tokens"), "{trail}");
    }

    #[test]
    fn image_generate_refused_for_delegate_at_dispatch_without_prompting_or_sending_http() {
        let server = StubServer::start(vec![]);
        let dir = tempfile::tempdir().expect("tempdir");
        let workspace = Workspace::new(dir.path()).expect("workspace");
        let config = config_with_openai_stub(&server.base_url, Some("k"));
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
            true,
            None,
            crate::PermissionMode::default(),
            false,
            bravebot_sandbox::SandboxMode::default(),
            DOWNLOAD_CAP,
            &cancel,
            &call_json(
                "image_generate",
                &serde_json::json!({
                    "path": "out.png",
                    "prompt": "a cat",
                    "why": "test"
                }),
            ),
        );
        let text = text_of(&mut policy, &out);
        assert!(
            text.contains("no such tool 'image_generate'"),
            "expected delegate unknown-tool refusal, got: {text}"
        );
        assert!(confirmer.writes.is_empty());
        assert_eq!(server.hits.load(Ordering::SeqCst), 0);
    }

    /// Dispatch one `image_generate` call that must be refused, and check the refusal names
    /// `expected` and that the person was not asked.
    fn assert_refused_before_prompting(
        workspace: &Workspace,
        config: &bravebot_config::Config,
        egress: &bravebot_net::Egress,
        cancel: &Cancel,
        args: &Value,
        expected: &str,
    ) {
        assert_refused_before_prompting_under(
            &[],
            workspace,
            config,
            egress,
            cancel,
            args,
            expected,
        );
    }

    /// As [`assert_refused_before_prompting`], with the person's `deny` rules in force.
    fn assert_refused_before_prompting_under(
        deny_rules: &[&str],
        workspace: &Workspace,
        config: &bravebot_config::Config,
        egress: &bravebot_net::Egress,
        cancel: &Cancel,
        args: &Value,
        expected: &str,
    ) {
        let (permissions, rejected) = bravebot_core::permissions::Permissions::parse(
            &deny_rules
                .iter()
                .map(|rule| rule.to_string())
                .collect::<Vec<_>>(),
            &[],
            &[],
            &bravebot_core::permissions::Anchors::none(),
        );
        assert!(rejected.is_empty(), "a rule did not parse: {rejected:?}");
        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink).with_permissions(permissions);
        let mut confirmer = RecordingConfirmer::approving();
        let out = run_dispatch(
            &mut policy,
            workspace,
            config,
            egress,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            false,
            None,
            crate::PermissionMode::default(),
            false,
            bravebot_sandbox::SandboxMode::default(),
            DOWNLOAD_CAP,
            cancel,
            &call_json("image_generate", args),
        );
        let text = text_of(&mut policy, &out);
        assert!(text.contains(expected), "{args}: {text}");
        assert!(confirmer.writes.is_empty(), "{args} reached the person");
    }

    /// IMAGEGEN-11. Every call that asks for a GIF wrongly is refused before the person is asked
    /// and before a request is sent. Rejects: a GIF allowed with `imageGif` off, a destination that
    /// is not `.gif`, a count or duration outside its range, a missing control, a control given for
    /// a still image, and an `output_format` other than `gif`, including an empty one, being treated
    /// as a still image.
    #[test]
    fn image_generate_refuses_a_badly_asked_gif_before_prompting_or_sending() {
        let server = StubServer::start(vec![]);
        let dir = tempfile::tempdir().expect("tempdir");
        let workspace = Workspace::new(dir.path()).expect("workspace");
        let mut enabled = config_with_openai_stub(&server.base_url, Some("k"));
        enabled.image_gif = true;
        let disabled = config_with_openai_stub(&server.base_url, Some("k"));
        let egress = bravebot_net::Egress::new();
        let cancel = Cancel::new();

        let gif = |path: &str, count: Value, ms: Value| {
            serde_json::json!({
                "path": path, "prompt": "a cat", "why": "test",
                "output_format": "gif", "frame_count": count, "frame_duration_ms": ms
            })
        };
        let still = |path: &str, key: &str, value: Value| serde_json::json!({"path": path, "prompt": "a cat", "why": "test", key: value});
        let cases = [
            (&disabled, gif("a.gif", 4.into(), 100.into()), "not enabled"),
            (
                &enabled,
                gif("a.png", 4.into(), 100.into()),
                "ending in .gif",
            ),
            (
                &enabled,
                gif("a.gif", 1.into(), 100.into()),
                "'frame_count'",
            ),
            (
                &enabled,
                gif("a.gif", 17.into(), 100.into()),
                "'frame_count'",
            ),
            (
                &enabled,
                gif("a.gif", 4.into(), 19.into()),
                "'frame_duration_ms'",
            ),
            (
                &enabled,
                gif("a.gif", 4.into(), 2001.into()),
                "'frame_duration_ms'",
            ),
            (
                &enabled,
                gif("a.gif", "4".into(), 100.into()),
                "'frame_count'",
            ),
            (
                &enabled,
                gif("a.gif", Value::Null, 100.into()),
                "'frame_count'",
            ),
            (
                &enabled,
                gif("a.gif", 4.into(), Value::Null),
                "'frame_duration_ms'",
            ),
            (
                &enabled,
                still("a.png", "frame_count", 4.into()),
                "apply only with",
            ),
            (
                &enabled,
                still("a.gif", "output_format", "webp".into()),
                "'output_format' is",
            ),
            (
                &enabled,
                still("a.png", "output_format", "".into()),
                "'output_format' is",
            ),
            (
                &enabled,
                still("a.png", "output_format", "  ".into()),
                "'output_format' is",
            ),
        ];
        for (config, args, expected) in cases {
            assert_refused_before_prompting(&workspace, config, &egress, &cancel, &args, expected);
        }
        assert_eq!(server.hits.load(Ordering::SeqCst), 0);
        assert!(!dir.path().join("a.gif").exists());
    }

    /// IMAGEGEN-11. An enabled GIF call shows its format, count and duration to the person with the
    /// model and host, sends them in the request, and saves the result untrusted and unread, while
    /// a still call sends none of the three. Rejects: controls dropped from the request, controls
    /// left out of the approval, a still image sent GIF controls, and a GIF left trusted.
    #[test]
    fn image_generate_sends_and_shows_the_gif_controls_and_quarantines_the_result() {
        let gif_bytes = b"GIF89a\x01\x00\x01\x00FAKE_GIF_PAYLOAD";
        let b64 = base64::engine::general_purpose::STANDARD.encode(gif_bytes);
        let body = serde_json::json!({ "data": [{ "b64_json": b64 }] }).to_string();
        let server = StubServer::start(vec![
            StubResponse::new(200, body.clone()),
            StubResponse::new(200, body),
        ]);
        let dir = tempfile::tempdir().expect("tempdir");
        let workspace = Workspace::new(dir.path()).expect("workspace");
        let mut config = config_with_openai_stub(&server.base_url, Some("k"));
        config.image_gif = true;
        let egress = bravebot_net::Egress::new();
        let cancel = Cancel::new();
        let harness = Harness {
            workspace: &workspace,
            config: &config,
            egress: &egress,
            cancel: &cancel,
        };

        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink);
        let mut confirmer = RecordingConfirmer::approving();
        let out = harness.call(
            &mut policy,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            &call_json(
                "image_generate",
                &serde_json::json!({
                    "path": "spin.gif", "prompt": "a spinning cat", "why": "test",
                    "output_format": "gif", "frame_count": 6, "frame_duration_ms": 120
                }),
            ),
        );
        let text = text_of(&mut policy, &out);
        assert!(text.contains("created spin.gif"), "{text}");
        assert!(!text.contains("FAKE_GIF_PAYLOAD"), "{text}");
        let outgoing = confirmer.writes[0].outgoing.as_ref().expect("outgoing");
        assert!(
            outgoing.to.contains("output_format=gif")
                && outgoing.to.contains("frame_count=6")
                && outgoing.to.contains("frame_duration_ms=120"),
            "{}",
            outgoing.to
        );
        assert_eq!(
            std::fs::read(dir.path().join("spin.gif")).expect("saved"),
            gif_bytes
        );
        assert!(policy.read_is_quarantined("spin.gif"));

        let still = harness.call(
            &mut policy,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            &call_json(
                "image_generate",
                &serde_json::json!({ "path": "still.png", "prompt": "a cat", "why": "test" }),
            ),
        );
        assert!(text_of(&mut policy, &still).contains("still.png"));
        assert!(
            !confirmer.writes[1]
                .outgoing
                .as_ref()
                .expect("outgoing")
                .to
                .contains("gif")
        );

        let bodies = server.captured_body.lock().unwrap();
        let sent: Value = serde_json::from_str(&bodies[0]).expect("gif json");
        assert_eq!(sent["output_format"], "gif");
        assert_eq!(sent["frame_count"], 6);
        assert_eq!(sent["frame_duration_ms"], 120);
        let sent_still: Value = serde_json::from_str(&bodies[1]).expect("still json");
        for key in ["output_format", "frame_count", "frame_duration_ms"] {
            assert!(
                sent_still.get(key).is_none(),
                "{key} sent for a still: {sent_still}"
            );
        }
    }

    const REFERENCE_PNG: &[u8] = b"\x89PNG\r\n\x1a\nREFERENCE_PIXELS_ONE";
    const REFERENCE_JPG: &[u8] = b"\xff\xd8\xffREFERENCE_PIXELS_TWO";

    /// A workspace holding two pictures, and the stub's one answer.
    fn edit_fixture() -> (tempfile::TempDir, StubServer) {
        let b64 = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nEDITED");
        let server = StubServer::start(vec![StubResponse::new(
            200,
            serde_json::json!({ "data": [{ "b64_json": b64 }] }).to_string(),
        )]);
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("photo.png"), REFERENCE_PNG).expect("png");
        std::fs::write(dir.path().join("logo.jpg"), REFERENCE_JPG).expect("jpg");
        (dir, server)
    }

    /// IMAGEGEN-12. A call naming reference images is shown to the person with every path beside the
    /// model and host, goes to `/images/edits` as multipart carrying exactly those files, and saves
    /// the result untrusted and unread. Rejects: a request sent to `/images/generations`, a file
    /// left out of the upload or out of the approval, a JSON body, and an edited result left trusted.
    #[test]
    fn image_generate_uploads_the_approved_reference_images_to_the_edits_route() {
        let (dir, server) = edit_fixture();
        let workspace = Workspace::new(dir.path()).expect("workspace");
        let config = config_with_openai_stub(&server.base_url, Some("k"));
        let egress = bravebot_net::Egress::new();
        let cancel = Cancel::new();
        let harness = Harness {
            workspace: &workspace,
            config: &config,
            egress: &egress,
            cancel: &cancel,
        };
        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink);
        let mut confirmer = RecordingConfirmer::approving();
        let out = harness.call(
            &mut policy,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            &call_json(
                "image_generate",
                &serde_json::json!({
                    "path": "edited.png", "prompt": "make it blue", "why": "test",
                    "reference_paths": ["photo.png", "logo.jpg"]
                }),
            ),
        );
        let text = text_of(&mut policy, &out);
        assert!(text.contains("created edited.png"), "{text}");
        assert!(!text.contains("REFERENCE_PIXELS"), "{text}");

        let outgoing = confirmer.writes[0].outgoing.as_ref().expect("outgoing");
        assert!(
            outgoing.to.contains("photo.png") && outgoing.to.contains("logo.jpg"),
            "{}",
            outgoing.to
        );

        let paths = server.captured_path.lock().unwrap();
        assert!(paths[0].contains("/images/edits"), "{}", paths[0]);
        let headers = server.captured_headers.lock().unwrap();
        let content_type = headers[0]
            .iter()
            .find(|(name, _)| name == "content-type")
            .map(|(_, value)| value.clone())
            .expect("content-type");
        assert!(
            content_type.starts_with("multipart/form-data; boundary="),
            "{content_type}"
        );
        let body = server.captured_body.lock().unwrap();
        assert!(body[0].contains("name=\"prompt\"") && body[0].contains("make it blue"));
        assert!(body[0].contains("name=\"image[]\"; filename=\"photo.png\""));
        assert!(body[0].contains("name=\"image[]\"; filename=\"logo.jpg\""));
        assert!(
            body[0].contains("REFERENCE_PIXELS_ONE") && body[0].contains("REFERENCE_PIXELS_TWO")
        );
        assert!(policy.read_is_quarantined("edited.png"));
    }

    /// IMAGEGEN-12. A declined approval sends nothing and opens no reference. Rejects: reading or
    /// uploading a file before the person has answered.
    #[test]
    fn image_generate_edit_declined_sends_no_request_and_writes_nothing() {
        let (dir, server) = edit_fixture();
        let workspace = Workspace::new(dir.path()).expect("workspace");
        let config = config_with_openai_stub(&server.base_url, Some("k"));
        let egress = bravebot_net::Egress::new();
        let cancel = Cancel::new();
        let harness = Harness {
            workspace: &workspace,
            config: &config,
            egress: &egress,
            cancel: &cancel,
        };
        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink);
        let mut confirmer = RecordingConfirmer::rejecting();
        let out = harness.call(
            &mut policy,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            &call_json(
                "image_generate",
                &serde_json::json!({
                    "path": "edited.png", "prompt": "x", "why": "test",
                    "reference_paths": ["photo.png"]
                }),
            ),
        );
        assert!(text_of(&mut policy, &out).contains("did not approve"));
        assert_eq!(confirmer.writes.len(), 1);
        assert_eq!(server.hits.load(Ordering::SeqCst), 0);
        assert!(!dir.path().join("edited.png").exists());
        let trail = format!("{:?}", sink.events());
        assert!(
            !trail.contains("released to be sent to the image endpoint"),
            "{trail}"
        );
    }

    /// IMAGEGEN-12. Each badly named reference is refused before the person is asked and before a
    /// request is sent, with the reason that applies. Rejects: a path outside the workspace, a file
    /// that is not a picture, a GIF or PDF (a media type, but not an allowed one), a file that is not
    /// there, a directory named like a picture, the same file twice, too many files, a list holding
    /// a non-string, a string where a list belongs, and a picture over its size limit being sent.
    #[test]
    fn image_generate_refuses_badly_named_references_before_prompting_or_sending() {
        let (dir, server) = edit_fixture();
        std::fs::write(dir.path().join("notes.txt"), b"not a picture").expect("txt");
        // These have a media type of their own, so only the list of allowed ones refuses them.
        std::fs::write(dir.path().join("anim.gif"), b"GIF89a").expect("gif");
        std::fs::write(dir.path().join("doc.pdf"), b"%PDF-1.7").expect("pdf");
        std::fs::write(
            dir.path().join("huge.png"),
            vec![0u8; MAX_REFERENCE_IMAGE_BYTES + 1],
        )
        .expect("huge");
        let outside = tempfile::tempdir().expect("outside");
        std::fs::write(outside.path().join("secret.png"), REFERENCE_PNG).expect("outside png");
        let outside_path = outside.path().join("secret.png").display().to_string();
        // Named like a picture, so only the check for a directory can refuse it.
        std::fs::create_dir(dir.path().join("album.png")).expect("directory");
        let workspace = Workspace::new(dir.path()).expect("workspace");
        let config = config_with_openai_stub(&server.base_url, Some("k"));
        let egress = bravebot_net::Egress::new();
        let cancel = Cancel::new();
        let with = |paths: Value| {
            serde_json::json!({
                "path": "out.png", "prompt": "x", "why": "test", "reference_paths": paths
            })
        };
        let cases = [
            (
                with(serde_json::json!([outside_path])),
                "resolves outside the workspace",
            ),
            (with(serde_json::json!(["notes.txt"])), "is a .png"),
            (with(serde_json::json!(["anim.gif"])), "is a .png"),
            (with(serde_json::json!(["doc.pdf"])), "is a .png"),
            (with(serde_json::json!(["missing.png"])), "'missing.png': "),
            (
                with(serde_json::json!(["album.png"])),
                "is a directory, not a file",
            ),
            (
                with(serde_json::json!(["photo.png", "photo.png"])),
                "the same file twice",
            ),
            (
                with(serde_json::json!([
                    "photo.png",
                    "logo.jpg",
                    "a.png",
                    "b.png",
                    "c.png"
                ])),
                "from 1 to 4",
            ),
            (with(serde_json::json!([])), "from 1 to 4"),
            (with(serde_json::json!([5])), "list of workspace file paths"),
            (
                with(serde_json::json!("photo.png")),
                "list of workspace file paths",
            ),
            (with(serde_json::json!(["huge.png"])), "larger than"),
        ];
        for (args, expected) in cases {
            assert_refused_before_prompting(&workspace, &config, &egress, &cancel, &args, expected);
        }
        assert_eq!(server.hits.load(Ordering::SeqCst), 0);
        assert!(!dir.path().join("out.png").exists());
    }

    /// IMAGEGEN-12. A reference a `deny` rule for reading covers is refused before the person is
    /// asked and before a request is sent, whether it is the only one or follows an allowed one, and
    /// the same call with no rule goes through. Rejects: the rule being left out of the refusals made
    /// before the approval, so the file is shown to the person and uploaded.
    #[test]
    fn image_generate_refuses_a_reference_a_deny_rule_covers_before_prompting_or_sending() {
        let (dir, server) = edit_fixture();
        let workspace = Workspace::new(dir.path()).expect("workspace");
        let config = config_with_openai_stub(&server.base_url, Some("k"));
        let egress = bravebot_net::Egress::new();
        let cancel = Cancel::new();
        let with = |paths: Value| {
            serde_json::json!({
                "path": "out.png", "prompt": "x", "why": "test", "reference_paths": paths
            })
        };
        for (rule, paths) in [
            ("Read(photo.png)", serde_json::json!(["photo.png"])),
            (
                "Read(logo.jpg)",
                serde_json::json!(["photo.png", "logo.jpg"]),
            ),
        ] {
            assert_refused_before_prompting_under(
                &[rule],
                &workspace,
                &config,
                &egress,
                &cancel,
                &with(paths.clone()),
                "a deny rule in the user's settings covers",
            );
        }
        assert_eq!(server.hits.load(Ordering::SeqCst), 0);
        assert!(!dir.path().join("out.png").exists());

        // The rule is what refuses it: with another file denied, the same call is put to the person.
        let mut sink = RecordingSink::new();
        let (permissions, _) = bravebot_core::permissions::Permissions::parse(
            &["Read(unrelated.png)".to_string()],
            &[],
            &[],
            &bravebot_core::permissions::Anchors::none(),
        );
        let mut policy = open_policy(&mut sink).with_permissions(permissions);
        let mut confirmer = RecordingConfirmer::approving();
        let harness = Harness {
            workspace: &workspace,
            config: &config,
            egress: &egress,
            cancel: &cancel,
        };
        let out = harness.call(
            &mut policy,
            &mut confirmer,
            Some("openai/gpt-image-1"),
            &call_json("image_generate", &with(serde_json::json!(["photo.png"]))),
        );
        assert!(text_of(&mut policy, &out).contains("created out.png"));
        assert_eq!(confirmer.writes.len(), 1);
    }

    /// IMAGEGEN-12. Bytes leave only for the path the person was shown. Rejects: a release that
    /// ignores the endorsement, or one that lets a second path through on the first's.
    #[test]
    fn a_reference_is_released_only_for_the_exact_path_that_was_endorsed() {
        let mut sink = RecordingSink::new();
        let mut policy = open_policy(&mut sink);
        let private = || {
            bravebot_core::Labelled::new(
                b"PRIVATE_BYTES".to_vec(),
                bravebot_core::label::Label::untrusted_private(),
            )
        };
        let none = policy.release_reference_image(
            "image_generate",
            "reference_paths",
            "photo.png",
            private(),
        );
        assert!(none.is_err(), "released with no endorsement");

        policy.issue_grant("image_generate", "reference_paths", "photo.png");
        let other = policy.release_reference_image(
            "image_generate",
            "reference_paths",
            "other.png",
            private(),
        );
        assert!(other.is_err(), "released a path that was not endorsed");
        let exact = policy.release_reference_image(
            "image_generate",
            "reference_paths",
            "photo.png",
            private(),
        );
        assert_eq!(exact.ok().as_deref(), Some(&b"PRIVATE_BYTES"[..]));
        let again = policy.release_reference_image(
            "image_generate",
            "reference_paths",
            "photo.png",
            private(),
        );
        assert!(again.is_err(), "an endorsement was used twice");
    }
}
