//! Choosing an audio device by the name a person gave in `voice.inputDevice` and
//! `voice.outputDevice`.
//!
//! The backends list their devices and open the one this module picks, or open the system default
//! where no name was given. The functions here take names and own no device, so a test on any host
//! runs them.

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux", test))]
use crate::audio::AudioError;

/// Which side of the audio path a device name is for.
#[cfg(any(target_os = "macos", target_os = "windows", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Direction {
    Input,
    Output,
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
impl Direction {
    /// The word the messages use for the device.
    const fn noun(self) -> &'static str {
        match self {
            Self::Input => "microphone",
            Self::Output => "speaker",
        }
    }
}

/// The text two names are compared as: without the spaces at the ends and without regard to case.
#[cfg(any(target_os = "macos", target_os = "windows", test))]
fn fold(name: &str) -> String {
    name.trim().to_lowercase()
}

/// The position in `names` of the device `wanted` names.
///
/// A name equal to `wanted` without regard to case wins. Otherwise the one device whose name holds
/// `wanted` is taken, so `USB` finds `USB Audio Device` where nothing else has `usb` in its name.
/// A name that fits several devices is refused, and so is one that fits none, and the message lists
/// the devices the machine has so the person can copy one. The system default is never taken for a
/// name that is not found, since the person asked for another device.
#[cfg(any(target_os = "macos", target_os = "windows", test))]
pub(crate) fn select(
    direction: Direction,
    wanted: &str,
    names: &[String],
) -> Result<usize, AudioError> {
    let key = fold(wanted);
    let positions = |fits: &dyn Fn(&str) -> bool| -> Vec<usize> {
        names
            .iter()
            .enumerate()
            .filter(|(_, name)| fits(&fold(name)))
            .map(|(position, _)| position)
            .collect()
    };
    if key.is_empty() {
        return Err(not_found(direction, wanted, names));
    }
    let exact = positions(&|name| name == key);
    match exact.as_slice() {
        [one] => return Ok(*one),
        [] => {}
        several => return Err(ambiguous(direction, wanted, names, several)),
    }
    let partial = positions(&|name| name.contains(&key));
    match partial.as_slice() {
        [one] => Ok(*one),
        [] => Err(not_found(direction, wanted, names)),
        several => Err(ambiguous(direction, wanted, names, several)),
    }
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
fn not_found(direction: Direction, wanted: &str, names: &[String]) -> AudioError {
    let available = if names.is_empty() {
        "none found".to_string()
    } else {
        format!("available: {}", names.join(", "))
    };
    AudioError::ChosenDevice(format!(
        "no {} is named `{wanted}` ({available})",
        direction.noun()
    ))
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
fn ambiguous(direction: Direction, wanted: &str, names: &[String], fits: &[usize]) -> AudioError {
    let fitting: Vec<&str> = fits.iter().map(|&at| names[at].as_str()).collect();
    AudioError::ChosenDevice(format!(
        "`{wanted}` fits more than one {}: {}. Give the whole name of one",
        direction.noun(),
        fitting.join(", ")
    ))
}

/// The ALSA PCM name to open for a device a person chose, or `default` where none was chosen.
///
/// ALSA names a PCM with the strings `aplay -L` lists (`pulse`, `plughw:CARD=Device,DEV=0`), and
/// `snd_pcm_open` finds it or fails, so the name is passed on as the person wrote it. Only a name
/// that cannot be passed to C, which has a NUL in it, is refused here.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn alsa_pcm_name(chosen: Option<&str>) -> Result<std::ffi::CString, AudioError> {
    let name = chosen.map_or("default", str::trim);
    std::ffi::CString::new(name).map_err(|_| {
        AudioError::ChosenDevice("a device name cannot hold a NUL character".to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine() -> Vec<String> {
        [
            "MacBook Pro Microphone",
            "USB Audio Device",
            "Studio Display Microphone",
        ]
        .map(String::from)
        .to_vec()
    }

    fn message(result: Result<usize, AudioError>) -> String {
        match result {
            Err(AudioError::ChosenDevice(message)) => message,
            other => unreachable!("expected a refusal of the name, got {other:?}"),
        }
    }

    /// A whole name finds its device whatever the case and the spaces around it.
    ///
    /// Rejects: a comparison that is case sensitive, one that does not trim, and one that returns
    /// the first device whatever was named.
    #[test]
    fn a_whole_name_finds_its_device_in_any_case() {
        let names = machine();
        assert_eq!(select(Direction::Input, "usb audio device", &names), Ok(1));
        assert_eq!(
            select(Direction::Input, "  STUDIO DISPLAY MICROPHONE ", &names),
            Ok(2)
        );
        assert_eq!(
            select(Direction::Input, "MacBook Pro Microphone", &names),
            Ok(0)
        );
    }

    /// Part of a name finds the one device that has it, and an exact name is preferred to a longer
    /// name that holds it.
    ///
    /// Rejects: a matcher that wants a whole name only, and one that takes the first device whose
    /// name holds the text where an exact name exists.
    #[test]
    fn part_of_a_name_finds_the_one_device_that_has_it() {
        let names = machine();
        assert_eq!(select(Direction::Input, "usb", &names), Ok(1));
        let nested = ["Mic", "Mic Array"].map(String::from).to_vec();
        assert_eq!(select(Direction::Input, "mic array", &nested), Ok(1));
        assert_eq!(select(Direction::Input, "mic", &nested), Ok(0));
    }

    /// A name that fits several devices is refused and the message lists the ones it fits, so the
    /// person names one in full. Two devices with the same name are refused the same way.
    ///
    /// Rejects: a matcher that takes the first fitting device, which opens a microphone the person
    /// did not mean.
    #[test]
    fn a_name_that_fits_several_devices_is_refused_with_the_ones_it_fits() {
        let said = message(select(Direction::Input, "microphone", &machine()));
        assert!(said.contains("MacBook Pro Microphone"), "{said}");
        assert!(said.contains("Studio Display Microphone"), "{said}");
        assert!(!said.contains("USB Audio Device"), "{said}");
        assert!(said.contains("microphone"), "{said}");
        let twins = ["Headset", "Headset"].map(String::from).to_vec();
        let said = message(select(Direction::Output, "headset", &twins));
        assert!(said.contains("more than one speaker"), "{said}");
    }

    /// A name that fits no device is refused, the message says which side it was for and lists the
    /// devices there are, and a blank name finds nothing, so the default is never taken for a
    /// device that was asked for by name.
    ///
    /// Rejects: a matcher that falls back to the first device or to the default, a blank name that
    /// fits every device, and a message that does not tell the person what to type instead.
    #[test]
    fn a_name_that_fits_no_device_is_refused_and_does_not_fall_back() {
        let said = message(select(Direction::Output, "Bose", &machine()));
        assert!(said.contains("no speaker is named `Bose`"), "{said}");
        assert!(said.contains("USB Audio Device"), "{said}");
        let none = message(select(Direction::Input, "anything", &[]));
        assert!(none.contains("none found"), "{none}");
        assert!(select(Direction::Input, "  ", &machine()).is_err());
    }

    /// The refusal names the device setting's failure and not a missing default device, so the
    /// message does not send the person to look for hardware.
    #[test]
    fn a_refused_name_is_not_described_as_a_missing_default_device() {
        let said = AudioError::ChosenDevice("no speaker is named `x`".to_string()).to_string();
        assert!(said.contains("no speaker is named `x`"), "{said}");
        assert!(!said.contains("no default"), "{said}");
        assert!(said.contains("voice settings"), "{said}");
    }

    /// No name is the system default PCM, a name is passed as written but for its edges, and a NUL
    /// is refused instead of ending the name early.
    ///
    /// Rejects: a default of something other than `default`, a name cut at a NUL (which opens a
    /// device the person did not name), and a name that keeps its edge spaces.
    #[test]
    fn an_alsa_name_is_the_default_unless_one_is_given() {
        assert_eq!(alsa_pcm_name(None).unwrap().to_str(), Ok("default"));
        assert_eq!(
            alsa_pcm_name(Some(" plughw:CARD=Device,DEV=0 "))
                .unwrap()
                .to_str(),
            Ok("plughw:CARD=Device,DEV=0")
        );
        assert!(matches!(
            alsa_pcm_name(Some("pulse\0hw:0")),
            Err(AudioError::ChosenDevice(_))
        ));
    }
}
