//! What the README and the install page tell a person to run to install the CLI from the apt and
//! dnf repositories.
//!
//! [RELEASE-22] is the clause. The repositories are generated, signed and uploaded by the publish
//! job, which this tree does not contain, so the text is what is held here: the two files name the
//! served locations and the release key, and neither turns a check off. Whether `apt` and `dnf`
//! accept the served repositories is not checked here.
//!
//! [RELEASE-22]: ../../../docs/specs/releases.md

#![expect(clippy::expect_used, reason = "a test fails by panicking")]

use std::path::Path;

fn read(file: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::read_to_string(root.join(file)).expect("read file")
}

/// The README and the install page give a client the served repositories, the release key and the
/// served files that carry the client's settings, and neither turns a check off. The install page
/// also gives the commands that install and remove the package.
///
/// The regression it rejects: an instruction that works by trusting the repository unchecked
/// (`trusted=yes`, `gpgcheck=0`, `repo_gpgcheck=0`, `--nogpgcheck`, `sslverify=0`), which installs
/// fine and leaves a client believing anything the host serves, or one that names a host the
/// repositories are not published at.
#[test]
fn the_install_instructions_name_the_served_repositories() {
    for file in ["README.md", "docs/website/docs/install.md"] {
        let text = read(file);
        for needed in [
            "https://bravebot-apt-release.s3.brave.com",
            "https://bravebot-rpm-release.s3.brave.com",
            "13F28F0405C49B0B232DBA1BC1E827646A2DE416",
            "bravebot-archive-keyring.gpg",
            "https://bravebot-apt-release.s3.brave.com/bravebot.sources",
            "https://bravebot-rpm-release.s3.brave.com/bravebot.repo",
        ] {
            assert!(text.contains(needed), "{file} lacks {needed}");
        }
        for refused in [
            "trusted=yes",
            "repo_gpgcheck=0",
            "--nogpgcheck",
            "sslverify=0",
            "allow-insecure",
            "gpgcheck=0",
            "brave-browser-downloads.s3.brave.com/bravebot",
        ] {
            assert!(!text.contains(refused), "{file} says {refused}");
        }
    }

    let page = read("docs/website/docs/install.md");
    for needed in [
        "Debian 12 and 13",
        "Ubuntu 22.04, 24.04 and 26.04",
        "and Fedora 44",
        "amd64 and arm64 (x86_64 and aarch64 for dnf)",
        "apt install curl gpg ca-certificates",
        "sudo apt install bravebot",
        "sudo dnf install bravebot",
        "sudo dnf makecache",
        "sudo apt remove bravebot",
        "sudo dnf remove bravebot",
    ] {
        assert!(page.contains(needed), "the install page lacks {needed}");
    }
    assert_eq!(
        page.matches("bravebot --version").count(),
        2,
        "the apt and the dnf steps each end with `bravebot --version`"
    );
    assert!(
        !page.contains("a Fedora release that still receives"),
        "the install page names a Fedora release by number"
    );
}

/// The install page, the release process and the clause name the same Fedora release, and the
/// container check reads the page.
///
/// The regression it rejects: the page moving to another Fedora release while `releasing.md` or
/// RELEASE-22 keeps the old one, which leaves the docs naming a release the page does not, or the
/// script naming a release of its own so that it checks one the page does not list.
#[test]
fn the_fedora_release_is_the_same_on_the_page_the_process_and_the_clause() {
    let page = read("docs/website/docs/install.md");
    let release = page
        .split("Fedora ")
        .skip(1)
        .map(|rest| {
            rest.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
        })
        .find(|digits| !digits.is_empty())
        .expect("the install page names a Fedora release by number");
    for file in ["docs/development/releasing.md", "docs/specs/releases.md"] {
        let text = read(file);
        assert!(
            text.contains(&format!("Fedora {release}")),
            "{file} does not name Fedora {release}"
        );
    }
    let releasing = read("docs/development/releasing.md");
    assert!(
        releasing.contains(&format!("`fedora:{release}`")),
        "releasing.md does not name the image fedora:{release}"
    );
    let script = read("contrib/linux-install-check.sh");
    assert!(
        script.contains("docs/website/docs/install.md")
            && !script.contains(&format!("fedora:{release}")),
        "the install check takes its Fedora release from the page and does not repeat it"
    );
}

/// The install check stays a manual check: no `check-*` target and no workflow runs it, and the
/// pages that say no run was made name it as not run.
///
/// The regression it rejects: the script wired into a check target or a workflow, where a host with
/// no container runtime or network fails every pull request, or a page that says the install was
/// run on each release while the script has never been run.
#[test]
fn the_install_check_is_manual_and_the_pages_say_it_has_not_been_run() {
    let makefile = read("Makefile");
    let target = makefile
        .lines()
        .position(|line| line == "linux-install-check:")
        .expect("the Makefile has a linux-install-check target");
    assert!(
        makefile
            .lines()
            .nth(target + 1)
            .is_some_and(|line| line.contains("contrib/linux-install-check.sh")),
        "linux-install-check runs the script"
    );
    for line in makefile.lines().filter(|line| line.starts_with("check")) {
        assert!(
            !line.contains("linux-install-check"),
            "a check target depends on the install check: {line}"
        );
    }
    assert!(
        makefile.contains("make linux-install-check"),
        "make help lists linux-install-check"
    );

    let workflows = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.github/workflows");
    for entry in std::fs::read_dir(workflows).expect("read the workflows") {
        let path = entry.expect("a workflow").path();
        let text = std::fs::read_to_string(&path).expect("read a workflow");
        assert!(
            !text.contains("linux-install-check"),
            "{} runs the install check",
            path.display()
        );
    }

    for file in [
        "docs/website/docs/install.md",
        "docs/development/releasing.md",
        "docs/specs/releases.md",
    ] {
        let text = read(file);
        assert!(
            text.contains("linux-install-check"),
            "{file} does not name the install check"
        );
    }
    assert!(
        read("docs/development/releasing.md").contains("has not been run either"),
        "releasing.md says the install check has not been run"
    );
    assert!(
        read("docs/specs/releases.md").contains("and has not been run"),
        "RELEASE-22 says the install check has not been run"
    );
    assert!(
        read("docs/website/docs/install.md").contains("It has not been run."),
        "the install page says the install check has not been run"
    );
}
