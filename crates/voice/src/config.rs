//! Voice-to-voice configuration and credential resolution.

use bravebot_config::provider::Credential;
use bravebot_config::{Config, Secret};
use std::fmt;

/// Default OpenAI Realtime WebSocket endpoint.
pub const DEFAULT_OPENAI_REALTIME_ENDPOINT: &str = "wss://api.openai.com/v1/realtime";

/// Default OpenAI Realtime model.
pub const DEFAULT_OPENAI_REALTIME_MODEL: &str = "gpt-realtime";

/// Default OpenAI Realtime voice name.
pub const DEFAULT_OPENAI_VOICE: &str = "alloy";

/// Default OpenAI input audio transcription model.
pub const DEFAULT_TRANSCRIPTION_MODEL: &str = "gpt-4o-mini-transcribe";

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
then concisely summarize the result aloud when it finishes.";

/// Which voice-to-voice backend protocol to speak.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceProviderKind {
    OpenAiRealtime,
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
}

impl fmt::Debug for VoiceConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VoiceConfig")
            .field("provider", &self.provider)
            .field("endpoint", &self.endpoint)
            .field("model", &self.model)
            .field("voice", &self.voice)
            .field("transcription_model", &self.transcription_model)
            .field("api_key", &"<redacted>")
            .finish()
    }
}

/// Error resolving voice configuration or credentials.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoiceConfigError {
    MissingApiKey,
}

impl fmt::Display for VoiceConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingApiKey => f.write_str(
                "no OpenAI API key found for voice mode (set OPENAI_API_KEY or configure the openai provider)",
            ),
        }
    }
}

impl std::error::Error for VoiceConfigError {}

/// Resolve voice configuration from `Config` and environment variables.
///
/// Checks `BRAVEBOT_VOICE_ENDPOINT`, `BRAVEBOT_VOICE_MODEL`, and `BRAVEBOT_VOICE_NAME` overrides,
/// and resolves the API key from the configured `openai` provider block (env, stored gateway key,
/// key file, or inline apiKey) before falling back to `OPENAI_API_KEY`.
pub fn resolve_voice_config(config: &Config) -> Result<VoiceConfig, VoiceConfigError> {
    resolve_voice_config_with(config, |name| std::env::var(name).ok())
}

/// Testable version of [`resolve_voice_config`] taking an explicit environment lookup.
pub fn resolve_voice_config_with(
    config: &Config,
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<VoiceConfig, VoiceConfigError> {
    let endpoint = lookup("BRAVEBOT_VOICE_ENDPOINT")
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_OPENAI_REALTIME_ENDPOINT.to_string());
    let model = lookup("BRAVEBOT_VOICE_MODEL")
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_OPENAI_REALTIME_MODEL.to_string());
    let voice = lookup("BRAVEBOT_VOICE_NAME")
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_OPENAI_VOICE.to_string());

    let api_key = resolve_openai_key(config, &lookup).ok_or(VoiceConfigError::MissingApiKey)?;

    Ok(VoiceConfig {
        provider: VoiceProviderKind::OpenAiRealtime,
        endpoint,
        model,
        voice,
        transcription_model: DEFAULT_TRANSCRIPTION_MODEL.to_string(),
        api_key,
        instructions: DEFAULT_VOICE_INSTRUCTIONS.to_string(),
    })
}

fn resolve_openai_key(config: &Config, lookup: &impl Fn(&str) -> Option<String>) -> Option<Secret> {
    if let Some(route) = config.provider_for("openai/gpt-realtime")
        && let Credential::Token(secret) = route.provider.credential(lookup)
        && !secret.is_empty()
    {
        return Some(secret);
    }
    lookup("OPENAI_API_KEY")
        .filter(|v| !v.trim().is_empty())
        .map(Secret::new)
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
    fn resolves_from_env_and_applies_overrides() {
        let config = empty_config();
        let resolved = resolve_voice_config_with(&config, |name| match name {
            "OPENAI_API_KEY" => Some("sk-test-123".to_string()),
            "BRAVEBOT_VOICE_MODEL" => Some("gpt-realtime-mini".to_string()),
            "BRAVEBOT_VOICE_NAME" => Some("verse".to_string()),
            "BRAVEBOT_VOICE_ENDPOINT" => Some("ws://127.0.0.1:9999/realtime".to_string()),
            _ => None,
        })
        .unwrap();

        assert_eq!(resolved.provider, VoiceProviderKind::OpenAiRealtime);
        assert_eq!(resolved.model, "gpt-realtime-mini");
        assert_eq!(resolved.voice, "verse");
        assert_eq!(resolved.endpoint, "ws://127.0.0.1:9999/realtime");
        assert_eq!(resolved.api_key.expose(), "sk-test-123");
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
