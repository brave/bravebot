//! Voice-to-voice configuration and credential resolution.

use bravebot_config::provider::Credential;
use bravebot_config::voice::VoiceSettings;
use bravebot_config::{Config, Secret};
use bravebot_core::url::{host_of, socket_of};
use std::fmt;

/// Default OpenAI Realtime WebSocket endpoint.
pub const DEFAULT_OPENAI_REALTIME_ENDPOINT: &str = "wss://api.openai.com/v1/realtime";

/// The only host `OPENAI_API_KEY` is sent to.
pub const OPENAI_HOST: &str = "api.openai.com";

/// The only port `OPENAI_API_KEY` is sent to, over TLS.
pub const OPENAI_PORT: u16 = 443;

/// The prefix of a plain-text WebSocket endpoint. It is named once, here, so every place that
/// reads an endpoint refuses it for a host that is not this machine, and the scan that flags the
/// prefix is answered at one place.
// nosemgrep: javascript.lang.security.detect-insecure-websocket.detect-insecure-websocket
pub(crate) const PLAIN_WS_PREFIX: &str = "ws://";

/// Default OpenAI Realtime model.
pub const DEFAULT_OPENAI_REALTIME_MODEL: &str = "gpt-realtime";

/// Default OpenAI Realtime voice name.
pub const DEFAULT_OPENAI_VOICE: &str = "alloy";

/// Default OpenAI input audio transcription model.
pub const DEFAULT_TRANSCRIPTION_MODEL: &str = "gpt-4o-mini-transcribe";

/// The noise reduction the service applies to the microphone audio before it detects speech and
/// transcribes it, which keeps the assistant's own voice, played by the speakers and picked up by
/// the microphone, from being heard as the person speaking.
///
/// Self-interruption is handled by two settings. `noiseReduction` is on by default, `near_field`,
/// and `halfDuplex` is off by default. Half duplex stops sending the microphone while the assistant
/// speaks, which ends the echo for speakers without headphones and also ends interrupting the
/// assistant by voice, so a person turns it on in the `voice` block of their settings file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoiseReduction {
    /// Filtering for a microphone close to the mouth, such as a headset. The default.
    NearField,
    /// Filtering for a microphone across a room, such as a laptop's.
    FarField,
    /// No filtering.
    Off,
}

impl NoiseReduction {
    /// Every setting, in the order they are listed to a person.
    pub const ALL: &'static [Self] = &[Self::NearField, Self::FarField, Self::Off];

    /// The setting a person's word names, compared without regard to case and the edges.
    pub fn parse(word: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|kind| kind.word().eq_ignore_ascii_case(word.trim()))
    }

    /// The word the setting is written with, which is also the realtime API's `type`.
    pub const fn word(self) -> &'static str {
        match self {
            Self::NearField => "near_field",
            Self::FarField => "far_field",
            Self::Off => "off",
        }
    }
}

/// How the end of a spoken turn is found.
///
/// `server` is the default: the service detects speech and silence and answers on its own.
/// `semantic` is also detected by the service, which judges from what is said whether the person has
/// finished, rather than from silence alone. `manual` is push to talk and is the mode with no
/// detection: the session turns server detection off, and the person marks the start and end of a
/// turn, which commits the audio and asks for a response.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VadMode {
    /// Server voice activity detection. The default.
    #[default]
    Server,
    /// Semantic voice activity detection: the service decides from the content when a turn ends.
    Semantic,
    /// Push to talk, with detection off.
    Manual,
}

impl VadMode {
    /// Every mode, in the order they are listed to a person.
    pub const ALL: &'static [Self] = &[Self::Server, Self::Semantic, Self::Manual];

    /// The mode a person's word names, compared without regard to case and the edges.
    pub fn parse(word: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|mode| mode.word().eq_ignore_ascii_case(word.trim()))
    }

    /// The word the mode is written with.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Server => "server",
            Self::Semantic => "semantic",
            Self::Manual => "manual",
        }
    }
}

/// The default speech threshold of server detection.
pub const DEFAULT_VAD_THRESHOLD: f64 = 0.5;

/// The default audio kept from before speech starts under server detection, in milliseconds.
pub const DEFAULT_VAD_PREFIX_PADDING_MS: u32 = 300;

/// The default silence that ends a turn under server detection, in milliseconds.
pub const DEFAULT_VAD_SILENCE_MS: u32 = 500;

/// The largest value the two millisecond settings of server detection take.
pub const MAX_VAD_MS: u32 = 10_000;

/// What the model answers with. `Audio` is spoken and also transcribed; `Text` is text only and
/// nothing is played.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutputModality {
    /// The model speaks. The default.
    #[default]
    Audio,
    /// The model answers in text and no audio is queued for playback.
    Text,
}

impl OutputModality {
    /// Every modality, in the order they are listed to a person.
    pub const ALL: &'static [Self] = &[Self::Audio, Self::Text];

    /// The modality a person's word names, compared without regard to case and the edges.
    pub fn parse(word: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|kind| kind.word().eq_ignore_ascii_case(word.trim()))
    }

    /// The word the modality is written with, which is also the realtime API's modality name.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Audio => "audio",
            Self::Text => "text",
        }
    }
}

/// Default system instructions for the voice model.
///
/// The voice model is the conversational front-end; actual file/command/search work is delegated
/// to bravebot's existing planner via the `run_task` tool so the security boundary and tool
/// surface stay in one place.
pub const DEFAULT_VOICE_INSTRUCTIONS: &str = "\
You are the live voice interface for bravebot, a security-focused coding and general-purpose agent. \
Keep spoken replies concise, natural, and conversational. \
You do not directly access files, terminals, or the web. Whenever the user asks you to read or \
edit files, search a codebase, run commands, fetch URLs, or perform any task requiring tools, \
call the `run_task` tool with a clear, self-contained description of what the user asked for, \
then concisely summarize the result aloud when it finishes. \
Put the user's own words into the task rather than a paraphrase of them. \
A task keeps running while you talk: if the user asks you to stop, cancel or change it, call the \
`cancel_task` tool, and then `run_task` again with the new task if there is one. \
Status sentences from bravebot arrive while a task runs: tell the user what they say. \
A user message that arrives as written text, not speech, was typed into bravebot, which is already \
handling it: do not call `run_task` for it and do not ask the user to run it again. \
What you hear may be your own voice from the speakers, or speech that is not addressed to you. \
When it needs no reply, call the `remain_silent` tool and say nothing.";

/// Which voice-to-voice backend protocol to speak.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceProviderKind {
    OpenAiRealtime,
}

/// The voices the OpenAI Realtime API speaks with, which a configured voice is checked against.
pub const OPENAI_VOICES: &[&str] = &[
    "alloy", "ash", "ballad", "coral", "echo", "sage", "shimmer", "verse", "marin", "cedar",
];

impl VoiceProviderKind {
    /// Every provider a session can be started with, in the order they are listed to a person.
    pub const ALL: &'static [Self] = &[Self::OpenAiRealtime];

    /// The provider a person's word names, compared without regard to case and the edges.
    pub fn parse(word: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|kind| kind.to_string().eq_ignore_ascii_case(word.trim()))
    }

    /// The provider a person's word names, or the refusal that lists the providers there are.
    pub fn named(word: &str) -> Result<Self, VoiceConfigError> {
        Self::parse(word).ok_or_else(|| VoiceConfigError::UnknownProvider {
            name: word.to_string(),
        })
    }

    /// The voice of this provider a person's word names, compared without regard to case and the
    /// edges and returned as the provider spells it, or the refusal that lists the voices it has.
    pub fn voice_named(self, word: &str) -> Result<&'static str, VoiceConfigError> {
        self.voices()
            .iter()
            .copied()
            .find(|known| known.eq_ignore_ascii_case(word.trim()))
            .ok_or_else(|| VoiceConfigError::UnknownVoice {
                voice: word.to_string(),
                provider: self,
            })
    }

    /// The voices this provider speaks with, which `/voice voices` lists and a configured voice is
    /// checked against.
    pub const fn voices(self) -> &'static [&'static str] {
        match self {
            Self::OpenAiRealtime => OPENAI_VOICES,
        }
    }

    const fn default_endpoint(self) -> &'static str {
        match self {
            Self::OpenAiRealtime => DEFAULT_OPENAI_REALTIME_ENDPOINT,
        }
    }

    const fn default_model(self) -> &'static str {
        match self {
            Self::OpenAiRealtime => DEFAULT_OPENAI_REALTIME_MODEL,
        }
    }

    const fn default_voice(self) -> &'static str {
        match self {
            Self::OpenAiRealtime => DEFAULT_OPENAI_VOICE,
        }
    }
}

impl fmt::Display for VoiceProviderKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OpenAiRealtime => f.write_str("openai-realtime"),
        }
    }
}

/// Resolved settings for starting a voice-to-voice session.
#[derive(Clone)]
pub struct VoiceConfig {
    pub provider: VoiceProviderKind,
    pub endpoint: String,
    pub model: String,
    pub voice: String,
    pub transcription_model: String,
    pub api_key: Secret,
    pub instructions: String,
    /// The noise reduction the service applies to the microphone audio.
    pub noise_reduction: NoiseReduction,
    /// Whether the microphone is not sent while the assistant speaks.
    pub half_duplex: bool,
    /// How the end of a spoken turn is found.
    pub vad_mode: VadMode,
    /// The speech threshold of server detection, from 0.0 to 1.0. Used by `server` only.
    pub vad_threshold: f64,
    /// The audio kept from before speech starts, in milliseconds. Used by `server` only.
    pub vad_prefix_padding_ms: u32,
    /// The silence that ends a turn, in milliseconds. Used by `server` only.
    pub vad_silence_ms: u32,
    /// What the model answers with.
    pub output_modality: OutputModality,
    /// The microphone to open, as the person named it, or `None` for the system default.
    pub input_device: Option<String>,
    /// The speaker to open, as the person named it, or `None` for the system default.
    pub output_device: Option<String>,
}

impl fmt::Debug for VoiceConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VoiceConfig")
            .field("provider", &self.provider)
            .field("endpoint", &self.endpoint)
            .field("model", &self.model)
            .field("voice", &self.voice)
            .field("transcription_model", &self.transcription_model)
            .field("noise_reduction", &self.noise_reduction)
            .field("half_duplex", &self.half_duplex)
            .field("vad_mode", &self.vad_mode)
            .field("vad_threshold", &self.vad_threshold)
            .field("vad_prefix_padding_ms", &self.vad_prefix_padding_ms)
            .field("vad_silence_ms", &self.vad_silence_ms)
            .field("output_modality", &self.output_modality)
            .field("input_device", &self.input_device)
            .field("output_device", &self.output_device)
            .field("api_key", &"<redacted>")
            .finish()
    }
}

/// Error resolving voice configuration or credentials.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoiceConfigError {
    MissingApiKey,
    /// The provider a setting, variable or choice named is not one a session can be started with.
    UnknownProvider {
        name: String,
    },
    /// The voice is not one the provider speaks with.
    UnknownVoice {
        voice: String,
        provider: VoiceProviderKind,
    },
    /// The noise reduction is not one the realtime API takes.
    UnknownNoiseReduction {
        name: String,
    },
    /// The voice activity detection mode is not one a session can use.
    UnknownVadMode {
        name: String,
    },
    /// The output modality is not `audio` or `text`.
    UnknownOutputModality {
        name: String,
    },
    /// A server detection number is not a figure in range: the threshold is from 0.0 to 1.0, and
    /// the padding and silence are whole milliseconds from 0 to 10000.
    InvalidVadSetting {
        /// The key, as written in the `voice` block.
        key: &'static str,
        /// The figure as it was stated.
        value: String,
    },
    /// The endpoint is for a host the key may not be sent to. Names the host and why, never a key.
    KeyHostRefused {
        host: String,
        reason: String,
    },
}

impl fmt::Display for VoiceConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingApiKey => f.write_str(
                "no OpenAI API key found for voice mode (set OPENAI_API_KEY or configure the openai provider)",
            ),
            Self::UnknownProvider { name } => {
                let available: Vec<String> = VoiceProviderKind::ALL
                    .iter()
                    .map(ToString::to_string)
                    .collect();
                write!(
                    f,
                    "unknown voice provider `{name}` (available: {})",
                    available.join(", ")
                )
            }
            Self::UnknownVoice { voice, provider } => write!(
                f,
                "unknown voice `{voice}` for {provider} (available: {})",
                provider.voices().join(", ")
            ),
            Self::UnknownNoiseReduction { name } => {
                let available: Vec<&str> = NoiseReduction::ALL
                    .iter()
                    .map(|setting| setting.word())
                    .collect();
                write!(
                    f,
                    "unknown voice noise reduction `{name}` (available: {})",
                    available.join(", ")
                )
            }
            Self::UnknownVadMode { name } => {
                let available: Vec<&str> = VadMode::ALL.iter().map(|mode| mode.word()).collect();
                write!(
                    f,
                    "unknown voice vad mode `{name}` (available: {})",
                    available.join(", ")
                )
            }
            Self::UnknownOutputModality { name } => {
                let available: Vec<&str> = OutputModality::ALL.iter().map(|m| m.word()).collect();
                write!(
                    f,
                    "unknown voice output modality `{name}` (available: {})",
                    available.join(", ")
                )
            }
            Self::InvalidVadSetting { key, value } => {
                let expected = if *key == "vadThreshold" {
                    "a number from 0.0 to 1.0".to_string()
                } else {
                    format!("a whole number of milliseconds from 0 to {MAX_VAD_MS}")
                };
                write!(f, "invalid voice {key} `{value}` (expected {expected})")
            }
            Self::KeyHostRefused { host, reason } => {
                write!(f, "refusing to send an API key to {host}: {reason}")
            }
        }
    }
}

impl std::error::Error for VoiceConfigError {}

/// Resolve voice configuration from `Config` and environment variables.
///
/// Checks `BRAVEBOT_VOICE_PROVIDER`, `BRAVEBOT_VOICE_ENDPOINT`, `BRAVEBOT_VOICE_MODEL`, and
/// `BRAVEBOT_VOICE_NAME` overrides,
/// and resolves the API key from the configured `openai` provider block (env, stored gateway key,
/// key file, or inline apiKey) before falling back to `OPENAI_API_KEY`. A key is only returned for
/// an endpoint on the host it belongs to, so `BRAVEBOT_VOICE_ENDPOINT` cannot send either key to
/// another host.
pub fn resolve_voice_config(config: &Config) -> Result<VoiceConfig, VoiceConfigError> {
    resolve_voice_config_with(config, |name| std::env::var(name).ok())
}

/// Testable version of [`resolve_voice_config`] taking an explicit environment lookup, with no
/// `voice` settings and no choice made during the session.
pub fn resolve_voice_config_with(
    config: &Config,
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<VoiceConfig, VoiceConfigError> {
    resolve_voice_config_in(
        config,
        &VoiceSettings::default(),
        &VoiceSettings::default(),
        lookup,
    )
}

/// The provider the three sources name, strongest first as for [`resolve_voice_config_in`], or the
/// default where none names one. A name that is not a provider is refused and never replaced by the
/// default, since the default would send the key to a service the person did not choose.
pub fn provider_in(
    settings: &VoiceSettings,
    chosen: &VoiceSettings,
    lookup: &impl Fn(&str) -> Option<String>,
) -> Result<VoiceProviderKind, VoiceConfigError> {
    let named = chosen
        .provider
        .clone()
        .or_else(|| lookup("BRAVEBOT_VOICE_PROVIDER").filter(|v| !v.trim().is_empty()))
        .or_else(|| settings.provider.clone());
    match named {
        None => Ok(VoiceProviderKind::OpenAiRealtime),
        Some(name) => VoiceProviderKind::named(&name),
    }
}

/// Resolve voice configuration from three sources, strongest first: `chosen`, what the person set
/// during this session; the environment, which wins over a file as it does for every other setting
/// that has a variable; and `settings`, the `voice` block of the person's own settings files. A key
/// none of them states takes the provider's default.
///
/// The provider decides the defaults and the voices a voice is checked against. The endpoint's
/// host is checked for the key afterwards, whichever source named it.
pub fn resolve_voice_config_in(
    config: &Config,
    settings: &VoiceSettings,
    chosen: &VoiceSettings,
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<VoiceConfig, VoiceConfigError> {
    let provider = provider_in(settings, chosen, &lookup)?;
    let pick = |chosen: &Option<String>, variable: &str, file: &Option<String>| {
        chosen
            .clone()
            .or_else(|| lookup(variable).filter(|v| !v.trim().is_empty()))
            .or_else(|| file.clone())
    };
    let endpoint = pick(
        &chosen.endpoint,
        "BRAVEBOT_VOICE_ENDPOINT",
        &settings.endpoint,
    )
    .unwrap_or_else(|| provider.default_endpoint().to_string());
    let model = pick(&chosen.model, "BRAVEBOT_VOICE_MODEL", &settings.model)
        .unwrap_or_else(|| provider.default_model().to_string());
    let voice = pick(&chosen.voice, "BRAVEBOT_VOICE_NAME", &settings.voice)
        .unwrap_or_else(|| provider.default_voice().to_string());
    let voice = provider.voice_named(&voice)?.to_string();
    let noise_reduction = match chosen
        .noise_reduction
        .as_ref()
        .or(settings.noise_reduction.as_ref())
    {
        None => NoiseReduction::NearField,
        Some(name) => NoiseReduction::parse(name)
            .ok_or_else(|| VoiceConfigError::UnknownNoiseReduction { name: name.clone() })?,
    };
    let half_duplex = chosen.half_duplex.or(settings.half_duplex).unwrap_or(false);
    let vad_mode = match chosen.vad_mode.as_ref().or(settings.vad_mode.as_ref()) {
        None => VadMode::Server,
        Some(name) => VadMode::parse(name)
            .ok_or_else(|| VoiceConfigError::UnknownVadMode { name: name.clone() })?,
    };
    let vad_threshold = vad_threshold_in(
        chosen
            .vad_threshold
            .as_ref()
            .or(settings.vad_threshold.as_ref()),
    )?;
    let vad_prefix_padding_ms = vad_millis(
        "vadPrefixPaddingMs",
        chosen
            .vad_prefix_padding_ms
            .as_ref()
            .or(settings.vad_prefix_padding_ms.as_ref()),
        DEFAULT_VAD_PREFIX_PADDING_MS,
    )?;
    let vad_silence_ms = vad_millis(
        "vadSilenceMs",
        chosen
            .vad_silence_ms
            .as_ref()
            .or(settings.vad_silence_ms.as_ref()),
        DEFAULT_VAD_SILENCE_MS,
    )?;
    let output_modality = match chosen
        .output_modality
        .as_ref()
        .or(settings.output_modality.as_ref())
    {
        None => OutputModality::Audio,
        Some(name) => OutputModality::parse(name)
            .ok_or_else(|| VoiceConfigError::UnknownOutputModality { name: name.clone() })?,
    };
    let input_device = chosen
        .input_device
        .clone()
        .or_else(|| settings.input_device.clone());
    let output_device = chosen
        .output_device
        .clone()
        .or_else(|| settings.output_device.clone());

    let api_key = resolve_openai_key(config, &lookup, &endpoint)?;

    Ok(VoiceConfig {
        provider,
        endpoint,
        model,
        voice,
        transcription_model: DEFAULT_TRANSCRIPTION_MODEL.to_string(),
        api_key,
        instructions: DEFAULT_VOICE_INSTRUCTIONS.to_string(),
        noise_reduction,
        half_duplex,
        vad_mode,
        vad_threshold,
        vad_prefix_padding_ms,
        vad_silence_ms,
        output_modality,
        input_device,
        output_device,
    })
}

/// The activation threshold of server detection: a number from 0.0 to 1.0, or the default where
/// nothing states one.
fn vad_threshold_in(stated: Option<&String>) -> Result<f64, VoiceConfigError> {
    match stated {
        None => Ok(DEFAULT_VAD_THRESHOLD),
        Some(text) => text
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|figure| (0.0..=1.0).contains(figure))
            .ok_or_else(|| VoiceConfigError::InvalidVadSetting {
                key: "vadThreshold",
                value: text.clone(),
            }),
    }
}

/// A millisecond setting of server detection: a whole number from 0 to [`MAX_VAD_MS`], or `default`
/// where nothing states one.
fn vad_millis(
    key: &'static str,
    stated: Option<&String>,
    default: u32,
) -> Result<u32, VoiceConfigError> {
    match stated {
        None => Ok(default),
        Some(text) => text
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|millis| *millis <= MAX_VAD_MS)
            .ok_or_else(|| VoiceConfigError::InvalidVadSetting {
                key,
                value: text.clone(),
            }),
    }
}

/// Where a URL connects: lowercased host, port, and whether the scheme is encrypted.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Target {
    host: String,
    port: u16,
    tls: bool,
}

/// The target of `url` for the schemes `ws`, `wss`, `http` and `https`, with the scheme's default
/// port where the URL states none. `Err` is the reason it cannot be used.
///
/// Refuses userinfo, because `wss://api.openai.com@evil.example/` names `evil.example` and is the
/// usual way to make a check on the text before the `@` pass. Refuses a port that is not a number
/// from 0 to 65535.
fn target_of(url: &str) -> Result<Target, &'static str> {
    let (tls, rest) = if let Some(rest) = url.strip_prefix("wss://") {
        (true, rest)
    } else if let Some(rest) = url.strip_prefix("https://") {
        (true, rest)
    } else if let Some(rest) = url.strip_prefix(PLAIN_WS_PREFIX) {
        (false, rest)
    } else if let Some(rest) = url.strip_prefix("http://") {
        (false, rest)
    } else {
        return Err("the URL is not a ws, wss, http or https URL");
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains('@') {
        return Err("the endpoint has userinfo before the host");
    }
    let http_url = format!("{}://{rest}", if tls { "https" } else { "http" });
    let host = host_of(&http_url).ok_or("the endpoint names no host")?;
    // `socket_of` states the port written, else the scheme's default, and names no socket for a
    // `:` that is not followed by a number a port can be.
    let port = socket_of(&http_url)
        .and_then(|socket| socket.rsplit_once(':')?.1.parse::<u16>().ok())
        .ok_or("the port is not valid")?;
    Ok(Target { host, port, tls })
}

/// The target of a `ws` or `wss` endpoint, or the refusal for it.
fn endpoint_target(endpoint: &str) -> Result<Target, VoiceConfigError> {
    let shown = host_of(endpoint).unwrap_or_else(|| "<none>".to_string());
    let refuse = |reason: &str| VoiceConfigError::KeyHostRefused {
        host: shown.clone(),
        reason: reason.to_string(),
    };
    if !(endpoint.starts_with("wss://") || endpoint.starts_with(PLAIN_WS_PREFIX)) {
        return Err(refuse("the endpoint is not a ws or wss URL"));
    }
    target_of(endpoint).map_err(refuse)
}

/// The key for `endpoint`, from the configured `openai` provider or `OPENAI_API_KEY`.
///
/// The provider's key is returned only where the endpoint's host and port are the provider's own,
/// and `OPENAI_API_KEY` only where the endpoint is `wss://` to `api.openai.com` on port 443. Hosts
/// are compared whole and without regard to case, so a suffix or a longer name does not match.
fn resolve_openai_key(
    config: &Config,
    lookup: &impl Fn(&str) -> Option<String>,
    endpoint: &str,
) -> Result<Secret, VoiceConfigError> {
    let provider_key = config
        .provider_for("openai/gpt-realtime")
        .and_then(|route| match route.provider.credential(lookup) {
            Credential::Token(secret) if !secret.is_empty() => {
                Some((secret, target_of(&route.provider.base_url).ok()))
            }
            _ => None,
        });
    let env_key = lookup("OPENAI_API_KEY")
        .filter(|v| !v.trim().is_empty())
        .map(Secret::new);
    key_for_endpoint(provider_key, env_key, endpoint)
}

/// Pick the key whose host and port the endpoint is, or refuse.
///
/// `provider_key` carries the configured provider's key with where that provider is reached.
/// The environment key travels only over TLS, so a plain `ws` endpoint is refused for it. The
/// provider's key travels over the same kind of connection the provider is reached by: an `https`
/// provider's key is refused for a plain `ws` endpoint, and an `http` provider's key is returned
/// only for a plain `ws` endpoint to the same host and port, which the mint request then refuses
/// unless the host is this machine.
fn key_for_endpoint(
    provider_key: Option<(Secret, Option<Target>)>,
    env_key: Option<Secret>,
    endpoint: &str,
) -> Result<Secret, VoiceConfigError> {
    if provider_key.is_none() && env_key.is_none() {
        return Err(VoiceConfigError::MissingApiKey);
    }

    let Target { host, port, tls } = endpoint_target(endpoint)?;
    let mut allowed = Vec::new();
    if let Some((secret, Some(provider))) = provider_key {
        if provider.host == host && provider.port == port {
            if provider.tls == tls {
                return Ok(secret);
            }
            return Err(VoiceConfigError::KeyHostRefused {
                reason: if tls {
                    "the provider is reached without TLS, and the endpoint is wss://".to_string()
                } else {
                    "a plain ws endpoint would send the key unencrypted to a provider that is reached over TLS"
                        .to_string()
                },
                host,
            });
        }
        allowed.push(format!("{}:{}", provider.host, provider.port));
    }
    if let Some(secret) = env_key {
        if host == OPENAI_HOST && !tls {
            return Err(VoiceConfigError::KeyHostRefused {
                host,
                reason:
                    "a plain ws endpoint would send the key unencrypted, and the key is only sent over wss"
                        .to_string(),
            });
        }
        if host == OPENAI_HOST && port == OPENAI_PORT {
            return Ok(secret);
        }
        allowed.push(format!("{OPENAI_HOST}:{OPENAI_PORT}"));
    }
    Err(VoiceConfigError::KeyHostRefused {
        reason: format!(
            "the endpoint is {host}:{port}, and a key is only sent to {}",
            allowed.join(" or ")
        ),
        host,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_config() -> Config {
        Config::from_lookup(|name| match name {
            "SERVICES_KEY_AICHAT" => Some("test-key".to_string()),
            "BRAVE_SERVICES_KEY_ID" => Some("test-id".to_string()),
            "BRAVE_AI_CHAT_ENDPOINT" => Some("https://example.invalid".to_string()),
            _ => None,
        })
        .unwrap()
    }

    #[test]
    fn applies_model_and_voice_overrides() {
        let config = empty_config();
        let resolved = resolve_voice_config_with(&config, |name| match name {
            "OPENAI_API_KEY" => Some("sk-test-123".to_string()),
            "BRAVEBOT_VOICE_MODEL" => Some("gpt-realtime-mini".to_string()),
            "BRAVEBOT_VOICE_NAME" => Some("verse".to_string()),
            _ => None,
        })
        .unwrap();

        assert_eq!(resolved.provider, VoiceProviderKind::OpenAiRealtime);
        assert_eq!(resolved.model, "gpt-realtime-mini");
        assert_eq!(resolved.voice, "verse");
        assert_eq!(resolved.endpoint, DEFAULT_OPENAI_REALTIME_ENDPOINT);
        assert_eq!(resolved.api_key.expose(), "sk-test-123");
    }

    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn refused_host(result: Result<VoiceConfig, VoiceConfigError>) -> String {
        match result {
            Err(VoiceConfigError::KeyHostRefused { host, .. }) => host,
            Err(other) => panic!("a different refusal: {other}"),
            Ok(_) => panic!("the key was returned for a host it does not belong to"),
        }
    }

    /// `OPENAI_API_KEY` is returned only for `api.openai.com`. The regression it rejects is a
    /// `BRAVEBOT_VOICE_ENDPOINT` that sends the key to another host, loopback included.
    #[test]
    fn env_key_is_refused_for_another_host_and_the_refusal_names_it() {
        let config = empty_config();
        for endpoint in [
            "wss://evil.example/v1/realtime",
            "ws://127.0.0.1:9999/realtime",
            "wss://api.openai.com.evil.example/v1/realtime",
            "wss://evilapi.openai.com/v1/realtime",
        ] {
            let result = resolve_voice_config_with(&config, |name| match name {
                "OPENAI_API_KEY" => Some("sk-test-123".to_string()),
                "BRAVEBOT_VOICE_ENDPOINT" => Some(endpoint.to_string()),
                _ => None,
            });
            if let Err(err) = &result {
                let shown = err.to_string();
                assert!(!shown.contains("sk-test-123"), "{shown}");
                assert!(shown.contains("api.openai.com"), "{shown}");
            }
            let host = refused_host(result);
            assert!(
                endpoint.contains(&host),
                "{host} is not named in {endpoint}"
            );
        }
    }

    /// The key goes to port 443 only. `api.openai.com` on another port is another service, and a
    /// plain `ws` URL to the openai host would carry the key unencrypted.
    #[test]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn env_key_is_refused_for_another_port_and_for_plaintext() {
        let config = empty_config();
        for (endpoint, reason_names) in [
            ("wss://api.openai.com:9999/v1/realtime", "9999"),
            ("wss://api.openai.com:80/v1/realtime", "80"),
            ("wss://api.openai.com:/v1/realtime", "port"),
            ("wss://api.openai.com:https/v1/realtime", "port"),
            // nosemgrep: javascript.lang.security.detect-insecure-websocket.detect-insecure-websocket
            ("ws://api.openai.com/v1/realtime", "unencrypted"),
            // nosemgrep: javascript.lang.security.detect-insecure-websocket.detect-insecure-websocket
            ("ws://api.openai.com:443/v1/realtime", "unencrypted"),
        ] {
            let result = resolve_voice_config_with(&config, |name| match name {
                "OPENAI_API_KEY" => Some("sk-test-123".to_string()),
                "BRAVEBOT_VOICE_ENDPOINT" => Some(endpoint.to_string()),
                _ => None,
            });
            let Err(err) = result else {
                panic!("the key was sent to {endpoint}");
            };
            let shown = err.to_string();
            assert!(!shown.contains("sk-test-123"), "{shown}");
            assert!(shown.contains("api.openai.com"), "{shown}");
            assert!(shown.contains(reason_names), "{endpoint}: {shown}");
        }
    }

    #[test]
    fn env_key_is_accepted_for_the_openai_host_in_any_case_and_port() {
        let config = empty_config();
        for endpoint in [
            DEFAULT_OPENAI_REALTIME_ENDPOINT,
            "wss://API.OpenAI.com:443/v1/realtime",
            "wss://api.openai.com:443",
        ] {
            let resolved = resolve_voice_config_with(&config, |name| match name {
                "OPENAI_API_KEY" => Some("sk-test-123".to_string()),
                "BRAVEBOT_VOICE_ENDPOINT" => Some(endpoint.to_string()),
                _ => None,
            })
            .unwrap();
            assert_eq!(resolved.api_key.expose(), "sk-test-123");
        }
    }

    /// `wss://api.openai.com@evil.example/` connects to `evil.example`. It is refused whichever
    /// side of the `@` is the openai host.
    #[test]
    fn userinfo_in_the_endpoint_is_refused() {
        let config = empty_config();
        for endpoint in [
            "wss://api.openai.com@evil.example/v1/realtime",
            "wss://api.openai.com:pw@api.openai.com/v1/realtime",
            "wss://user@api.openai.com/v1/realtime",
        ] {
            let result = resolve_voice_config_with(&config, |name| match name {
                "OPENAI_API_KEY" => Some("sk-test-123".to_string()),
                "BRAVEBOT_VOICE_ENDPOINT" => Some(endpoint.to_string()),
                _ => None,
            });
            if let Err(err) = &result {
                assert!(!err.to_string().contains("sk-test-123"));
            }
            refused_host(result);
        }
    }

    #[test]
    fn an_endpoint_that_is_not_a_websocket_url_is_refused() {
        let config = empty_config();
        let result = resolve_voice_config_with(&config, |name| match name {
            "OPENAI_API_KEY" => Some("sk-test-123".to_string()),
            "BRAVEBOT_VOICE_ENDPOINT" => Some("https://api.openai.com/v1/realtime".to_string()),
            _ => None,
        });
        refused_host(result);
    }

    /// A configured provider's key goes only to that provider's host. The configured `openai`
    /// provider cannot be built outside the config crate, so this drives the host decision with the
    /// key and host `resolve_openai_key` reads from a provider block.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    #[expect(clippy::panic, reason = "a test fails by panicking")]
    fn a_configured_providers_key_goes_only_to_its_own_host() {
        let provider = || {
            Some((
                Secret::new("sk-provider"),
                target_of("https://gw.example:8443/v1").ok(),
            ))
        };

        let accepted = key_for_endpoint(provider(), None, "wss://GW.example:8443/v1/realtime")
            .expect("the provider's own host and port");
        assert_eq!(accepted.expose(), "sk-provider");

        for endpoint in [
            "wss://evil.example:8443/v1/realtime",
            // The provider's host on another port, and on the default port it does not state.
            "wss://gw.example/v1/realtime",
            "wss://gw.example:9999/v1/realtime",
            "wss://evilgw.example:8443/v1/realtime",
            "wss://gw.example.evil.example:8443/v1/realtime",
            "wss://api.openai.com/v1/realtime",
            "wss://gw.example@evil.example:8443/v1/realtime",
        ] {
            let err = key_for_endpoint(provider(), None, endpoint).expect_err(endpoint);
            let shown = err.to_string();
            assert!(!shown.contains("sk-provider"), "{shown}");
            assert!(shown.contains("refusing to send an API key to"), "{shown}");
            let VoiceConfigError::KeyHostRefused { host, reason } = &err else {
                panic!("a different refusal: {shown}");
            };
            assert!(endpoint.contains(host.as_str()), "{host} in {endpoint}");
            if !endpoint.contains('@') {
                // A host that is merely not the provider's names where the key may go.
                assert!(reason.contains("gw.example:8443"), "{shown}");
            }
        }

        // With both keys, each goes only to its own host.
        let both = |endpoint| {
            key_for_endpoint(provider(), Some(Secret::new("sk-env")), endpoint)
                .map(|secret| secret.expose().to_string())
        };
        assert_eq!(both("wss://gw.example:8443/x").unwrap(), "sk-provider");
        assert_eq!(both(DEFAULT_OPENAI_REALTIME_ENDPOINT).unwrap(), "sk-env");
        both("wss://evil.example/x").unwrap_err();
    }

    /// A provider at `https://` does not get its key over a plain `ws` URL to its own host, and a
    /// provider at a loopback `http://` URL gets it over a plain `ws` URL to that same host and port.
    /// The regression it rejects is a provider key sent in cleartext because only the host and port
    /// were compared.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_configured_providers_key_follows_the_providers_own_scheme() {
        let https = || {
            Some((
                Secret::new("sk-provider"),
                target_of("https://gw.example:8443/v1").ok(),
            ))
        };
        // nosemgrep: javascript.lang.security.detect-insecure-websocket.detect-insecure-websocket
        let err = key_for_endpoint(https(), None, "ws://gw.example:8443/v1/realtime")
            .expect_err("the provider key was sent in cleartext");
        let shown = err.to_string();
        assert!(!shown.contains("sk-provider"), "{shown}");
        assert!(shown.contains("gw.example"), "{shown}");
        assert!(shown.contains("unencrypted"), "{shown}");

        let loopback = || {
            Some((
                Secret::new("sk-local"),
                target_of("http://127.0.0.1:9000/v1").ok(),
            ))
        };
        let accepted = key_for_endpoint(loopback(), None, "ws://127.0.0.1:9000/v1/realtime")
            .expect("the loopback provider's own host and port");
        assert_eq!(accepted.expose(), "sk-local");
        key_for_endpoint(loopback(), None, "ws://127.0.0.1:9001/v1/realtime").unwrap_err();
        key_for_endpoint(loopback(), None, "wss://127.0.0.1:9000/v1/realtime").unwrap_err();
    }

    fn settings(model: Option<&str>, voice: Option<&str>) -> VoiceSettings {
        VoiceSettings {
            model: model.map(str::to_string),
            voice: voice.map(str::to_string),
            ..VoiceSettings::default()
        }
    }

    fn resolve_in(
        file: &VoiceSettings,
        chosen: &VoiceSettings,
        environment: &[(&str, &str)],
    ) -> Result<VoiceConfig, VoiceConfigError> {
        let environment: Vec<(String, String)> = environment
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect();
        resolve_voice_config_in(&empty_config(), file, chosen, |name| {
            if name == "OPENAI_API_KEY" {
                return Some("sk-test-123".to_string());
            }
            environment
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.clone())
        })
    }

    /// A setting in the person's file is used where nothing stronger states the key, the
    /// environment beats the file, and a choice made in the session beats both. Each key is ranked on
    /// its own, so a choice for the voice leaves the file's model in force. The regression it
    /// rejects is a resolver that reads one source for every key, or ranks the file above the
    /// environment.
    #[test]
    fn a_session_choice_beats_the_environment_which_beats_the_file_key_by_key() {
        let file = settings(Some("file-model"), Some("coral"));
        let none = VoiceSettings::default();

        let from_file = resolve_in(&file, &none, &[]).unwrap();
        assert_eq!(from_file.model, "file-model");
        assert_eq!(from_file.voice, "coral");

        let from_env = resolve_in(
            &file,
            &none,
            &[
                ("BRAVEBOT_VOICE_MODEL", "env-model"),
                ("BRAVEBOT_VOICE_NAME", "ash"),
            ],
        )
        .unwrap();
        assert_eq!(from_env.model, "env-model");
        assert_eq!(from_env.voice, "ash");

        let chosen = settings(None, Some("verse"));
        let from_choice = resolve_in(
            &file,
            &chosen,
            &[
                ("BRAVEBOT_VOICE_MODEL", "env-model"),
                ("BRAVEBOT_VOICE_NAME", "ash"),
            ],
        )
        .unwrap();
        assert_eq!(from_choice.voice, "verse");
        assert_eq!(from_choice.model, "env-model", "the choice named no model");

        let defaults = resolve_in(&none, &none, &[]).unwrap();
        assert_eq!(defaults.model, DEFAULT_OPENAI_REALTIME_MODEL);
        assert_eq!(defaults.voice, DEFAULT_OPENAI_VOICE);
        assert_eq!(defaults.endpoint, DEFAULT_OPENAI_REALTIME_ENDPOINT);
    }

    /// The endpoint a file names is held to the same host check as one the environment names, so a
    /// settings file cannot send the key to a host it does not belong to.
    #[test]
    fn an_endpoint_from_the_settings_file_is_refused_for_another_host() {
        let file = VoiceSettings {
            endpoint: Some("wss://evil.example/v1/realtime".to_string()),
            ..VoiceSettings::default()
        };
        let host = refused_host(resolve_in(&file, &VoiceSettings::default(), &[]));
        assert_eq!(host, "evil.example");
    }

    /// A voice the provider does not speak with is refused before a connection, naming the voice
    /// and what is available, whichever source stated it, and a known voice is accepted in any case
    /// and spelled as the provider spells it.
    #[test]
    fn a_voice_the_provider_does_not_have_is_refused_with_the_list() {
        let none = VoiceSettings::default();
        for (file, chosen, env) in [
            (settings(None, Some("nobody")), none.clone(), vec![]),
            (none.clone(), settings(None, Some("nobody")), vec![]),
            (
                none.clone(),
                none.clone(),
                vec![("BRAVEBOT_VOICE_NAME", "nobody")],
            ),
        ] {
            let err = resolve_in(&file, &chosen, &env).unwrap_err();
            assert!(
                matches!(&err, VoiceConfigError::UnknownVoice { voice, .. } if voice == "nobody"),
                "{err}"
            );
            let shown = err.to_string();
            assert!(
                shown.contains("nobody") && shown.contains("marin"),
                "{shown}"
            );
        }
        let known = resolve_in(&settings(None, Some(" MARIN ")), &none, &[]).unwrap();
        assert_eq!(known.voice, "marin");
    }

    /// A provider the build cannot speak is refused by name with the ones it can, from each source,
    /// and the one it can is accepted in any case. The regression it rejects is an unknown word
    /// that falls back to OpenAI, which sends the key to a service the person did not choose.
    #[test]
    fn an_unknown_provider_is_refused_and_a_known_one_is_chosen() {
        let none = VoiceSettings::default();
        let named = |name: &str| VoiceSettings {
            provider: Some(name.to_string()),
            ..VoiceSettings::default()
        };
        for (file, chosen, env) in [
            (named("gemini-live"), none.clone(), vec![]),
            (none.clone(), named("gemini-live"), vec![]),
            (
                none.clone(),
                none.clone(),
                vec![("BRAVEBOT_VOICE_PROVIDER", "gemini-live")],
            ),
        ] {
            let err = resolve_in(&file, &chosen, &env).unwrap_err();
            assert_eq!(
                err,
                VoiceConfigError::UnknownProvider {
                    name: "gemini-live".to_string()
                }
            );
            assert!(err.to_string().contains("openai-realtime"), "{err}");
        }
        let chosen = resolve_in(&named("OpenAI-Realtime"), &none, &[]).unwrap();
        assert_eq!(chosen.provider, VoiceProviderKind::OpenAiRealtime);
    }

    /// With no source stating it, the turn mode is server detection. A file or session choice of
    /// `manual` selects push to talk, a session choice beats the file, and any other word is refused
    /// by name with the ones there are.
    ///
    /// Rejects a default of push to talk, and a misspelling that falls back to server detection.
    #[test]
    fn vad_mode_defaults_to_server_and_is_checked() {
        let none = VoiceSettings::default();
        assert_eq!(
            resolve_in(&none, &none, &[]).unwrap().vad_mode,
            VadMode::Server
        );
        let with = |word: &str| VoiceSettings {
            vad_mode: Some(word.to_string()),
            ..VoiceSettings::default()
        };
        let file = resolve_in(&with(" Manual "), &none, &[]).unwrap();
        assert_eq!(file.vad_mode, VadMode::Manual);
        let chosen = resolve_in(&with("manual"), &with("server"), &[]).unwrap();
        assert_eq!(chosen.vad_mode, VadMode::Server);
        let err = resolve_in(&with("push"), &none, &[]).unwrap_err();
        assert_eq!(
            err,
            VoiceConfigError::UnknownVadMode {
                name: "push".to_string()
            }
        );
        assert!(
            err.to_string().contains("server, semantic, manual"),
            "{err}"
        );
    }

    /// `semantic` is a mode of its own, from a file or a session choice, in any case.
    ///
    /// Rejects a parser that lacks the word, which would refuse the mode the issue asks for, and one
    /// that maps it to server detection, which would ignore what the person chose.
    #[test]
    fn semantic_is_a_vad_mode() {
        let with = |word: &str| VoiceSettings {
            vad_mode: Some(word.to_string()),
            ..VoiceSettings::default()
        };
        let none = VoiceSettings::default();
        assert_eq!(
            resolve_in(&with(" Semantic "), &none, &[])
                .unwrap()
                .vad_mode,
            VadMode::Semantic
        );
        assert_eq!(VadMode::parse("semantic"), Some(VadMode::Semantic));
        assert_eq!(VadMode::Semantic.word(), "semantic");
    }

    /// With no source stating them, server detection takes the figures the service documents: 0.5,
    /// 300 ms and 500 ms. A figure in range is kept, from a file or a session choice, and a session
    /// choice beats the file.
    ///
    /// Rejects defaults other than the 0.5, 300 ms and 500 ms the service documents, and a resolver
    /// that ignores a stated figure.
    #[test]
    fn vad_numbers_default_and_a_stated_figure_in_range_is_kept() {
        let none = VoiceSettings::default();
        let config = resolve_in(&none, &none, &[]).unwrap();
        assert_eq!(config.vad_threshold, 0.5);
        assert_eq!(config.vad_prefix_padding_ms, 300);
        assert_eq!(config.vad_silence_ms, 500);

        let file = VoiceSettings {
            vad_threshold: Some("0.8".to_string()),
            vad_prefix_padding_ms: Some("0".to_string()),
            vad_silence_ms: Some("10000".to_string()),
            ..VoiceSettings::default()
        };
        let config = resolve_in(&file, &none, &[]).unwrap();
        assert_eq!(config.vad_threshold, 0.8);
        assert_eq!(config.vad_prefix_padding_ms, 0);
        assert_eq!(config.vad_silence_ms, 10_000);

        let chosen = VoiceSettings {
            vad_threshold: Some("1".to_string()),
            vad_silence_ms: Some("250".to_string()),
            ..VoiceSettings::default()
        };
        let config = resolve_in(&file, &chosen, &[]).unwrap();
        assert_eq!(config.vad_threshold, 1.0);
        assert_eq!(config.vad_prefix_padding_ms, 0);
        assert_eq!(config.vad_silence_ms, 250);
    }

    /// A figure out of range or not a whole number of milliseconds is refused before connecting,
    /// by the key and the figure, and is not replaced by the default.
    ///
    /// Rejects a resolver that clamps or falls back to the default, which would run a session with
    /// a figure the person did not write, and one that accepts a threshold above 1.0 or a negative
    /// or fractional number of milliseconds, which the service would refuse after connecting.
    #[test]
    fn a_vad_number_out_of_range_is_refused_by_key() {
        let none = VoiceSettings::default();
        let refused = |settings: VoiceSettings| resolve_in(&settings, &none, &[]).unwrap_err();
        for threshold in ["1.1", "-0.1", "loud", "NaN"] {
            let err = refused(VoiceSettings {
                vad_threshold: Some(threshold.to_string()),
                ..VoiceSettings::default()
            });
            assert_eq!(
                err,
                VoiceConfigError::InvalidVadSetting {
                    key: "vadThreshold",
                    value: threshold.to_string()
                }
            );
            assert!(err.to_string().contains("0.0 to 1.0"), "{err}");
        }
        for figure in ["-1", "10001", "2.5", "300.0"] {
            let err = refused(VoiceSettings {
                vad_prefix_padding_ms: Some(figure.to_string()),
                ..VoiceSettings::default()
            });
            assert_eq!(
                err,
                VoiceConfigError::InvalidVadSetting {
                    key: "vadPrefixPaddingMs",
                    value: figure.to_string()
                }
            );
            let err = refused(VoiceSettings {
                vad_silence_ms: Some(figure.to_string()),
                ..VoiceSettings::default()
            });
            assert_eq!(
                err,
                VoiceConfigError::InvalidVadSetting {
                    key: "vadSilenceMs",
                    value: figure.to_string()
                }
            );
            assert!(err.to_string().contains("0 to 10000"), "{err}");
        }
    }

    /// The three figures are checked in every detection mode, so an out-of-range one refuses a
    /// `semantic` or `manual` session as it does a `server` one.
    ///
    /// Rejects a resolver that checks the figures only for server detection, which would start a
    /// session in another mode with a figure the person wrote wrongly and the service would never
    /// say so.
    #[test]
    fn a_vad_number_out_of_range_is_refused_in_every_detection_mode() {
        let none = VoiceSettings::default();
        for mode in ["server", "semantic", "manual"] {
            let in_mode = |settings: VoiceSettings| VoiceSettings {
                vad_mode: Some(mode.to_string()),
                ..settings
            };
            let cases = [
                (
                    "vadThreshold",
                    "1.1",
                    VoiceSettings {
                        vad_threshold: Some("1.1".to_string()),
                        ..VoiceSettings::default()
                    },
                ),
                (
                    "vadPrefixPaddingMs",
                    "-1",
                    VoiceSettings {
                        vad_prefix_padding_ms: Some("-1".to_string()),
                        ..VoiceSettings::default()
                    },
                ),
                (
                    "vadSilenceMs",
                    "10001",
                    VoiceSettings {
                        vad_silence_ms: Some("10001".to_string()),
                        ..VoiceSettings::default()
                    },
                ),
            ];
            for (key, value, settings) in cases {
                let err = resolve_in(&in_mode(settings), &none, &[]).unwrap_err();
                assert_eq!(
                    err,
                    VoiceConfigError::InvalidVadSetting {
                        key,
                        value: value.to_string()
                    },
                    "{mode}"
                );
            }
        }
    }

    /// Output modality defaults to audio, a session choice beats the file, and a word that is not
    /// a modality is refused by name with the ones there are.
    ///
    /// Rejects a default of text (a silent assistant nobody asked for) and a misspelling that falls
    /// back to audio and so ignores what the person wrote.
    #[test]
    fn output_modality_defaults_to_audio_and_a_choice_beats_the_file() {
        let none = VoiceSettings::default();
        let modality = |word: &str| VoiceSettings {
            output_modality: Some(word.to_string()),
            ..VoiceSettings::default()
        };
        assert_eq!(
            resolve_in(&none, &none, &[]).unwrap().output_modality,
            OutputModality::Audio
        );
        assert_eq!(
            resolve_in(&modality(" TEXT "), &none, &[])
                .unwrap()
                .output_modality,
            OutputModality::Text
        );
        assert_eq!(
            resolve_in(&modality("text"), &modality("audio"), &[])
                .unwrap()
                .output_modality,
            OutputModality::Audio
        );
        let err = resolve_in(&modality("speech"), &none, &[]).unwrap_err();
        assert_eq!(
            err,
            VoiceConfigError::UnknownOutputModality {
                name: "speech".to_string()
            }
        );
        assert!(err.to_string().contains("audio, text"), "{err}");
    }

    /// With no source stating them, noise reduction is `near_field` and half duplex is off. A
    /// session choice beats the environment-free file, and a word that is not a noise reduction is
    /// refused by name with the ones there are.
    ///
    /// Rejects a default that gates the microphone (which ends interrupting by voice without the
    /// person asking), one that sends no noise reduction, and a misspelling that falls back to a
    /// default and so ignores what the person wrote.
    #[test]
    fn echo_settings_default_to_noise_reduction_on_and_half_duplex_off() {
        let none = VoiceSettings::default();
        let defaults = resolve_in(&none, &none, &[]).unwrap();
        assert_eq!(defaults.noise_reduction, NoiseReduction::NearField);
        assert!(!defaults.half_duplex);

        let file = VoiceSettings {
            noise_reduction: Some("far_field".to_string()),
            half_duplex: Some(true),
            ..VoiceSettings::default()
        };
        let from_file = resolve_in(&file, &none, &[]).unwrap();
        assert_eq!(from_file.noise_reduction, NoiseReduction::FarField);
        assert!(from_file.half_duplex);

        let chosen = VoiceSettings {
            noise_reduction: Some(" OFF ".to_string()),
            half_duplex: Some(false),
            ..VoiceSettings::default()
        };
        let from_choice = resolve_in(&file, &chosen, &[]).unwrap();
        assert_eq!(from_choice.noise_reduction, NoiseReduction::Off);
        assert!(!from_choice.half_duplex);

        let typo = VoiceSettings {
            noise_reduction: Some("near-field".to_string()),
            ..VoiceSettings::default()
        };
        let err = resolve_in(&typo, &none, &[]).unwrap_err();
        assert_eq!(
            err,
            VoiceConfigError::UnknownNoiseReduction {
                name: "near-field".to_string()
            }
        );
        assert!(err.to_string().contains("near_field"), "{err}");
    }

    /// With no source stating them, no device is chosen, so each side uses the system default. A
    /// name in the file reaches the resolved configuration for its own side.
    ///
    /// Rejects a default that names a device, and one that swaps the two sides or drops a name.
    #[test]
    fn device_names_reach_the_configuration_for_their_own_side() {
        let none = VoiceSettings::default();
        let defaults = resolve_in(&none, &none, &[]).unwrap();
        assert_eq!(defaults.input_device, None);
        assert_eq!(defaults.output_device, None);

        let file = VoiceSettings {
            input_device: Some("USB Mic".to_string()),
            output_device: Some("Desk Speakers".to_string()),
            ..VoiceSettings::default()
        };
        let named = resolve_in(&file, &none, &[]).unwrap();
        assert_eq!(named.input_device.as_deref(), Some("USB Mic"));
        assert_eq!(named.output_device.as_deref(), Some("Desk Speakers"));
    }

    #[test]
    fn missing_api_key_is_reported() {
        let config = empty_config();
        let err = resolve_voice_config_with(&config, |_| None).unwrap_err();
        assert_eq!(err, VoiceConfigError::MissingApiKey);
    }

    #[test]
    fn debug_redacts_api_key() {
        let config = empty_config();
        let resolved = resolve_voice_config_with(&config, |name| {
            (name == "OPENAI_API_KEY").then(|| "sk-super-secret".to_string())
        })
        .unwrap();
        let debug = format!("{resolved:?}");
        assert!(!debug.contains("sk-super-secret"));
        assert!(debug.contains("<redacted>"));
    }
}
