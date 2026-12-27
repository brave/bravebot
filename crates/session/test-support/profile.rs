//! Private profiles for tests that use the on-disk session store.

use std::path::PathBuf;

const CHILD_TEST: &str = "BRAVEBOT_SESSION_TEST";

/// Run each test in its own process so profile variables never affect parallel tests.
/// The parent owns cleanup, including when a child test panics.
pub fn in_isolated_profile() -> bool {
    let thread = std::thread::current();
    let name = thread.name().expect("a named test thread");
    if std::env::var(CHILD_TEST).as_deref() == Ok(name) {
        return true;
    }

    let profiles = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("target/test-scratch/session-profiles");
    std::fs::create_dir_all(&profiles).unwrap();
    let profile = tempfile::Builder::new()
        .prefix("test-")
        .tempdir_in(profiles)
        .unwrap();
    #[allow(
        clippy::disallowed_methods,
        reason = "a test runs its own executable again, `std::env::current_exe()`"
    )]
    // Test-only re-execution stays at the same privileges and makes no trust decision.
    // nosemgrep: rust.lang.security.current-exe.current-exe
    let mut child = std::process::Command::new(std::env::current_exe().unwrap());
    child.args(["--exact", name, "--nocapture"]);
    child.env(CHILD_TEST, name);
    for variable in bravebot_agent::home::PROFILE_VARIABLES {
        child.env(variable, profile.path());
    }
    // It answers before the profile variables, so one in the parent's environment would put the
    // child's state in the person's own directory.
    child.env_remove(bravebot_agent::home::STATE_VARIABLE);
    // A build made with Brave's credentials (`.envrc` sets them) serves Brave's backend, and its
    // roster asks Brave's model listing when the signing key, the key id and the endpoint are all
    // held, so a test's models would depend on the person's configuration and the network. A
    // build made under direnv bakes the values in, and a blank or absent variable falls back to
    // them, so removing a variable does not reach. A non-blank endpoint outranks the baked one, so
    // it names a loopback port nothing listens on: the listing is refused at once and fails the
    // same way on every machine. A test that needs these sets them on its own child.
    child.env_remove(bravebot_config::env_var::SIGNING_KEY);
    child.env_remove(bravebot_config::env_var::KEY_ID);
    child.env(
        bravebot_config::env_var::ENDPOINT,
        format!("http://127.0.0.1:{}", unused_port()),
    );
    let output = child.output().expect("run isolated session test");
    profile.close().expect("remove isolated session profile");
    assert!(
        output.status.success(),
        "isolated test {name} failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    false
}

/// A loopback port nothing listens on, so a request to it is refused at once.
fn unused_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Projects share the child's profile lifetime, including cleanup after a panic.
pub fn project(name: &str) -> PathBuf {
    assert!(
        std::env::var_os(CHILD_TEST).is_some(),
        "project({name:?}) outside in_isolated_profile would be in the person's home"
    );
    bravebot_agent::home::profile()
        .unwrap()
        .join("projects")
        .join(name)
}
