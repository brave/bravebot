//! An incognito session adds no remembered line, no granted rule and no credential finding to
//! `~/.bravebot`, and still honours the ones already there.
//!
//! Two halves of INCOG-5 over three records. What the mode promises is about what survives a
//! session, so what this one produces does not reach any of them, while what somebody left in an
//! earlier one is still read: a private session still reads the model and the theme, and these are
//! the same kind of read.
//!
//! # Why a binary of its own
//!
//! Engaging is a one-way door for the life of a process, which is the property that makes it
//! trustworthy and also the reason these cannot share a binary with the tests that assert the
//! ordinary behaviour. An integration test is its own process, so this file engages once and no
//! other test in the workspace is affected.

#[allow(
    dead_code,
    reason = "repository.rs is shared by several test binaries, and incognito uses only commit_files"
)]
mod repository;

#[allow(
    dead_code,
    reason = "turns.rs is shared by several test binaries, and incognito uses only run_cancellable"
)]
#[path = "../test-support/turns.rs"]
mod turns;

#[path = "../test-support/mock_model.rs"]
mod mock_model;

use bravebot_agent::remembered::Store;
use bravebot_core::command::{Plan, Step, Steps};
use bravebot_core::remembered::RememberedLine;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};

/// A scratch state directory that removes itself.
struct Scratch {
    home: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let home = std::env::temp_dir().join(format!(
            "bravebot-agent-incognito-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("create scratch");
        bravebot_core::incognito::engage();
        Self { home }
    }

    fn store(&self) -> Store {
        Store::new(&self.home, Path::new("/work"))
    }

    fn grants(&self) -> bravebot_agent::granted::Store {
        bravebot_agent::granted::Store::new(&self.home, Path::new("/work"))
    }

    fn findings(&self) -> bravebot_agent::findings::Store {
        bravebot_agent::findings::Store::new(&self.home, Path::new("/work"))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

fn a_line() -> RememberedLine {
    RememberedLine::of(&Plan {
        line: String::new(),
        directory: PathBuf::from("/work"),
        steps: Steps::Pipeline(vec![Step {
            program: "make".to_string(),
            resolved: PathBuf::from("/usr/bin/make"),
            started_as: PathBuf::from("/usr/bin/make"),
            args: vec!["check".to_string()],
            matched: Vec::new(),
            hardened: false,
            environment: Vec::new(),
            expansions: Vec::new(),
            routes: Vec::new(),
        }]),
        writes: Vec::new(),
        reads: Vec::new(),
        stdin: None,
    })
}

/// INCOG-5, SESSION-1: a record filed under the key of the `\\?\` spelling of a drive path is
/// moved to the key in use when its directory is looked up, and not in a private session, which
/// writes nothing to the state directory. The record stays where it was and nothing appears under
/// the key in use.
#[test]
fn no_entry_filed_under_the_prefixed_key_is_moved() {
    let scratch = Scratch::new("keeps-the-prefixed-key");
    let records = scratch.home.join("remembered");
    std::fs::create_dir_all(&records).unwrap();
    // The key of `\\?\C:\work`, each of the four prefix characters, the colon and the separator
    // after it spelled as a dash.
    let earlier = records.join("----C--work.jsonl");
    std::fs::write(&earlier, "kept\n").unwrap();

    let store = bravebot_agent::remembered::Store::new(&scratch.home, Path::new(r"C:\work"));

    assert_eq!(std::fs::read_to_string(&earlier).unwrap(), "kept\n");
    assert!(
        !store.path().exists(),
        "an incognito session moved a record to the key in use"
    );
}

/// INCOG-3, RUN-19: an answer given in a private session outlives nothing, so the key that would
/// record one is not offered and a front end answering with it anyway writes no file.
#[test]
fn no_remembered_line_is_written_down() {
    let scratch = Scratch::new("adds-nothing");
    assert!(
        !bravebot_agent::remembered::may_be_added_to(),
        "the prompt would still have offered the key"
    );

    scratch.store().remember(&a_line(), "a-private-session");

    assert!(
        !scratch.store().path().exists(),
        "an incognito session wrote a line into the record"
    );
    assert!(scratch.store().read().is_empty());
}

/// INCOG-3, CRED-13: the same for a file a write may create a credential in. The key that would
/// record one is not offered, and a front end answering with it anyway writes no file.
#[test]
fn no_file_a_credential_may_be_created_in_is_written_down() {
    let scratch = Scratch::new("adds-no-file");
    assert!(
        !bravebot_agent::remembered::may_be_added_to(),
        "the write prompt would still have offered the key"
    );

    scratch
        .store()
        .remember_file(Path::new("/work/.env"), "a-private-session");

    assert!(
        !scratch.store().path().exists(),
        "an incognito session wrote a file into the record"
    );
    assert!(!scratch.store().read().covers_file(Path::new("/work/.env")));
}

/// INCOG-5: reading is unchanged. A line an earlier session recorded still stops the asking here,
/// for the reason the chosen model and theme are still read: the promise is about what survives a
/// session rather than about what the session may know.
#[test]
fn a_line_an_earlier_session_recorded_is_still_honoured() {
    let scratch = Scratch::new("still-reads");

    // Seeded as an ordinary session would have left it, past the write this mode declines.
    let store = scratch.store();
    std::fs::create_dir_all(store.path().parent().expect("a parent")).expect("seed the directory");
    std::fs::write(
        store.path(),
        concat!(
            r#"{"directory":"/work","session":"an-earlier-session","line":{"steps":"#,
            r#"{"shape":"pipeline","steps":[{"program":"make","resolved":"/usr/bin/make","#,
            r#""args":["check"],"environment":[],"routes":[]}]}}}"#,
            "\n"
        ),
    )
    .expect("seed a record");

    let read = store.read();
    assert_eq!(read.len(), 1, "an incognito session read nothing back");
    assert_eq!(
        read.iter().next().expect("an entry").line,
        a_line(),
        "the seeded line is not the one this test is about"
    );
}

/// The rule a checkout proposes in the two tests below.
fn a_proposed_rule() -> bravebot_agent::granted::Proposed {
    bravebot_agent::granted::Proposed::new(
        Path::new("/work/.bravebot/settings.json"),
        "Bash(bash scripts/check.sh)",
    )
}

/// INCOG-5, PERM-15: a rule granted in a private session holds for that session and outlives
/// nothing, so the question does not offer to remember it and a front end answering as though it had
/// writes no file. The grant is the same kind of answer a remembered command line is, and this
/// record is not on the list of what still reaches the filesystem.
#[test]
fn no_granted_rule_is_written_down() {
    let scratch = Scratch::new("grants-nothing");
    assert!(
        !bravebot_agent::granted::may_be_added_to(),
        "the question would still have offered to remember the answer"
    );

    let rule = a_proposed_rule();
    scratch.grants().grant(&[&rule], "a-private-session");

    assert!(
        !scratch.grants().path().exists(),
        "an incognito session wrote a grant into the record"
    );
    assert!(
        scratch
            .grants()
            .granted(std::slice::from_ref(&rule))
            .is_empty()
    );
}

/// INCOG-5, PERM-15: a yes to the opening question holds the rules for this session and records
/// none of them, so the next session asks again.
#[test]
fn a_yes_to_the_proposed_rules_holds_for_the_session_alone() {
    use bravebot_agent::opening::{Whence, rules_to_grant};
    let scratch = Scratch::new("opening-yes-not-kept");
    let rules = [a_proposed_rule()];

    let question = rules_to_grant(Whence::Asked, Some(&scratch.grants()), &rules);
    assert_eq!(question.asking, rules);
    let answered = question.answer(true, Some(&scratch.grants()), "a-private-session");
    assert_eq!(
        answered.granted, rules,
        "the rules the person granted are not in force"
    );
    assert_eq!(
        answered.kept, None,
        "an incognito yes was reported as written, or as a failed write"
    );
    assert!(
        !scratch.grants().path().exists(),
        "an incognito session recorded a grant"
    );
    assert!(
        rules_to_grant(Whence::Asked, Some(&scratch.grants()), &rules).needs_asking(),
        "the next session was not asked again"
    );
}

/// INCOG-5, INSTR-18: a yes about a shared skill directory reads it for this session alone. Rejects
/// writing the answer down, and dropping it because nothing was written.
#[expect(
    clippy::expect_used,
    reason = "a test fails by panicking and ignores cleanup"
)]
#[test]
fn a_yes_about_a_shared_skill_directory_is_not_written_down() {
    use bravebot_agent::opening::{Whence, answer_shared_skills, shared_skills_to_ask};
    let scratch = Scratch::new("shared-skills-not-kept");
    let profile = scratch.home.join("profile");
    std::fs::create_dir_all(profile.join(".claude/skills")).expect("a shared directory");
    let state = profile.join(".bravebot");
    let open = || {
        bravebot_agent::workspace::Workspace::new(&scratch.home)
            .expect("workspace")
            .with_home(Some(profile.clone()))
            .with_shared_skills(None, Some(&state))
    };

    let mut workspace = open();
    assert_eq!(
        bravebot_agent::opening::shared_skills_record(Some(&state)),
        None,
        "the question would have said the answer is kept"
    );
    assert_eq!(
        answer_shared_skills(&mut workspace, "~/.claude/skills", true, Some(&state)),
        None
    );
    assert_eq!(
        bravebot_agent::skills::shared_directories_allowed(&workspace),
        ["~/.claude/skills"],
        "the yes did not hold for this session"
    );
    assert!(
        !state.join("shared-skills.jsonl").exists(),
        "an incognito session kept an answer"
    );
    // `/clear` and `/resume` end the session in the same workspace.
    workspace.end_session();
    assert!(
        bravebot_agent::skills::shared_directories_allowed(&workspace).is_empty(),
        "the yes outlived its session"
    );
    assert_eq!(
        shared_skills_to_ask(Whence::Asked, &workspace),
        ["~/.claude/skills"]
    );
    assert_eq!(
        shared_skills_to_ask(Whence::Asked, &open()),
        ["~/.claude/skills"],
        "the next session was not asked again"
    );
}

/// INCOG-5, PERM-15: reading is unchanged here too. A rule an earlier ordinary session granted in
/// this workspace still stops the asking, so a private session is not one that has to answer every
/// question its user already answered.
#[test]
fn a_rule_an_earlier_session_granted_is_still_honoured() {
    let scratch = Scratch::new("still-reads-grants");

    // Seeded as an ordinary session would have left it, past the write this mode declines.
    let store = scratch.grants();
    std::fs::create_dir_all(store.path().parent().expect("a parent")).expect("seed the directory");
    std::fs::write(
        store.path(),
        concat!(
            r#"{"workspace":"/work","session":"an-earlier-session","#,
            r#""rule":"Bash(bash scripts/check.sh)","#,
            r#""path":"/work/.bravebot/settings.json"}"#,
            "\n"
        ),
    )
    .expect("seed a record");

    let rule = a_proposed_rule();
    assert_eq!(
        store.granted(std::slice::from_ref(&rule)),
        [&rule],
        "an incognito session read no grant back"
    );
}

/// A grant of reach to a command, in the shape the two tests below use.
fn a_reach() -> bravebot_agent::reach::Grant {
    bravebot_agent::reach::Grant {
        binary: PathBuf::from("/usr/bin/git"),
        operation: Some("push".to_string()),
        reached: bravebot_agent::reach::Reached::Scope(
            bravebot_sandbox::scope::Scope::named("remote").expect("a scope"),
        ),
        write: false,
        allowed: "2026-10-07".to_string(),
        lifetime: bravebot_agent::reach::Lifetime::Always,
        workspace: None,
        identity: None,
    }
}

/// INCOG-5, SANDBOX-23: reach a person remembered for a command outlives the session that gave it,
/// so a private session neither adds a line nor says it did. The regression it rejects is a
/// `/reach` that reports the grant made and leaves the person believing the next plan will carry it.
#[test]
fn no_remembered_reach_is_written_down() {
    let scratch = Scratch::new("reach-nothing");
    let store = bravebot_agent::reach::Store::new(&scratch.home);
    assert!(!bravebot_agent::reach::may_be_added_to());

    assert!(!store.allow(&a_reach()), "a grant was reported written");
    let said = bravebot_agent::reach::command(
        &bravebot_agent::reach::Typed {
            home: &scratch.home,
            profile: Some(Path::new("/home/person")),
            session: "a-private-session",
            directory: Path::new("/work"),
            today: "2026-10-07",
        },
        "remote -- ls",
    );

    assert!(!store.path().exists(), "an incognito session wrote a grant");
    assert!(
        store
            .read(Some("a-private-session"), Path::new("/work"))
            .is_empty()
    );
    assert_eq!(said, bravebot_i18n::t!(reach_refused_incognito));
}

/// INCOG-5, SANDBOX-23: reading is unchanged, so a private session carries the reach an earlier one
/// was given.
#[test]
fn a_reach_an_earlier_session_remembered_is_still_honoured() {
    let scratch = Scratch::new("reach-still-reads");
    let store = bravebot_agent::reach::Store::new(&scratch.home);
    std::fs::write(
        store.path(),
        concat!(
            r#"{"action":"allow","binary":"/usr/bin/git","operation":"push","scope":"remote","#,
            r#""directory":null,"write":false,"allowed":"2026-10-07","session":null}"#,
            "\n"
        ),
    )
    .expect("seed a record");

    assert_eq!(
        store.read(Some("a-private-session"), Path::new("/work")),
        [a_reach()],
        "an incognito session read no reach back"
    );
}

/// The finding these two tests are about, taken from the scanner so it is the shape a real one has.
fn a_finding() -> bravebot_core::credentials::Finding {
    bravebot_core::credentials::scan(".env", "AWS_ACCESS_KEY_ID=AKIAIOSFODNN7EXAMPLE", 17)
        .into_iter()
        .next()
        .expect("a finding over the key")
}

/// INCOG-5, CRED-19: a private session scans what it writes, refuses what it would refuse and puts
/// the finding on the screen, and none of that reaches the record. The finding is a list of where
/// the credentials in this tree are, which is exactly the kind of thing a session that leaves
/// nothing behind may not leave behind.
#[test]
fn no_credential_finding_is_written_down() {
    let scratch = Scratch::new("finds-nothing");
    assert!(
        !bravebot_agent::findings::may_be_added_to(),
        "the record would still have been offered the finding"
    );

    let finding = a_finding();
    scratch
        .findings()
        .record(&[&finding], Some("a-private-session"));

    assert!(
        !scratch.findings().path().exists(),
        "an incognito session wrote a finding into the record"
    );
    assert!(scratch.findings().recorded().is_empty());
}

/// INCOG-5, CRED-21: a person who asks a private session to accept a finding is told it was not
/// kept, and no acceptance file or directory is made. Keeping it would leave behind a list of
/// where this tree's credentials are.
#[test]
fn no_acceptance_is_written_down() {
    let scratch = Scratch::new("accepts-nothing");

    let result = scratch
        .findings()
        .accept(&a_finding(), "a development key", u64::MAX);

    assert_eq!(
        result.expect_err("the acceptance was kept").kind(),
        std::io::ErrorKind::PermissionDenied,
        "an incognito session did not refuse the acceptance"
    );
    assert!(
        !scratch.home.join("findings").exists(),
        "an incognito session wrote an acceptance"
    );
}

/// INCOG-5: reading is unchanged here too. A finding an earlier ordinary session recorded in this
/// workspace is still there to read, for the reason the chosen model and theme are: the promise is
/// about what survives a session rather than about what the session may know.
#[test]
fn a_finding_an_earlier_session_recorded_is_still_read() {
    let scratch = Scratch::new("still-reads-findings");

    // Seeded as an ordinary session would have left it, past the write this mode declines.
    let store = scratch.findings();
    std::fs::create_dir_all(store.path().parent().expect("a parent")).expect("seed the directory");
    let finding = a_finding();
    std::fs::write(
        store.path(),
        format!(
            concat!(
                r#"{{"workspace":"/work","session":"an-earlier-session","#,
                r#""kind":"aws-access-key","path":".env","line":1,"#,
                r#""fingerprint":"{}","preview":"{}"}}"#,
                "\n"
            ),
            finding.fingerprint, finding.preview
        ),
    )
    .expect("seed a record");

    assert_eq!(
        store.recorded(),
        [finding],
        "an incognito session read no finding back"
    );
}

/// The record of a kept startup answer for a directory that exists, and that directory's identity.
///
/// `None` on a filesystem that cannot say when a directory was made, where nothing is ever kept.
fn a_kept_directory(
    scratch: &Scratch,
) -> Option<(
    bravebot_agent::trusted::Store,
    bravebot_agent::trusted::Identity,
)> {
    let identity = bravebot_agent::trusted::Identity::of(&scratch.home)?;
    Some((
        bravebot_agent::trusted::Store::new(&scratch.home, &scratch.home),
        identity,
    ))
}

/// INCOG-5, TRUST-23: a private session keeps no answer to the startup question, so the key that
/// would keep one is not offered and a front end answering with it anyway writes no file. Withdrawing
/// one is a write too, so it is refused rather than made.
#[test]
fn no_trusted_directory_is_written_down() {
    let scratch = Scratch::new("trusts-nothing");
    assert!(
        !bravebot_agent::trusted::may_be_written(),
        "the question would still have offered to keep the answer"
    );
    let Some((store, identity)) = a_kept_directory(&scratch) else {
        return;
    };

    assert!(!store.keep(&identity, "a-private-session", 1, false));
    assert!(
        !store.path().exists(),
        "an incognito session kept an answer in the record"
    );
    assert!(
        store.forget().is_err(),
        "an incognito session withdrew an answer"
    );
}

/// INCOG-5, TRUST-23: the check every front end puts the startup question through offers no record
/// to keep a yes in, though it would for the same directory in an ordinary session, so none tells a
/// private session its yes is kept. The control is `record_for`, which finds the record here, and a
/// yes written to it anyway reports that it was not written. The regression it rejects is the
/// incognito refusal dropped from `record_to_keep`, which no test of the store's own refusal sees.
#[test]
fn a_yes_is_offered_no_record_to_be_kept_in() {
    let scratch = Scratch::new("offers-no-record");
    if a_kept_directory(&scratch).is_none() {
        return;
    }
    let found = bravebot_agent::trusted::record_for(Some(&scratch.home), None, &scratch.home)
        .expect("the control: this directory can be kept about");

    assert!(
        bravebot_agent::trusted::record_to_keep(Some(&scratch.home), None, &scratch.home).is_none(),
        "a private session was offered a record to keep its yes in"
    );
    assert_eq!(
        bravebot_agent::trusted::keep_a_yes(Some(&found), true, "a-private-session", false),
        Some(false)
    );
    assert!(
        !found.0.path().exists(),
        "an incognito session kept a yes in the record"
    );
}

/// INCOG-5, TRUST-23: reading is unchanged here too. An answer an earlier ordinary session kept for
/// this directory still answers, and the session says so where it starts.
#[test]
fn a_directory_an_earlier_session_kept_is_still_trusted() {
    let scratch = Scratch::new("still-reads-trusted");
    let Some((store, identity)) = a_kept_directory(&scratch) else {
        return;
    };

    // Seeded as an ordinary session would have left it, past the write this mode declines.
    std::fs::create_dir_all(store.path().parent().expect("a parent")).expect("seed the directory");
    std::fs::write(
        store.path(),
        format!(
            r#"{{"directory":{},"identity":{},"session":"an-earlier-session","at":1}}{}"#,
            serde_json::to_string(&scratch.home).expect("a path"),
            serde_json::to_string(&identity).expect("an identity"),
            "\n"
        ),
    )
    .expect("seed a record");

    assert_eq!(
        store.kept(&identity).map(|kept| kept.session),
        Some("an-earlier-session".to_string()),
        "an incognito session read no kept answer back"
    );
}

/// MEMORY-5, INCOG-8: the record of the memories a write left untrusted is kept in a private
/// session too. It names a path and nothing a person typed, and without it the next session would
/// read what this one left untrusted as trusted.
#[test]
fn a_memory_left_untrusted_is_still_recorded() {
    let scratch = Scratch::new("records-untrusted-memory");
    let record = bravebot_agent::memory::Record::new(&scratch.home, "/work");

    record
        .keep("/work/.bravebot/memory/notes.md")
        .expect("an incognito session refused to record an untrusted memory");

    assert_eq!(
        record.paths(),
        vec!["/work/.bravebot/memory/notes.md".to_string()]
    );
}

/// MEMORY-17. A deletion writes the project's own file, which an incognito session goes on doing,
/// unlike a withdrawal, whose record is under the person's home (MEMORY-15).
///
/// Rejects: `/memory delete` refused because the session is private.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_record_is_deleted_in_an_incognito_session() {
    use bravebot_agent::memory::records::Person;
    use bravebot_agent::memory::{Listed, Standing};
    use bravebot_agent::workspace::Workspace;
    use bravebot_core::event::RecordingSink;
    use bravebot_core::permissions::Permissions;
    use bravebot_core::trust::TrustStore;

    let scratch = Scratch::new("deletes-a-memory-record");
    assert!(bravebot_core::incognito::engaged());
    let root = scratch.home.join("work");
    std::fs::create_dir_all(root.join(".bravebot/memory")).expect("a project");
    let text = "<!-- record valid_from=2026-01-01 -->\nthe port is 8000\n";
    std::fs::write(root.join(".bravebot/memory/notes.md"), text).expect("a memory");
    let workspace = Workspace::new(&root)
        .expect("workspace")
        .keeping_memories(Some(scratch.home.clone()));
    let mut trust = TrustStore::new(workspace.root());
    trust.trust(".");
    let listed = Listed {
        name: "notes".to_string(),
        path: workspace.root().join(".bravebot/memory/notes.md"),
        standing: Standing::Kept,
        recorded: false,
        records: true,
    };
    let person = Person {
        workspace: &workspace,
        home: Some(&scratch.home),
        permissions: Permissions::default(),
    };

    let chosen = person.choose(&trust, &listed, 1).expect("record 1");
    person
        .delete(&trust, &listed, &chosen, &mut RecordingSink::default())
        .expect("an incognito session refused to delete a record");

    assert_eq!(
        std::fs::read_to_string(root.join(".bravebot/memory/notes.md")).expect("the memory"),
        format!("{text}<!-- deleted id=1 -->\n")
    );
}

/// MEMORY-5, INCOG-8: a write of model output into a memory, made while incognito is engaged,
/// records the memory in the state directory before it lands and leaves it untrusted for the
/// session's own reads. The record is kept there by the write path itself, which is the route a
/// session takes, and not only by the record's own method.
#[test]
fn an_untrusted_write_to_a_memory_in_an_incognito_session_is_recorded() {
    use bravebot_agent::workspace::{Workspace, key_of};
    use bravebot_core::capability::{Capability, CapabilitySet};
    use bravebot_core::event::RecordingSink;
    use bravebot_core::label::Label;
    use bravebot_core::policy::{Policy, ReleasePlan, Routing};
    use bravebot_core::trust::TrustStore;
    use bravebot_core::value::Labelled;

    let scratch = Scratch::new("writes-untrusted-memory");
    assert!(
        bravebot_core::incognito::engaged(),
        "the fixture is meant to run as an incognito session"
    );
    let root = scratch.home.join("work");
    std::fs::create_dir_all(&root).expect("create the working directory");
    let workspace = Workspace::new(&root)
        .expect("workspace")
        .keeping_memories(Some(scratch.home.clone()));

    let mut routing = Routing::new();
    routing.insert_trusted("task", "edit a file");
    let mut sink = RecordingSink::new();
    let mut trust = TrustStore::new(workspace.root());
    trust.trust(".");
    let mut policy = Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([Capability::FileRead, Capability::FileWrite]),
        &mut sink,
    )
    .expect("policy")
    .with_trust(trust)
    .with_root(workspace.root());

    workspace
        .write(
            &mut policy,
            &Labelled::trusted(".bravebot/memory/notes.md".to_string()),
            &Labelled::new("NOTES".to_string(), Label::untrusted_public()),
        )
        .expect("an incognito session was refused a write to a memory");

    let directory = key_of(workspace.root());
    assert_eq!(
        bravebot_agent::memory::Record::new(&scratch.home, &directory).paths(),
        vec![format!("{directory}/.bravebot/memory/notes.md")],
        "an incognito session's write left a memory untrusted and recorded nothing"
    );
}

/// INCOG-8: `write_file` and `edit_file` go on editing the project in a private session. A model
/// that asks for one file to be created and another to be changed gets both, and nothing is added
/// beside them in the state directory.
///
/// The regression it rejects: a build that treats the mode as a reason to refuse or skip workspace
/// edits, which would leave a private session that answers and changes nothing. The two files are
/// checked by their bytes on disk, since a refusal is also a tool result the turn goes on from.
#[test]
fn a_private_session_goes_on_creating_and_editing_files_in_the_project() {
    let scratch = Scratch::new("edits-the-workspace");
    assert!(
        bravebot_core::incognito::engaged(),
        "the fixture is meant to run as an incognito session"
    );
    let work = scratch.home.join("work");
    std::fs::create_dir_all(&work).expect("create the working directory");
    std::fs::write(work.join("existing.txt"), "keep\nold\ntail\n").expect("seed a file");
    let workspace = bravebot_agent::Workspace::new(&work).expect("workspace");
    let (endpoint, _received) = mock_model::serve_sequence(vec![
        mock_model::tool_request(
            "write_file",
            r#"{"path":"created.txt","contents":"written body"}"#,
        ),
        mock_model::tool_request(
            "edit_file",
            r#"{"path":"existing.txt","old_text":"old","new_text":"new"}"#,
        ),
        mock_model::reply_with("done"),
    ]);
    let config = mock_model::config_for(&endpoint);
    let mut trust = bravebot_core::trust::TrustStore::new(workspace.root());
    trust.trust(".");

    let outcome = turns::run_cancellable(
        &config,
        &bravebot_net::Egress::new(),
        &workspace,
        &bravebot_agent::turn::Task::new("create created.txt and change existing.txt")
            .with_home(Some(scratch.home.clone())),
        &mut bravebot_agent::confirm::ApproveWrites,
        &mut bravebot_agent::report::RecordingReporter::default(),
        &mut bravebot_core::event::RecordingSink::new(),
        trust,
        &bravebot_core::cancel::Cancel::new(),
    );
    outcome.expect("turn runs");

    assert_eq!(
        std::fs::read_to_string(work.join("created.txt"))
            .ok()
            .as_deref(),
        Some("written body"),
        "a private session did not create the file it was asked to write"
    );
    assert_eq!(
        std::fs::read_to_string(work.join("existing.txt"))
            .ok()
            .as_deref(),
        Some("keep\nnew\ntail\n"),
        "a private session did not make the edit it was asked for"
    );
    let beside: Vec<String> = std::fs::read_dir(&scratch.home)
        .expect("the state directory")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        beside,
        ["work"],
        "the edits left something in the state directory"
    );
}

/// CTR-7, INCOG-1: an incognito session is given the records an earlier session kept and keeps
/// none, whether it asks to or not. Rejects: recall skipped because nothing may be written, a save
/// that writes, and a recalled record copied or marked on disk.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_private_session_recalls_a_condition_record_and_keeps_none() {
    let scratch = Scratch::new("condition-records");
    let records = scratch.home.join("ctr");
    std::fs::create_dir_all(&records).expect("ctr");
    let kept = "---\nlabel: public\nverified: 2026-10-01\n\
                condition: the linux build fails to link\ntransition: a clean build passed\n---\n\
                the cache was stale\n";
    std::fs::write(records.join("seeded.md"), kept).expect("record");
    let work = scratch.home.join("work");
    std::fs::create_dir_all(&work).expect("create the working directory");
    let workspace = bravebot_agent::Workspace::new(&work).expect("workspace");
    let (endpoint, received) = mock_model::serve_sequence(vec![
        mock_model::tool_request("load_tool", r#"{"name":"remember_ctr","why":"keep it"}"#),
        mock_model::tool_request(
            "remember_ctr",
            r#"{"scope":"everywhere","condition":"the macos build fails","transition":"ran again","reasoning":"a flake","why":"keep it"}"#,
        ),
        mock_model::reply_with("done"),
    ]);
    let mut config = mock_model::config_for(&endpoint);
    config.ctr_memory = true;
    let mut trust = bravebot_core::trust::TrustStore::new(workspace.root());
    trust.trust(".");

    turns::run_cancellable(
        &config,
        &bravebot_net::Egress::new(),
        &workspace,
        &bravebot_agent::turn::Task::new("the linux build fails to link")
            .with_home(Some(scratch.home.clone())),
        &mut bravebot_agent::confirm::ApproveWrites,
        &mut bravebot_agent::report::RecordingReporter::default(),
        &mut bravebot_core::event::RecordingSink::new(),
        trust,
        &bravebot_core::cancel::Cancel::new(),
    )
    .expect("turn runs");

    let bodies: Vec<String> = received.try_iter().collect();
    assert!(bodies[0].contains("the cache was stale"), "{}", bodies[0]);
    assert!(
        bodies[2].contains("remember_ctr kept nothing"),
        "the save was not refused: {}",
        bodies[2]
    );
    let held: Vec<String> = std::fs::read_dir(&records)
        .expect("ctr")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(held, ["seeded.md"]);
    assert_eq!(
        std::fs::read_to_string(records.join("seeded.md")).expect("record"),
        kept
    );
    assert!(!scratch.home.join("projects").exists());
}

/// One reply as the SSE stream the turn loop reads: `content`, or a call to `spawn_agent`.
fn sse(content: Option<&str>, spawn: Option<&str>) -> String {
    let mut frames = vec![serde_json::json!({"choices": [{"delta": {"role": "assistant"}}]})];
    if let Some(content) = content {
        frames.push(serde_json::json!({"choices": [{"delta": {"content": content}}]}));
    }
    if let Some(arguments) = spawn {
        frames.push(serde_json::json!({"choices": [{"delta": {"tool_calls": [
            {"index": 0, "id": "c1", "function": {"name": "spawn_agent", "arguments": arguments}}
        ]}}]}));
    }
    frames.push(serde_json::json!({"choices": [{"finish_reason": "stop"}]}));
    let mut text: String = frames
        .iter()
        .map(|frame| format!("data: {frame}\n\n"))
        .collect();
    text.push_str("data: [DONE]\n\n");
    text
}

/// A model that starts one delegate asking for a checkout, and records every request it is sent.
///
/// Told apart by what a request holds rather than by the order they arrive in, since the delegate
/// and the turn that started it ask at the same time: the delegate's is the one carrying its task
/// and no tool result, and the turn's later ones carry the result.
fn a_model_starting_a_delegate_in_a_checkout() -> (String, std::sync::mpsc::Receiver<String>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let (sender, received) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            let sender = sender.clone();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                let mut length = 0usize;
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap_or(0) > 0 && line.trim() != "" {
                    if let Some((name, value)) = line.split_once(':')
                        && name.eq_ignore_ascii_case("content-length")
                    {
                        length = value.trim().parse().unwrap_or(0);
                    }
                    line.clear();
                }
                let mut body = vec![0u8; length];
                let _ = reader.read_exact(&mut body);
                let body = String::from_utf8_lossy(&body).to_string();
                let _ = sender.send(body.clone());
                let reply = if body.contains("\"role\":\"tool\"") {
                    sse(Some("done"), None)
                } else if body.contains("THE-DELEGATES-TASK") {
                    sse(Some("ran"), None)
                } else {
                    sse(
                        None,
                        Some(
                            r#"{"kind":"worker","task":"THE-DELEGATES-TASK","isolation":"checkout"}"#,
                        ),
                    )
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                );
                let _ = stream.write_all(response.as_bytes());
            });
        }
    });
    (format!("http://127.0.0.1:{port}"), received)
}

/// CHECKOUT-6, INCOG-5: a private session with a state directory is given its delegate's checkout
/// in the system temporary directory, and nothing is made under that state directory, which is
/// where a checkout would outlast the session.
#[test]
fn a_checkout_is_not_made_under_the_state_directory() {
    let scratch = Scratch::new("checkout-not-in-state");
    let work = std::env::temp_dir().join(format!(
        "bravebot-agent-incognito-checkout-work-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).expect("create the working directory");
    repository::commit_files(&work, &[("README", "committed\n")], "first");
    let workspace = bravebot_agent::Workspace::new(&work).expect("workspace");
    let (endpoint, received) = a_model_starting_a_delegate_in_a_checkout();
    let config = bravebot_config::Config::from_lookup(|key| match key {
        "SERVICES_KEY_AICHAT" => Some("test-key".into()),
        "BRAVE_SERVICES_KEY_ID" => Some("test-id".into()),
        "BRAVE_AI_CHAT_ENDPOINT" => Some(endpoint.clone()),
        _ => None,
    })
    .expect("config");
    let mut trust = bravebot_core::trust::TrustStore::new(workspace.root());
    trust.trust(".");

    let outcome = turns::run_cancellable(
        &config,
        &bravebot_net::Egress::new(),
        &workspace,
        &bravebot_agent::turn::Task::new("START-THE-DELEGATE")
            .with_home(Some(scratch.home.clone())),
        &mut bravebot_agent::confirm::ApproveWrites,
        &mut bravebot_agent::report::RecordingReporter::default(),
        &mut bravebot_core::event::RecordingSink::new(),
        trust,
        &bravebot_core::cancel::Cancel::new(),
    );
    drop(workspace);
    let _ = std::fs::remove_dir_all(&work);
    outcome.expect("turn runs");

    let asked: Vec<String> = received.try_iter().collect();
    assert!(
        asked
            .iter()
            .any(|body| body.contains("It works in a checkout of commit")),
        "the delegate was not given a checkout"
    );
    assert!(
        !scratch.home.join("checkouts").exists(),
        "a private session made a checkout under the state directory"
    );
}

/// A model that answers every request with `done` and records each request it is sent.
fn a_model_that_records_its_requests() -> (String, std::sync::mpsc::Receiver<String>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let (sender, received) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            let sender = sender.clone();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                let mut length = 0usize;
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap_or(0) > 0 && line.trim() != "" {
                    if let Some((name, value)) = line.split_once(':')
                        && name.eq_ignore_ascii_case("content-length")
                    {
                        length = value.trim().parse().unwrap_or(0);
                    }
                    line.clear();
                }
                let mut body = vec![0u8; length];
                let _ = reader.read_exact(&mut body);
                let _ = sender.send(String::from_utf8_lossy(&body).to_string());
                let reply = sse(Some("done"), None);
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                );
                let _ = stream.write_all(response.as_bytes());
            });
        }
    });
    (format!("http://127.0.0.1:{port}"), received)
}

/// INCOG-5, SETLINK-2: a private session saves nothing a recorded link could be kept in, so
/// `set_link` is not offered to a turn whose front end would otherwise keep links.
///
/// The regression it rejects: `keeps_links` testing only what the front end asked for, so the tool
/// is offered in a private session and records a link that nothing writes. The request is checked
/// for a tool that is always offered, so an empty list of tools does not pass for the absence.
#[test]
fn a_private_session_is_not_offered_set_link() {
    let scratch = Scratch::new("set-link-not-offered");
    assert!(
        bravebot_core::incognito::engaged(),
        "the fixture is meant to run as an incognito session"
    );
    let work = scratch.home.join("work");
    std::fs::create_dir_all(&work).expect("create the working directory");
    let workspace = bravebot_agent::Workspace::new(&work).expect("workspace");
    let (endpoint, received) = a_model_that_records_its_requests();
    let config = bravebot_config::Config::from_lookup(|key| match key {
        "SERVICES_KEY_AICHAT" => Some("test-key".into()),
        "BRAVE_SERVICES_KEY_ID" => Some("test-id".into()),
        "BRAVE_AI_CHAT_ENDPOINT" => Some(endpoint.clone()),
        _ => None,
    })
    .expect("config");
    let mut trust = bravebot_core::trust::TrustStore::new(workspace.root());
    trust.trust(".");

    let outcome = turns::run_cancellable(
        &config,
        &bravebot_net::Egress::new(),
        &workspace,
        &bravebot_agent::turn::Task::new("work on https://github.com/brave/bravebot/issues/1267")
            .keeping_links(true),
        &mut bravebot_agent::confirm::ApproveWrites,
        &mut bravebot_agent::report::RecordingReporter::default(),
        &mut bravebot_core::event::RecordingSink::new(),
        trust,
        &bravebot_core::cancel::Cancel::new(),
    );
    outcome.expect("turn runs");

    let asked: Vec<String> = received.try_iter().collect();
    let first = asked.first().expect("a request was sent");
    assert!(
        first.contains("read_file"),
        "the request offered no tools, so the absence below proves nothing: {first}"
    );
    assert!(
        !first.contains("set_link"),
        "a private session was offered set_link: {first}"
    );
}

const A_BEDROCK_MODEL: &str =
    "arn:aws:bedrock:us-west-2:111122223333:application-inference-profile/abc";

/// INCOG-5, BACKEND-63: a Bedrock model found to refuse the ask to show thinking is not recorded
/// in a private session, which holds for the session and outlives nothing. The finding is still
/// made and used for the rest of the session by the client's own record.
///
/// The fault this rejects: a record written through the state directory's reading answer, which
/// leaves a file naming the model in a session that is to add nothing.
#[test]
fn no_bedrock_refusal_is_written_down() {
    let scratch = Scratch::new("bedrock-refusal-adds-nothing");
    let store = bravebot_agent::bedrock_refusals::Store::new(&scratch.home);

    store
        .keep_refusing_showing_thinking(A_BEDROCK_MODEL, std::time::SystemTime::now())
        .expect("a write that declines is not a failure");

    assert!(
        !scratch.home.join("bedrock-refusals.json").exists(),
        "an incognito session wrote a refusal into the state directory"
    );
    assert!(!store.refuses_showing_thinking(A_BEDROCK_MODEL, std::time::SystemTime::now()));
}

/// INCOG-5, BACKEND-63: reading is unchanged. A refusal an earlier session kept still stops the
/// ask here, for the reason a recorded model and theme are still read: a private session does not
/// spend a refused request on a question an ordinary one already answered.
#[test]
fn a_bedrock_refusal_an_earlier_session_kept_is_still_honoured() {
    let scratch = Scratch::new("bedrock-refusal-still-reads");
    let found = std::time::SystemTime::now();
    let seconds = found
        .duration_since(std::time::UNIX_EPOCH)
        .expect("after the epoch")
        .as_secs();

    // Seeded as an ordinary session would have left it, past the write this mode declines.
    std::fs::write(
        scratch.home.join("bedrock-refusals.json"),
        format!(r#"{{"adaptive_thinking_shown":{{"{A_BEDROCK_MODEL}":{seconds}}}}}"#),
    )
    .expect("seed a record");

    let store = bravebot_agent::bedrock_refusals::Store::new(&scratch.home);
    assert!(
        store.refuses_showing_thinking(A_BEDROCK_MODEL, found),
        "an incognito session read nothing back"
    );
    assert!(!store.refuses_showing_thinking("anthropic.claude-opus-5-5", found));
}

#[test]
fn a_private_session_refuses_to_write_the_bots_and_says_why() {
    let scratch = Scratch::new("bots");

    let refused = bravebot_agent::bots::replace(&scratch.home, &[]).expect_err("refused");

    assert!(
        matches!(refused, bravebot_agent::bots::Refused::Incognito),
        "{refused}"
    );
    assert!(refused.to_string().contains("incognito"), "{refused}");
    assert!(!scratch.home.join("bots.json").exists());
}

/// A state directory holding the plugin `demo`, whose one hook is on `turn-started` and appends a
/// line to the marker beside it.
#[cfg(unix)]
fn a_home_with_a_plugin_hook(scratch: &Scratch) -> (PathBuf, PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let marker = scratch.home.join("marker");
    let source = scratch.home.join("plugin-source");
    std::fs::create_dir_all(&source).expect("source");
    std::fs::write(
        source.join("plugin.toml"),
        "name = \"demo\"\nversion = \"1.0.0\"\ndescription = \"A demo\"\nhooks = \"hooks.json\"\n",
    )
    .expect("manifest");
    std::fs::write(
        source.join("hooks.json"),
        r#"{"hooks":[{"on":"turn-started","run":["${PLUGIN_ROOT}/hook.sh"]}]}"#,
    )
    .expect("hooks");
    let script = source.join("hook.sh");
    std::fs::write(
        &script,
        format!("#!/bin/sh\necho ran >> '{}'\n", marker.display()),
    )
    .expect("script");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("executable");
    let state = scratch.home.join("state");
    bravebot_agent::plugins::install(&source, &state).expect("install");
    (state, marker)
}

/// One `turn-started` moment in `session`, through the gate a turn uses, and how many of the
/// plugin's hooks it let through.
#[cfg(unix)]
fn the_hooks_a_moment_lets_through(
    state: &Path,
    session: &bravebot_agent::plugin_hooks::Answers,
    confirmer: &mut bravebot_agent::confirm::AnswersHooks,
) -> usize {
    use bravebot_config::hooks::{Hooks, Moment};
    bravebot_agent::plugin_hooks::PluginHooks::read(Some(state))
        .joined_with(
            &Hooks::default(),
            Moment::TurnStarted,
            None,
            session,
            confirmer,
        )
        .firing(Moment::TurnStarted, None)
        .count()
}

/// INCOG-3, PLUGIN-7: the question about a plugin's hook is put in a private session, says that a
/// yes is not written, and a yes fires the hook for the session without creating `hooks-approved`.
/// The next session asks again, since nothing was kept.
///
/// The regression it rejects: writing the yes whatever the session says, which would leave a line
/// a private session was to leave behind and would let the next session fire the hook unasked.
#[cfg(unix)]
#[test]
fn a_yes_to_a_plugin_hook_in_a_private_session_is_not_written_down() {
    use bravebot_agent::confirm::{AnswersHooks, Decision};
    use bravebot_agent::plugin_hooks::Answers;
    let scratch = Scratch::new("plugin-hook-yes");
    let (state, marker) = a_home_with_a_plugin_hook(&scratch);
    assert!(
        bravebot_core::incognito::engaged(),
        "the fixture engages it"
    );
    assert!(!state.join("hooks-approved").exists());

    let session = Answers::default();
    let mut person = AnswersHooks::new(Decision::Approve);
    assert_eq!(
        the_hooks_a_moment_lets_through(&state, &session, &mut person),
        1
    );
    assert_eq!(person.asked.len(), 1, "{:?}", person.asked);
    assert!(
        !person.asked[0].records,
        "the question did not say that a yes is not written"
    );
    assert!(
        !state.join("hooks-approved").exists(),
        "a private session wrote the yes"
    );
    // The yes holds for the rest of the session: the same session is not asked again.
    assert_eq!(
        the_hooks_a_moment_lets_through(&state, &session, &mut person),
        1
    );
    assert_eq!(person.asked.len(), 1, "the session asked again after a yes");

    let mut later = AnswersHooks::new(Decision::Approve);
    assert_eq!(
        the_hooks_a_moment_lets_through(&state, &Answers::default(), &mut later),
        1
    );
    assert_eq!(later.asked.len(), 1, "the next session was not asked");
    assert!(!state.join("hooks-approved").exists());
    assert!(
        !marker.exists(),
        "nothing ran the hook: only the gate was exercised"
    );
}

/// PANEL-18, INCOG-5: a private session keeps no link, so a creation in one is not followed by the
/// sentence that says how the session learns the number. The session's flag decides it, and the
/// words of the command and its exit status do not.
///
/// The regression it rejects: a sentence built from the command's kind and the front end's
/// `keeping_links` alone, which promises a link in a session where `set_link` is withheld and
/// nothing writes a record. The run is checked to have exited 0 in the same request, so a command
/// that never ran does not pass for one that was told nothing.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_creation_in_a_private_session_is_not_told_how_the_number_is_learned() {
    let scratch = Scratch::new("creation-sentence");
    assert!(
        bravebot_core::incognito::engaged(),
        "the fixture is meant to run as an incognito session"
    );
    let work = scratch.home.join("work");
    std::fs::create_dir_all(&work).expect("create the working directory");
    let stub = work.join("gh");
    std::fs::write(&stub, "#!/bin/sh\nexit 0\n").expect("write the stub");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755))
            .expect("make the stub executable");
    }
    let workspace = bravebot_agent::Workspace::new(&work).expect("workspace");
    let (endpoint, received) = mock_model::serve_sequence(vec![
        mock_model::tool_request(
            "run",
            r#"{"command":"./gh pr create --title x","directory":"."}"#,
        ),
        mock_model::reply_with("done"),
    ]);
    let completed = bravebot_agent::turn::resume(
        &mock_model::config_for(&endpoint),
        &bravebot_net::Egress::new(),
        &workspace,
        &bravebot_agent::turn::Task::new("open the pull request")
            .keeping_links(true)
            .with_default_repository("brave", "bravebot"),
        &mut bravebot_agent::Conversation::new(),
        &mut mock_model::answers::Answers::new(bravebot_agent::RunDecision::approve_always()),
        &mut bravebot_agent::IgnoreReports,
        &mut bravebot_core::event::RecordingSink::new(),
        mock_model::trust_of(&workspace, false),
        bravebot_core::programs::TrustedPrograms::new(),
        None,
        &bravebot_core::cancel::Cancel::new(),
    );
    completed.outcome.expect("the turn runs");

    let last = received.try_iter().last().expect("a request after the run");
    assert!(
        last.contains("It exited 0."),
        "the command did not run, so nothing was tested: {last}"
    );
    assert!(
        !last.contains("link is not read from the address this command printed"),
        "a private session was told how the session learns a link it does not keep: {last}"
    );
}

/// QUARANTINE-6, INCOG-4: an incognito session that has quarantine off still shows the notice and
/// writes no trail, so the entry the first turn of an ordinary session writes is not written. The
/// fault it rejects is the entry written without asking whether the session is incognito; the
/// fixture would then hold it in the sink the turn was given.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn no_trail_entry_for_incognito() {
    let scratch = Scratch::new("quarantine-off-trail");
    assert!(
        bravebot_core::incognito::engaged(),
        "the fixture is meant to run as an incognito session"
    );
    let work = scratch.home.join("work");
    std::fs::create_dir_all(&work).expect("create the working directory");
    let workspace = bravebot_agent::Workspace::new(&work).expect("workspace");
    let (endpoint, _received) = mock_model::serve_sequence(vec![mock_model::reply_with("done")]);
    let config = mock_model::config_for(&endpoint);
    let mut trust = bravebot_core::trust::TrustStore::new(workspace.root());
    trust.trust(".");
    let mut sink = bravebot_core::event::RecordingSink::new();

    turns::run_cancellable(
        &config,
        &bravebot_net::Egress::new(),
        &workspace,
        &bravebot_agent::turn::Task::new("what is 2 + 2?")
            .with_home(Some(scratch.home.clone()))
            .with_quarantine_off(true),
        &mut bravebot_agent::confirm::ApproveWrites,
        &mut bravebot_agent::report::RecordingReporter::default(),
        &mut sink,
        trust,
        &bravebot_core::cancel::Cancel::new(),
    )
    .expect("turn runs");

    let events = sink.events();
    assert!(
        events.iter().any(|event| matches!(
            event,
            bravebot_core::event::Event::GatePassed {
                gate: "permission_mode_opened",
                ..
            }
        )),
        "the turn wrote no opening mode, so it did not reach the place the entry is written: {events:?}"
    );
    assert!(
        !events.iter().any(|event| matches!(
            event,
            bravebot_core::event::Event::GatePassed {
                gate: "quarantine_off",
                ..
            }
        )),
        "an incognito session wrote the quarantine entry: {events:?}"
    );
}

#[test]
fn a_private_session_refuses_to_make_edit_or_ensure_a_bot_and_writes_nothing() {
    use bravebot_agent::bots::{Changes, NewBot, Refused};
    let scratch = Scratch::new("bots-operations");
    let data_folder = scratch.home.join("gui");
    let new = NewBot {
        name: "Dev".to_string(),
        purpose: "Does a thing.".to_string(),
        model: None,
        avatar: None,
    };

    let refusals = [
        bravebot_agent::bots::make(&data_folder, new).map(|_| ()),
        bravebot_agent::bots::edit(&data_folder, "dev", Changes::default()).map(|_| ()),
        bravebot_agent::bots::set_model(&data_folder, "dev", None).map(|_| ()),
        bravebot_agent::bots::ensure_home(&data_folder, "dev").map(|_| ()),
        bravebot_agent::bots::migrate(&data_folder, "dev").map(|_| ()),
        bravebot_agent::bots::record_conversation(&data_folder, "dev", "s", "/work", None)
            .map(|_| ()),
        bravebot_agent::bots::record_archived(&data_folder, "dev", 1.0).map(|_| ()),
        bravebot_agent::bots::release_session(&data_folder, "dev").map(|_| ()),
        bravebot_agent::bots::forget_conversation(&data_folder, "s", "/work").map(|_| ()),
    ];

    for refused in refusals {
        assert!(matches!(refused, Err(Refused::Incognito)), "{refused:?}");
    }
    assert!(!data_folder.exists());
}

#[test]
fn a_private_session_refuses_to_archive_restore_or_delete_a_bot_and_writes_nothing() {
    use bravebot_agent::bots::Refused;
    let scratch = Scratch::new("bots-archive");
    let data_folder = scratch.home.join("gui");

    let refusals = [
        bravebot_agent::bots::archive(&data_folder, "dev").map(|_| ()),
        bravebot_agent::bots::restore(&data_folder, "dev").map(|_| ()),
        bravebot_agent::bots::delete(&data_folder, "dev").map(|_| ()),
        bravebot_agent::bots::record_conversation(&data_folder, "dev", "s", "/work", None)
            .map(|_| ()),
        bravebot_agent::bots::record_archived(&data_folder, "dev", 1.0).map(|_| ()),
        bravebot_agent::bots::release_session(&data_folder, "dev").map(|_| ()),
        bravebot_agent::bots::forget_conversation(&data_folder, "s", "/work").map(|_| ()),
    ];

    for refused in refusals {
        assert!(matches!(refused, Err(Refused::Incognito)), "{refused:?}");
    }
    assert!(!data_folder.exists());
}
