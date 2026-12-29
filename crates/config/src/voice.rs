//! The `voice` settings block: which realtime provider, endpoint, model and voice a live voice
//! session uses.
//!
//! The endpoint decides where a credential is sent and the model is sent the microphone audio, so
//! the block is read from the person's own file and the file `--settings` names, and never from a
//! checkout's (BACKEND-24). A value here is a word, a boolean or a number and nothing else: this
//! crate only reads it, and the voice crate checks it against what it can speak before any
//! connection is made. The three `vad` figures are read from a JSON number only and kept as the
//! parsed number's text form (`0.80` is kept as `0.8`, `3e2` as `300.0`), and the rest from a
//! non-blank string or a boolean.

use crate::settings::{flag, word};

/// The number under `key` in `block`, as the text form of the parsed number, or `None` where the
/// key is absent or holds anything that is not a JSON number: a string, a boolean, `null`, an
/// array.
///
/// The text form is not the file's spelling: `0.80` becomes `0.8` and `3e2` becomes `300.0`. The
/// text is kept, not a float, so the type stays comparable and the voice crate reads the figure
/// and checks its range before any connection is made. A refusal of a figure quotes this text
/// form.
fn number(block: &serde_json::Map<String, serde_json::Value>, key: &str) -> Option<String> {
    match block.get(key) {
        Some(serde_json::Value::Number(figure)) => Some(figure.to_string()),
        _ => None,
    }
}

/// The key that holds the block.
///
/// Named as a constant because the table of keys a checkout may not name, the list of keys this
/// build reads and the per-name merge of the layers all spell it here.
pub(crate) const BLOCK: &str = "voice";

/// The keys of the block this build reads.
pub(crate) const READ: &[&str] = &[
    "provider",
    "endpoint",
    "model",
    "voice",
    "noiseReduction",
    "halfDuplex",
    "vadMode",
    "vadThreshold",
    "vadPrefixPaddingMs",
    "vadSilenceMs",
    "outputModality",
    "inputDevice",
    "outputDevice",
];

/// What the `voice` block said, a field for each key that said a non-blank string, a boolean
/// (`halfDuplex`) or a JSON number (`vadThreshold`, `vadPrefixPaddingMs`, `vadSilenceMs`).
///
/// `None` is a key the files did not state, so the environment or the built-in value answers.
/// Every field is a word as the file spelled it but for its edges, or a figure as the parsed
/// number's text form. The type also holds the choices a person makes during a session, which rank
/// above the files and the environment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VoiceSettings {
    /// The realtime protocol to speak, by the name the voice crate gives it.
    pub provider: Option<String>,
    /// The WebSocket address of the realtime service.
    pub endpoint: Option<String>,
    /// The model the realtime service runs.
    pub model: Option<String>,
    /// The voice the model speaks with.
    pub voice: Option<String>,
    /// The noise reduction the service applies to the microphone audio: `near_field`, `far_field`
    /// or `off`. The voice crate checks the word.
    pub noise_reduction: Option<String>,
    /// Whether the microphone is withheld from the service while the assistant speaks. Off where
    /// no source states it, because it also stops the person interrupting the assistant by voice.
    pub half_duplex: Option<bool>,
    /// How the end of a spoken turn is found: `server` (the service detects speech), `semantic`
    /// (the service judges whether the person has finished) or `manual` (push to talk, with server
    /// detection off). The voice crate checks the word.
    pub vad_mode: Option<String>,
    /// The speech threshold of server detection, as the parsed number's text form. The voice
    /// crate checks the range and a refusal quotes that form.
    pub vad_threshold: Option<String>,
    /// The audio kept from before speech starts, in milliseconds, as the parsed number's text
    /// form. The voice crate checks that it is a whole number in range and a refusal quotes that
    /// form.
    pub vad_prefix_padding_ms: Option<String>,
    /// The silence that ends a turn under server detection, in milliseconds, as the parsed
    /// number's text form. The voice crate checks that it is a whole number in range and a refusal
    /// quotes that form.
    pub vad_silence_ms: Option<String>,
    /// What the model answers with: `audio` or `text`. The voice crate checks the word.
    pub output_modality: Option<String>,
    /// The microphone to open, as the person names it. Unstated means the system default. The voice
    /// crate matches the name against the devices of the machine.
    pub input_device: Option<String>,
    /// The speaker to open, as the person names it. Unstated means the system default.
    pub output_device: Option<String>,
}

impl VoiceSettings {
    /// What the `voice` block in `root` states, and nothing where it is absent or is not an object.
    pub(crate) fn from_root(root: &serde_json::Map<String, serde_json::Value>) -> Self {
        let Some(serde_json::Value::Object(block)) = root.get(BLOCK) else {
            return Self::default();
        };
        Self {
            provider: word(block, "provider"),
            endpoint: word(block, "endpoint"),
            model: word(block, "model"),
            voice: word(block, "voice"),
            noise_reduction: word(block, "noiseReduction"),
            half_duplex: flag(block, "halfDuplex"),
            vad_mode: word(block, "vadMode"),
            vad_threshold: number(block, "vadThreshold"),
            vad_prefix_padding_ms: number(block, "vadPrefixPaddingMs"),
            vad_silence_ms: number(block, "vadSilenceMs"),
            output_modality: word(block, "outputModality"),
            input_device: word(block, "inputDevice"),
            output_device: word(block, "outputDevice"),
        }
    }

    /// Whether no key is stated.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The keys that are stated, spelled `voice.<name>`.
    pub(crate) fn names(&self) -> std::vec::IntoIter<&'static str> {
        [
            (self.provider.is_some(), "voice.provider"),
            (self.endpoint.is_some(), "voice.endpoint"),
            (self.model.is_some(), "voice.model"),
            (self.voice.is_some(), "voice.voice"),
            (self.noise_reduction.is_some(), "voice.noiseReduction"),
            (self.half_duplex.is_some(), "voice.halfDuplex"),
            (self.vad_mode.is_some(), "voice.vadMode"),
            (self.vad_threshold.is_some(), "voice.vadThreshold"),
            (
                self.vad_prefix_padding_ms.is_some(),
                "voice.vadPrefixPaddingMs",
            ),
            (self.vad_silence_ms.is_some(), "voice.vadSilenceMs"),
            (self.output_modality.is_some(), "voice.outputModality"),
            (self.input_device.is_some(), "voice.inputDevice"),
            (self.output_device.is_some(), "voice.outputDevice"),
        ]
        .into_iter()
        .filter_map(|(stated, key)| stated.then_some(key))
        .collect::<Vec<_>>()
        .into_iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> VoiceSettings {
        let root: serde_json::Value = serde_json::from_str(text).unwrap();
        VoiceSettings::from_root(root.as_object().unwrap())
    }

    /// A key is stated only by a non-blank string. A number, a boolean, `null`, a blank string and
    /// a block that is not an object state nothing, so none of them is read as a choice of nothing.
    #[test]
    fn only_a_non_blank_string_states_a_key() {
        let stated = read(
            r#"{"voice": {"provider": " openai-realtime ", "endpoint": "wss://gw.example/v1/realtime", "model": "m", "voice": "marin"}}"#,
        );
        assert_eq!(stated.provider.as_deref(), Some("openai-realtime"));
        assert_eq!(
            stated.endpoint.as_deref(),
            Some("wss://gw.example/v1/realtime")
        );
        assert_eq!(stated.model.as_deref(), Some("m"));
        assert_eq!(stated.voice.as_deref(), Some("marin"));
        assert_eq!(stated.names().count(), 4);

        for text in [
            r#"{"voice": {"model": 7, "voice": true, "endpoint": null, "provider": "  "}}"#,
            r#"{"voice": "marin"}"#,
            r#"{"voice": ["marin"]}"#,
            r#"{}"#,
        ] {
            let nothing = read(text);
            assert!(nothing.is_empty(), "{text}: {nothing:?}");
            assert_eq!(nothing.names().count(), 0, "{text}");
        }
    }

    /// `noiseReduction` is a word and `halfDuplex` is a boolean, and nothing else states them: the
    /// string `"true"` and the number 1 are no choice of half duplex.
    ///
    /// Rejects a reader that coerces text or a number to a boolean, which would turn gating on
    /// (and voice interruption off) for a value the person did not write as a boolean.
    #[test]
    fn the_echo_keys_are_read_as_a_word_and_a_real_boolean() {
        let stated = read(r#"{"voice": {"noiseReduction": " far_field ", "halfDuplex": true}}"#);
        assert_eq!(stated.noise_reduction.as_deref(), Some("far_field"));
        assert_eq!(stated.half_duplex, Some(true));
        assert_eq!(
            stated.names().collect::<Vec<_>>(),
            ["voice.noiseReduction", "voice.halfDuplex"]
        );
        assert_eq!(
            read(r#"{"voice": {"halfDuplex": false}}"#).half_duplex,
            Some(false)
        );

        let nothing = read(r#"{"voice": {"noiseReduction": 3, "halfDuplex": "true"}}"#);
        assert!(nothing.is_empty(), "{nothing:?}");
        assert!(read(r#"{"voice": {"halfDuplex": 1}}"#).is_empty());
    }

    /// `vadMode` is a word; a number or a boolean states nothing.
    #[test]
    fn vad_mode_is_read_as_a_non_blank_word() {
        let stated = read(r#"{"voice": {"vadMode": " manual "}}"#);
        assert_eq!(stated.vad_mode.as_deref(), Some("manual"));
        assert_eq!(stated.names().collect::<Vec<_>>(), ["voice.vadMode"]);
        assert!(read(r#"{"voice": {"vadMode": true}}"#).is_empty());
        assert!(read(r#"{"voice": {"vadMode": " "}}"#).is_empty());
    }

    /// The three server detection numbers are read from a JSON number only. A string, a boolean,
    /// `null` and an array state nothing, so `"0.8"` is no threshold.
    ///
    /// Rejects a reader that coerces a string to a number, which would accept a value the person
    /// wrote as text, and one that drops the key, which would lose a stated figure.
    #[test]
    fn the_vad_number_keys_are_read_from_a_json_number_only() {
        let stated = read(
            r#"{"voice": {"vadThreshold": 0.8, "vadPrefixPaddingMs": 200, "vadSilenceMs": 900}}"#,
        );
        assert_eq!(stated.vad_threshold.as_deref(), Some("0.8"));
        assert_eq!(stated.vad_prefix_padding_ms.as_deref(), Some("200"));
        assert_eq!(stated.vad_silence_ms.as_deref(), Some("900"));
        assert_eq!(
            stated.names().collect::<Vec<_>>(),
            [
                "voice.vadThreshold",
                "voice.vadPrefixPaddingMs",
                "voice.vadSilenceMs"
            ]
        );

        for text in [
            r#"{"voice": {"vadThreshold": "0.8", "vadPrefixPaddingMs": "200", "vadSilenceMs": "900"}}"#,
            r#"{"voice": {"vadThreshold": true, "vadPrefixPaddingMs": null, "vadSilenceMs": [500]}}"#,
        ] {
            let nothing = read(text);
            assert!(nothing.is_empty(), "{text}: {nothing:?}");
        }
    }

    /// `outputModality` is a word: a string states it and a boolean states nothing.
    #[test]
    fn the_output_modality_key_is_read_as_a_word() {
        let stated = read(r#"{"voice": {"outputModality": " text "}}"#);
        assert_eq!(stated.output_modality.as_deref(), Some("text"));
        assert_eq!(stated.names().collect::<Vec<_>>(), ["voice.outputModality"]);
        assert!(read(r#"{"voice": {"outputModality": true}}"#).is_empty());
    }

    /// `inputDevice` and `outputDevice` are names, so a blank string, a number or a boolean states
    /// no device and the system default stays in use.
    ///
    /// Rejects a reader that turns a blank or non-string value into a device name, which would make
    /// voice look for a device nobody named and end on a machine whose default works.
    #[test]
    fn the_device_keys_are_read_as_non_blank_names() {
        let stated = read(
            r#"{"voice": {"inputDevice": " USB Microphone ", "outputDevice": "Studio Display Speakers"}}"#,
        );
        assert_eq!(stated.input_device.as_deref(), Some("USB Microphone"));
        assert_eq!(
            stated.output_device.as_deref(),
            Some("Studio Display Speakers")
        );
        assert_eq!(
            stated.names().collect::<Vec<_>>(),
            ["voice.inputDevice", "voice.outputDevice"]
        );
        for text in [
            r#"{"voice": {"inputDevice": "  ", "outputDevice": ""}}"#,
            r#"{"voice": {"inputDevice": 2, "outputDevice": true}}"#,
        ] {
            let nothing = read(text);
            assert!(nothing.is_empty(), "{text}: {nothing:?}");
        }
    }
}
