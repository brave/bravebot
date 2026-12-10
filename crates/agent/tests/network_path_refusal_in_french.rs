//! The refusal of a network or device path in a French catalog, in a process of its own because the
//! locale is chosen once per process (LOCALE-7).

use bravebot_agent::WorkspaceError;
use bravebot_i18n::t;

/// The terminal puts the refusal of a directory name inside its own message, so a French terminal
/// reads one French sentence and the reason holds no English of its own. The planner and an editor
/// are told the same refusal in fixed English whatever the catalog is, since a locale must not change
/// what a tool answers.
///
/// The failure this rejects: English prose around the translated reason, which gives a French
/// terminal a mixed-language error, and a locale reaching `describe`, which changes a tool's
/// answer.
#[test]
fn a_network_path_refusal_is_one_french_sentence_on_the_terminal_and_fixed_english_to_a_tool() {
    bravebot_i18n::init(bravebot_i18n::resolve("fr"));
    let refusal = WorkspaceError::NetworkPath {
        path: r"\\host\share".to_string(),
    };

    let said = t!(
        session_directory_not_added,
        directory = r"\\host\share",
        problem = refusal.for_a_person()
    )
    .to_string();
    assert_eq!(
        said,
        r"impossible d'ajouter \\host\share : est un chemin réseau ou de périphérique, qui n'est pas ouvert"
    );
    assert!(!said.contains("not usable"), "{said}");

    let told = refusal.describe("ref:1");
    assert_eq!(
        told,
        "'ref:1' is not usable: is a network or device path, which is not opened"
    );
}
