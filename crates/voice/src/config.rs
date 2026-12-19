//! Voice-to-voice configuration and credential resolution.

use bravebot_config::provider::Credential;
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
            Self::KeyHostRefused { host, reason } => {
                write!(f, "refusing to send an API key to {host}: {reason}")
            }
        }
    }
}

impl std::error::Error for VoiceConfigError {}

/// Resolve voice configuration from `Config` and environment variables.
///
/// Checks `BRAVEBOT_VOICE_ENDPOINT`, `BRAVEBOT_VOICE_MODEL`, and `BRAVEBOT_VOICE_NAME` overrides,
/// and resolves the API key from the configured `openai` provider block (env, stored gateway key,
/// key file, or inline apiKey) before falling back to `OPENAI_API_KEY`. A key is only returned for
/// an endpoint on the host it belongs to, so `BRAVEBOT_VOICE_ENDPOINT` cannot send either key to
/// another host.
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

    let api_key = resolve_openai_key(config, &lookup, &endpoint)?;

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
