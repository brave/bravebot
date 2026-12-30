//! PLUGIN-7: a hook a plugin carries fires in a turn only after the person said yes, and where
//! nobody can be asked it does not fire.
//!
//! Each test installs a real plugin under a state directory of its own, runs a real turn against a
//! scripted model, and looks at a marker file the hook script appends to. A session is the
//! `AccountSession` a task is built in, which is where the answers of a session are kept.

#![cfg(unix)]

use bravebot_agent::Workspace;
use bravebot_agent::chatgpt::AccountSession;
use bravebot_agent::confirm::{AnswersHooks, Decision, Unattended};
use bravebot_agent::turn::Task;
use bravebot_core::event::RecordingSink;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

#[path = "../test-support/mock_model.rs"]
mod mock_model;
use mock_model::{Scratch, config_for, reply_with, serve_sequence};

#[allow(
    dead_code,
    reason = "`turns.rs` is shared by several test binaries, and this one calls only its `run`"
)]
#[path = "../test-support/turns.rs"]
mod turns;

/// A state directory holding the plugin `demo`, whose one hook is on `turn-started` and appends a
/// line to the returned marker file.
fn a_home_with_a_plugin(scratch: &Path) -> (PathBuf, PathBuf) {
    a_home_with_a_plugin_on(scratch, "turn-started")
}

/// [`a_home_with_a_plugin`], with the hook on `moment`.
fn a_home_with_a_plugin_on(scratch: &Path, moment: &str) -> (PathBuf, PathBuf) {
    let marker = scratch.join("marker");
    let source = scratch.join("plugin-source");
    std::fs::create_dir_all(&source).expect("source");
    std::fs::write(
        source.join("plugin.toml"),
        "name = \"demo\"\nversion = \"1.0.0\"\ndescription = \"A demo\"\nhooks = \"hooks.json\"\n",
    )
    .expect("manifest");
    std::fs::write(
        source.join("hooks.json"),
        format!(r#"{{"hooks":[{{"on":"{moment}","run":["${{PLUGIN_ROOT}}/hook.sh"]}}]}}"#),
    )
    .expect("hooks");
    let script = source.join("hook.sh");
    write_script(
        &script,
        &format!("#!/bin/sh\necho ran >> '{}'\n", marker.display()),
    );
    let home = scratch.join("state");
    install_plugin(&source, &home);
    (home, marker)
}

fn ran(marker: &Path) -> usize {
    std::fs::read_to_string(marker).map_or(0, |text| text.lines().count())
}

/// Write `body` to `script` and make it executable, with no program being started meanwhile.
///
/// A test that writes a program races every other test in this binary. Between a sibling thread's
/// fork and its exec the child holds a copy of every descriptor this process had open, including
/// the one the script is being written through, and `execve` answers `ETXTBSY` for a file anyone
/// holds open for writing. A hook that fails to start that way is not tried again, so a test sees
/// a marker that never appears. Every start of a program takes the sandbox's spawn gate, so a
/// write made under it has no fork overlapping it.
fn write_script(script: &Path, body: &str) {
    bravebot_sandbox::process::creating_a_channel(|| {
        std::fs::write(script, body).expect("script");
        std::fs::set_permissions(script, std::fs::Permissions::from_mode(0o755))
            .expect("executable");
    });
}

/// Install the plugin at `source` under `home`, with no program being started meanwhile, for the
/// reason [`write_script`] gives: the install copies the script, and the copy is what a hook runs.
fn install_plugin(source: &Path, home: &Path) {
    bravebot_sandbox::process::creating_a_channel(|| {
        bravebot_agent::plugins::install(source, home).expect("install");
    });
}

/// One turn in `workspace`, in `session`, with `home` as the state directory.
fn a_turn<C: bravebot_agent::confirm::Confirmer + Send>(
    workspace: &Workspace,
    home: &Path,
    session: &AccountSession,
    confirmer: &mut C,
) {
    let (endpoint, _received) = serve_sequence(vec![reply_with("done")]);
    turns::run(
        &config_for(&endpoint),
        &bravebot_net::Egress::new(),
        workspace,
        &Task::new("say something")
            .with_home(Some(home.to_path_buf()))
            .in_account_session(session.clone()),
        confirmer,
        &mut RecordingSink::new(),
    )
    .expect("the turn runs");
}

/// T1: a plugin holding a hook writes no approval and fires nothing until the question is answered
/// yes. The turn asks at the moment the hook would fire, the hook runs after the yes and not
/// before, and one line is written.
///
/// Rejects: a turn that never reads a plugin's hooks, one that fires without asking, and one that
/// asks and then ignores the answer.
#[test]
fn a_turn_fires_a_plugin_hook_only_after_a_yes() {
    let scratch = Scratch::new("plugin-hook-turn-yes");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let (home, marker) = a_home_with_a_plugin(&scratch.path);
    assert!(!home.join("hooks-approved").exists());

    let mut person = AnswersHooks::new(Decision::Approve);
    a_turn(&workspace, &home, &AccountSession::begin(), &mut person);

    assert_eq!(person.asked.len(), 1, "{:?}", person.asked);
    assert_eq!(person.asked[0].plugin, "demo");
    assert_eq!(person.asked[0].moment, "turn-started");
    assert_eq!(ran(&marker), 1);
    let recorded = std::fs::read_to_string(home.join("hooks-approved")).expect("recorded");
    assert_eq!(recorded.lines().count(), 1, "{recorded}");
}

/// T2: a no leaves the hook silent and writes nothing. Two turns of one session ask once, and a
/// later session asks again.
///
/// Rejects: a no that is written, a no asked at every turn of a session, and a no that outlives
/// the session.
#[test]
fn a_no_leaves_a_plugin_hook_silent_and_the_next_session_asks_again() {
    let scratch = Scratch::new("plugin-hook-turn-no");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let (home, marker) = a_home_with_a_plugin(&scratch.path);

    let session = AccountSession::begin();
    let mut refuses = AnswersHooks::new(Decision::Reject);
    a_turn(&workspace, &home, &session, &mut refuses);
    a_turn(&workspace, &home, &session, &mut refuses);
    assert_eq!(
        refuses.asked.len(),
        1,
        "a no was asked again in the session"
    );
    assert_eq!(ran(&marker), 0);
    assert!(!home.join("hooks-approved").exists());

    let mut agrees = AnswersHooks::new(Decision::Approve);
    a_turn(&workspace, &home, &AccountSession::begin(), &mut agrees);
    assert_eq!(agrees.asked.len(), 1, "a later session was not asked");
    assert_eq!(ran(&marker), 1);
}

/// T6, S15: a run where nobody can be asked fires no plugin hook, even when a yes is recorded for
/// it, and puts no question. A one-shot run and a piped session are built on a confirmer that
/// answers nothing about hooks, and this is the same case at the turn.
///
/// Rejects: a turn that fires a recorded plugin hook where nobody is there.
#[test]
fn a_turn_nobody_can_ask_about_fires_no_plugin_hook() {
    let scratch = Scratch::new("plugin-hook-turn-nobody");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let (home, marker) = a_home_with_a_plugin(&scratch.path);

    let mut person = AnswersHooks::new(Decision::Approve);
    a_turn(&workspace, &home, &AccountSession::begin(), &mut person);
    assert_eq!(ran(&marker), 1, "control: the person's yes fires it");

    a_turn(&workspace, &home, &AccountSession::begin(), &mut Unattended);
    assert_eq!(
        ran(&marker),
        1,
        "a recorded hook fired where nobody was asked"
    );
}

/// S21, T3 at the turn: a script edited after a yes stops the hook in the next turn of the same
/// session, puts no new question, and the outcome's notices name the plugin once, in the turn that
/// found the change and not in the turns after it.
///
/// Rejects: a turn that fires the edited script, one that asks about the changed tree, one that
/// says nothing to the person, and one that says it again at every turn.
#[test]
fn a_script_edited_after_a_yes_stops_the_hook_and_the_turn_names_the_plugin_once() {
    let scratch = Scratch::new("plugin-hook-turn-edited");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let (home, marker) = a_home_with_a_plugin(&scratch.path);
    let session = AccountSession::begin();
    let mut person = AnswersHooks::new(Decision::Approve);
    a_turn(&workspace, &home, &session, &mut person);
    assert_eq!(ran(&marker), 1);

    let script = bravebot_agent::plugins::installed_dir(&home, "demo").join("hook.sh");
    write_script(
        &script,
        &format!("#!/bin/sh\necho edited >> '{}'\n", marker.display()),
    );
    let first = a_turn_outcome(&workspace, &home, &session, &mut person);
    let again = a_turn_outcome(&workspace, &home, &session, &mut person);

    assert_eq!(ran(&marker), 1, "the edited script ran");
    assert_eq!(person.asked.len(), 1, "a changed tree was asked about");
    let naming = |notices: &[String]| notices.iter().filter(|n| n.contains("demo")).count();
    assert_eq!(naming(&first), 1, "{first:?}");
    assert_eq!(naming(&again), 0, "{again:?}");
}

/// [`a_turn`], handing back the notices the outcome carries.
fn a_turn_outcome<C: bravebot_agent::confirm::Confirmer + Send>(
    workspace: &Workspace,
    home: &Path,
    session: &AccountSession,
    confirmer: &mut C,
) -> Vec<String> {
    let (endpoint, _received) = serve_sequence(vec![reply_with("done")]);
    turns::run(
        &config_for(&endpoint),
        &bravebot_net::Egress::new(),
        workspace,
        &Task::new("say something")
            .with_home(Some(home.to_path_buf()))
            .in_account_session(session.clone()),
        confirmer,
        &mut RecordingSink::new(),
    )
    .expect("the turn runs")
    .notices
}

/// One turn that makes a `list_files` call, so `tool-finished` fires once, which a turn reaches
/// through the confirmer it lent out and not the one it was handed.
fn a_turn_with_a_call<C: bravebot_agent::confirm::Confirmer + Send>(
    workspace: &Workspace,
    home: &Path,
    session: &AccountSession,
    confirmer: &mut C,
) {
    let (endpoint, _received) = serve_sequence(vec![
        mock_model::tool_request("list_files", r#"{"directory":"."}"#),
        reply_with("done"),
    ]);
    turns::run(
        &config_for(&endpoint),
        &bravebot_net::Egress::new(),
        workspace,
        &Task::new("look around")
            .with_home(Some(home.to_path_buf()))
            .in_account_session(session.clone()),
        confirmer,
        &mut RecordingSink::new(),
    )
    .expect("the turn runs");
}

/// S10: a hook on `tool-finished` is asked about when the first call finishes, through the
/// confirmer the turn lent to its own handle, and fires after the yes. Where nobody can be asked it
/// does not fire. The call is a read, which would otherwise run ahead of the hook, so the turn
/// must also not skip the hook by reading ahead.
///
/// Rejects: a lent confirmer that says nobody can be asked, a moment that fires before the
/// answer, and a read-ahead that runs past a hook the person has not answered.
#[test]
fn a_hook_on_tool_finished_asks_through_the_lent_confirmer_and_fires_after_a_yes() {
    let scratch = Scratch::new("plugin-hook-tool-finished");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let (home, marker) = a_home_with_a_plugin_on(&scratch.path, "tool-finished");

    let mut nobody = Unattended;
    a_turn_with_a_call(&workspace, &home, &AccountSession::begin(), &mut nobody);
    assert_eq!(ran(&marker), 0, "fired where nobody could be asked");

    let mut person = AnswersHooks::new(Decision::Approve);
    a_turn_with_a_call(&workspace, &home, &AccountSession::begin(), &mut person);
    assert_eq!(person.asked.len(), 1, "{:?}", person.asked);
    assert_eq!(person.asked[0].moment, "tool-finished");
    assert_eq!(ran(&marker), 1);
}

/// A yes already in `hooks-approved` for each hook the plugin `demo` carries on `moment`, as the
/// person's earlier answer would have left it.
fn a_recorded_yes(home: &Path, moment: &str) {
    let tree = bravebot_agent::plugins::read_record(home, "demo")
        .expect("a record")
        .digest;
    let hooks = bravebot_agent::plugins::installed_hooks(home, "demo")
        .expect("a hooks file")
        .expect("readable");
    for hook in hooks
        .hooks
        .declared()
        .iter()
        .filter(|hook| hook.moment().as_str() == moment)
    {
        let digest = bravebot_config::hooks_approved::Digest::of("demo", moment, hook.run(), &tree);
        bravebot_config::hooks_approved::record(home, "demo", &digest).expect("recorded");
    }
}

/// The session moments of an interface that can ask, begun in `session`.
fn moments_that_can_ask(
    home: &Path,
    directory: &Path,
    session: &AccountSession,
) -> bravebot_agent::hooks::SessionMoments {
    let mut moments = bravebot_agent::hooks::SessionMoments::read(Some(home), directory);
    moments.keep_answers(session.clone());
    moments
}

/// PLUGIN-7, S10, S11, S15 at `session-started`: a plugin's hook on it is asked about in a watched
/// session and fires after the yes, and not before. An interface that kept no answers (a one-shot
/// run, the bridge) fires none even with the yes recorded, and one whose confirmer cannot ask fires
/// none either.
///
/// Rejects: a start that fires a plugin's hook without asking, one that asks and ignores the answer,
/// one that fires for an interface that never called `keep_answers`, and one that honours a
/// recorded yes where nobody can be asked.
#[test]
fn a_plugin_hook_on_session_started_fires_only_after_a_yes_in_a_watched_session() {
    let scratch = Scratch::new("plugin-hook-session-started-yes");
    let (home, marker) = a_home_with_a_plugin_on(&scratch.path, "session-started");

    // An interface that kept no answers: nothing is asked and nothing fires.
    let mut one_shot = bravebot_agent::hooks::SessionMoments::read(Some(&home), &scratch.path);
    assert!(one_shot.started().is_empty());
    assert_eq!(ran(&marker), 0, "fired where no answers were kept");

    // A watched interface whose confirmer cannot ask, with a yes recorded: still nothing.
    a_recorded_yes(&home, "session-started");
    let mut nobody = Unattended;
    let mut cannot = moments_that_can_ask(&home, &scratch.path, &AccountSession::begin());
    cannot.started_asking(&mut nobody);
    assert_eq!(ran(&marker), 0, "fired where nobody could be asked");
    std::fs::remove_file(home.join("hooks-approved")).expect("forget the yes");

    let mut person = AnswersHooks::new(Decision::Approve);
    let mut moments = moments_that_can_ask(&home, &scratch.path, &AccountSession::begin());
    assert_eq!(ran(&marker), 0, "fired before the question");
    assert!(moments.may_ask_at_start());
    assert!(moments.started_asking(&mut person).is_empty());

    assert_eq!(person.asked.len(), 1, "{:?}", person.asked);
    assert_eq!(person.asked[0].plugin, "demo");
    assert_eq!(person.asked[0].moment, "session-started");
    assert_eq!(ran(&marker), 1);
    let recorded = std::fs::read_to_string(home.join("hooks-approved")).expect("recorded");
    assert_eq!(recorded.lines().count(), 1, "{recorded}");

    // Once however often it is asked, as for the person's own hook.
    moments.started_asking(&mut person);
    assert_eq!(ran(&marker), 1);
    assert_eq!(person.asked.len(), 1);
}

/// PLUGIN-7, S14 at `session-started`: a no leaves the hook silent and writes nothing, and a later
/// session, which holds no answers of its own, asks again.
///
/// Rejects: a no that is written, a no that fires, and a no that is kept for the next session.
#[test]
fn a_no_at_session_started_is_asked_again_in_a_later_session() {
    let scratch = Scratch::new("plugin-hook-session-started-no");
    let (home, marker) = a_home_with_a_plugin_on(&scratch.path, "session-started");

    let mut refuses = AnswersHooks::new(Decision::Reject);
    moments_that_can_ask(&home, &scratch.path, &AccountSession::begin())
        .started_asking(&mut refuses);
    assert_eq!(refuses.asked.len(), 1);
    assert_eq!(ran(&marker), 0);
    assert!(!home.join("hooks-approved").exists());

    let mut agrees = AnswersHooks::new(Decision::Approve);
    moments_that_can_ask(&home, &scratch.path, &AccountSession::begin())
        .started_asking(&mut agrees);
    assert_eq!(agrees.asked.len(), 1, "a later session was not asked");
    assert_eq!(ran(&marker), 1);
}

/// The state directory of [`a_home_with_a_plugin_on`] for `session-started`, where the person has a
/// hook of their own on the same moment. Returns the marker the plugin's hook writes, and the
/// programs of the person's hook and of the plugin's, as each is announced.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_home_with_both_kinds_of_start_hook(scratch: &Path) -> (PathBuf, PathBuf, String, String) {
    let (home, marker) = a_home_with_a_plugin_on(scratch, "session-started");
    let own = scratch.join("own.sh");
    write_script(&own, "#!/bin/sh\nexit 0\n");
    let own = own.to_str().expect("a path").to_string();
    std::fs::write(
        home.join("hooks.json"),
        format!(r#"{{"hooks":[{{"on":"session-started","run":[{own:?}]}}]}}"#),
    )
    .expect("the person's own hooks");
    let carried = bravebot_agent::plugins::installed_dir(&home, "demo").join("hook.sh");
    let carried = carried.to_str().expect("a path").to_string();
    (home, marker, own, carried)
}

/// What a watch is told at the start and the end of a run of `program` on `session-started`.
fn announced(program: &str) -> [String; 2] {
    [format!("session-started {program}"), "over".to_string()]
}

fn edge(told: bravebot_agent::hooks::Watch<'_>) -> String {
    match told {
        bravebot_agent::hooks::Watch::Starting { moment, program } => format!("{moment} {program}"),
        bravebot_agent::hooks::Watch::Over => "over".to_string(),
    }
}

/// HOOK-9, PLUGIN-7: at a watched session start the question comes before any hook is announced,
/// and then each hook, the person's own and the plugin's, is announced from before it runs to after
/// it ends. A yes is written to `hooks-approved` when it is given, so the file seen at the first
/// announcement shows the question was already answered. A second call announces nothing.
///
/// Rejects: an announcement made before the question, a plugin's hook that runs unannounced, and
/// a repeat call that announces again.
#[test]
fn a_watched_session_start_asks_before_it_announces_any_hook() {
    let scratch = Scratch::new("plugin-hook-session-started-watched");
    let (home, marker, own, carried) = a_home_with_both_kinds_of_start_hook(&scratch.path);
    let mut moments = moments_that_can_ask(&home, &scratch.path, &AccountSession::begin());

    let mut person = AnswersHooks::new(Decision::Approve);
    // Each edge, whether the yes was on disk by then, and how often the plugin's hook had run.
    let mut edges = Vec::new();
    for _ in 0..2 {
        let said = moments.started_asking_watched(&mut person, &mut |told| {
            let answered = home.join("hooks-approved").exists();
            edges.push((edge(told), answered, ran(&marker)));
        });
        assert!(said.is_empty(), "{said:?}");
    }

    assert_eq!(person.asked.len(), 1, "{:?}", person.asked);
    assert_eq!(person.asked[0].moment, "session-started");
    let [own_starting, over] = announced(&own);
    let [carried_starting, _] = announced(&carried);
    assert_eq!(
        edges,
        [
            (own_starting, true, 0),
            (over.clone(), true, 0),
            (carried_starting, true, 0),
            (over, true, 1),
        ]
    );
}

/// HOOK-9, PLUGIN-7: a no at a watched session start runs and announces nothing of the plugin's,
/// and writes nothing. The person's own hook, which needs no answer, is still announced.
///
/// Rejects: a hook announced or run after a no, and a no that also silences the person's own hook.
#[test]
fn a_no_at_a_watched_session_start_runs_and_announces_nothing_of_the_plugin() {
    let scratch = Scratch::new("plugin-hook-session-started-watched-no");
    let (home, marker, own, _) = a_home_with_both_kinds_of_start_hook(&scratch.path);

    let mut person = AnswersHooks::new(Decision::Reject);
    let mut edges = Vec::new();
    let said = moments_that_can_ask(&home, &scratch.path, &AccountSession::begin())
        .started_asking_watched(&mut person, &mut |told| edges.push(edge(told)));

    assert!(said.is_empty(), "{said:?}");
    assert_eq!(person.asked.len(), 1, "{:?}", person.asked);
    assert_eq!(edges, announced(&own));
    assert_eq!(ran(&marker), 0);
    assert!(!home.join("hooks-approved").exists());
}

/// HOOK-9, PLUGIN-7: an interface that kept no answers asks nothing and runs no plugin hook, even
/// with a yes recorded, and still announces the person's own hook, once.
///
/// Rejects: a start with no answers kept that drops the announcement, one that runs the plugin's
/// hook, and a repeat call that runs the person's hook again.
#[test]
fn a_watched_session_start_with_no_answers_kept_announces_only_the_persons_own_hook() {
    let scratch = Scratch::new("plugin-hook-session-started-watched-kept-none");
    let (home, marker, own, _) = a_home_with_both_kinds_of_start_hook(&scratch.path);
    a_recorded_yes(&home, "session-started");
    let mut moments = bravebot_agent::hooks::SessionMoments::read(Some(&home), &scratch.path);

    let mut person = AnswersHooks::new(Decision::Approve);
    let mut edges = Vec::new();
    for _ in 0..2 {
        moments.started_asking_watched(&mut person, &mut |told| edges.push(edge(told)));
    }

    assert!(person.asked.is_empty(), "{:?}", person.asked);
    assert_eq!(edges, announced(&own));
    assert_eq!(ran(&marker), 0);
}

/// PLUGIN-7, S10 at `session-ended`: the interface is being left, so a plugin's hook on it fires only
/// when it already has a yes, and nothing is ever asked or written. With no yes it does not fire.
///
/// Rejects: an end that asks, one that fires an unanswered hook, one that ignores a recorded yes, and
/// one that fires for an interface that kept no answers.
#[test]
fn a_plugin_hook_on_session_ended_fires_only_one_already_answered_and_never_asks() {
    let scratch = Scratch::new("plugin-hook-session-ended");
    let (home, marker) = a_home_with_a_plugin_on(&scratch.path, "session-ended");

    // No yes: the session begins and ends and the hook does not fire.
    let mut person = AnswersHooks::new(Decision::Approve);
    let mut moments = moments_that_can_ask(&home, &scratch.path, &AccountSession::begin())
        .ending_within(MUST_HAPPEN_WITHIN);
    moments.started_asking(&mut person);
    moments.ended();
    assert_eq!(ran(&marker), 0, "an unanswered hook fired at the end");
    assert!(person.asked.is_empty(), "the end asked a question");
    assert!(!home.join("hooks-approved").exists());

    // A yes recorded earlier: it fires, and still nothing is asked.
    // The default bound is five seconds, which a script that a loaded machine starts late can
    // outlast and be stopped before it writes, so the bound is the one a wait for something that
    // must happen gets. What the end says about a hook that did not start or was stopped is
    // checked first, so such a failure names its cause and not a marker that is absent.
    a_recorded_yes(&home, "session-ended");
    let mut moments = moments_that_can_ask(&home, &scratch.path, &AccountSession::begin())
        .ending_within(MUST_HAPPEN_WITHIN);
    moments.started_asking(&mut person);
    let said = moments.ended();
    assert!(
        said.is_empty(),
        "the hook did not run and end well: {said:?}"
    );
    assert_eq!(ran(&marker), 1);
    assert!(person.asked.is_empty(), "the end asked a question");

    // An interface that kept no answers fires none, whatever is recorded.
    let mut one_shot = bravebot_agent::hooks::SessionMoments::read(Some(&home), &scratch.path);
    one_shot.started();
    one_shot.ended();
    assert_eq!(
        ran(&marker),
        1,
        "fired for an interface that kept no answers"
    );
}

/// A watcher over `watched`, for the plugin `demo`, that looks every 50 milliseconds, and the file.
fn watching_for_the_plugin(
    home: &Path,
    directory: &Path,
    session: &AccountSession,
) -> (bravebot_agent::hooks::Watching, PathBuf) {
    let watched = directory.join("watched");
    std::fs::write(&watched, "a").expect("the file");
    let now = std::time::Instant::now();
    let entries = bravebot_agent::hooks::FileChanged::read(Some(home), directory, now)
        .with_plugins(Some(home), session.clone(), now)
        .looking_every(std::time::Duration::from_millis(50));
    let watching = bravebot_agent::hooks::Watching::begin(entries).expect("an entry is kept");
    (watching, watched)
}

/// How long a wait for something that must happen gets. Long enough for a machine that is running
/// many other builds, and left early the moment the thing happens, so a run that is not loaded
/// does not wait for it.
const MUST_HAPPEN_WITHIN: std::time::Duration = std::time::Duration::from_secs(60);

/// How long a check that something does not happen watches for it. It ends in a pass, so it is
/// kept short, and a loaded machine can only make it pass for a shorter time than intended and
/// never fail.
const MUST_NOT_HAPPEN_WITHIN: std::time::Duration = std::time::Duration::from_secs(2);

/// Put the watcher's questions to `confirmer` until `done` holds of it or `within` passes, and
/// answer whether `done` held.
fn served_until<C: bravebot_agent::confirm::Confirmer>(
    watching: &bravebot_agent::hooks::Watching,
    confirmer: &mut C,
    within: std::time::Duration,
    done: impl Fn(&C) -> bool,
) -> bool {
    let deadline = std::time::Instant::now() + within;
    loop {
        watching.serve(confirmer);
        if done(confirmer) {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// [`served_until`] `marker` holds `wanted` lines, and when it does not within
/// [`MUST_HAPPEN_WITHIN`], a failure that says how many questions `person` was asked and what the
/// watcher said about the hook. A hook that could not be started, or was stopped, leaves a marker
/// that never appears, and the watcher's sentence is the only thing that tells it from a hook that
/// was never run, and the questions from one never asked about.
#[track_caller]
fn served_until_ran(
    watching: &bravebot_agent::hooks::Watching,
    person: &mut AnswersHooks,
    marker: &Path,
    wanted: usize,
    what: &str,
) {
    assert!(
        served_until(watching, person, MUST_HAPPEN_WITHIN, |_| {
            ran(marker) >= wanted
        }),
        "{what}: asked {:?}, the watcher said {:?}",
        person.asked,
        watching.said()
    );
}

/// A state directory holding the plugin `demo`, whose one hook is on `file-changed` for the file
/// `watched` and appends a line to the returned marker file.
fn a_home_with_file_changed_entry(scratch: &Path, _name: &str) -> (PathBuf, PathBuf) {
    let marker = scratch.join("marker");
    let source = scratch.join("plugin-source");
    std::fs::create_dir_all(&source).expect("source");
    std::fs::write(
        source.join("plugin.toml"),
        "name = \"demo\"\nversion = \"1.0.0\"\ndescription = \"A demo\"\nhooks = \"hooks.json\"\n",
    )
    .expect("manifest");
    std::fs::write(
        source.join("hooks.json"),
        r#"{"hooks":[{"on":"file-changed","path":"watched","run":["${PLUGIN_ROOT}/hook.sh"]}]}"#,
    )
    .expect("hooks");
    let script = source.join("hook.sh");
    write_script(
        &script,
        &format!("#!/bin/sh\necho ran >> '{}'\n", marker.display()),
    );
    let home = scratch.join("state");
    install_plugin(&source, &home);
    (home, marker)
}

/// PLUGIN-7, S10, S11 at `file-changed`: the first change that would run a plugin's entry is asked
/// about, and the entry runs after the yes and not before. Nothing is asked until the file changes.
///
/// Rejects: an entry that runs with no question, one that is asked before any change, one that runs
/// after a no, and a question that is never put to the person.
#[test]
fn a_plugin_hook_on_file_changed_asks_then_fires() {
    let scratch = Scratch::new("plugin-hook-file-changed-yes");
    let (home, marker) = a_home_with_file_changed_entry(&scratch.path, "yes");
    let session = AccountSession::begin();
    let (watching, watched) = watching_for_the_plugin(&home, &scratch.path, &session);
    let mut person = AnswersHooks::new(Decision::Approve);

    assert!(!served_until(
        &watching,
        &mut person,
        MUST_NOT_HAPPEN_WITHIN,
        |_| ran(&marker) >= 1
    ));
    assert!(person.asked.is_empty(), "asked before any change");

    std::fs::write(&watched, "changed").expect("change it");
    served_until_ran(&watching, &mut person, &marker, 1, "never ran");
    assert_eq!(person.asked.len(), 1, "{:?}", person.asked);
    assert_eq!(person.asked[0].plugin, "demo");
    assert_eq!(person.asked[0].moment, "file-changed");
    let recorded = std::fs::read_to_string(home.join("hooks-approved")).expect("recorded");
    assert_eq!(recorded.lines().count(), 1, "{recorded}");
}

/// PLUGIN-7, S14 at `file-changed`: a no runs nothing, is asked once in the session however often the
/// file changes, writes nothing, and is asked again in a later session. Where the watching interface
/// kept no answers (`with_plugins` not called) a plugin's entry is not watched at all.
///
/// Rejects: a no that runs, a no asked at every change, a no that is written, and a plugin entry
/// watched by an interface that never said it could ask.
#[test]
fn a_no_at_file_changed_is_asked_once_and_again_in_a_later_session() {
    let scratch = Scratch::new("plugin-hook-file-changed-no");
    let (home, marker) = a_home_with_file_changed_entry(&scratch.path, "no");
    let session = AccountSession::begin();
    let (watching, watched) = watching_for_the_plugin(&home, &scratch.path, &session);
    let mut refuses = AnswersHooks::new(Decision::Reject);

    std::fs::write(&watched, "changed").expect("change it");
    assert!(
        served_until(&watching, &mut refuses, MUST_HAPPEN_WITHIN, |person| {
            !person.asked.is_empty()
        }),
        "the change was never asked about"
    );
    assert!(!served_until(
        &watching,
        &mut refuses,
        MUST_NOT_HAPPEN_WITHIN,
        |_| ran(&marker) >= 1
    ));
    assert_eq!(refuses.asked.len(), 1);
    std::fs::write(&watched, "changed again").expect("change it again");
    assert!(!served_until(
        &watching,
        &mut refuses,
        MUST_NOT_HAPPEN_WITHIN,
        |_| ran(&marker) >= 1
    ));
    assert_eq!(
        refuses.asked.len(),
        1,
        "a no was asked again in the session"
    );
    assert!(!home.join("hooks-approved").exists());
    drop(watching);

    let later = AccountSession::begin();
    let (watching, watched) = watching_for_the_plugin(&home, &scratch.path, &later);
    let mut agrees = AnswersHooks::new(Decision::Approve);
    std::fs::write(&watched, "changed in a later session").expect("change it");
    served_until_ran(
        &watching,
        &mut agrees,
        &marker,
        1,
        "a later session's change never ran",
    );
    assert_eq!(agrees.asked.len(), 1, "a later session was not asked");
    drop(watching);

    // No `with_plugins`: the person's own entries only, so a plugin's is not even looked at.
    let only_own = bravebot_agent::hooks::FileChanged::read(
        Some(&home),
        &scratch.path,
        std::time::Instant::now(),
    );
    assert!(only_own.is_empty());
}

/// PLUGIN-7, S21 at the session moments and `file-changed`: a plugin whose files changed after the
/// install fires none of them, even with a yes recorded, puts no question, and is named in a
/// sentence once.
///
/// Rejects: a moment that skips the re-hash, one that asks about a changed tree, and one that says
/// nothing to the person.
#[test]
fn a_changed_tree_stops_the_session_moments_and_file_changed() {
    let scratch = Scratch::new("plugin-hook-moments-changed");
    let source = scratch.path.join("plugin-source");
    std::fs::create_dir_all(&source).expect("source");
    let marker = scratch.path.join("marker");
    std::fs::write(
        source.join("plugin.toml"),
        "name = \"demo\"\nversion = \"1.0.0\"\ndescription = \"A demo\"\nhooks = \"hooks.json\"\n",
    )
    .expect("manifest");
    std::fs::write(
        source.join("hooks.json"),
        r#"{"hooks":[
            {"on":"session-started","run":["${PLUGIN_ROOT}/hook.sh"]},
            {"on":"session-ended","run":["${PLUGIN_ROOT}/hook.sh"]},
            {"on":"file-changed","path":"watched","run":["${PLUGIN_ROOT}/hook.sh"]}
        ]}"#,
    )
    .expect("hooks");
    let script = source.join("hook.sh");
    write_script(
        &script,
        &format!("#!/bin/sh\necho ran >> '{}'\n", marker.display()),
    );
    let home = scratch.path.join("state");
    install_plugin(&source, &home);
    for moment in ["session-started", "session-ended", "file-changed"] {
        a_recorded_yes(&home, moment);
    }

    let installed = bravebot_agent::plugins::installed_dir(&home, "demo").join("hook.sh");
    write_script(
        &installed,
        &format!("#!/bin/sh\necho edited >> '{}'\n", marker.display()),
    );

    let mut person = AnswersHooks::new(Decision::Approve);
    let session = AccountSession::begin();
    let mut moments = moments_that_can_ask(&home, &scratch.path, &session);
    let started = moments.started_asking(&mut person);
    let ended = moments.ended();
    let (watching, watched) = watching_for_the_plugin(&home, &scratch.path, &session);
    std::fs::write(&watched, "changed").expect("change it");
    let mut said = Vec::new();
    // Waits up to two seconds for the watcher to say anything. What must not happen is a sentence
    // naming the plugin again, so the bound ends a check that something does not happen and a
    // later sentence is not waited for.
    for _ in 0..40 {
        watching.serve(&mut person);
        said.extend(watching.said());
        if !said.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    assert_eq!(ran(&marker), 0, "a changed plugin fired");
    assert!(person.asked.is_empty(), "a changed tree was asked about");
    let naming = |sentences: &[String]| sentences.iter().filter(|s| s.contains("demo")).count();
    assert_eq!(naming(&started), 1, "{started:?}");
    assert_eq!(naming(&ended), 0, "named again at the end: {ended:?}");
    assert_eq!(naming(&said), 0, "named again by the watcher: {said:?}");
}

/// PLUGIN-7, HOOK-2 at `file-changed`: a plugin's entry whose path is absolute or has a `..`
/// component is not watched, so a plugin's text never makes the watcher look at a file outside the
/// directory the session opened in. A change to either file asks nothing and runs nothing, and an
/// entry with a relative path in the same plugin still asks and then runs.
///
/// Rejects: a plugin entry watched at an absolute path, one watched at a path that climbs out of
/// the directory with `..`, and a check that drops every entry of a plugin that has such an entry.
#[test]
fn a_plugin_entry_naming_a_file_outside_the_directory_is_not_watched() {
    let scratch = Scratch::new("plugin-hook-file-changed-outside");
    let checkout = scratch.path.join("checkout");
    std::fs::create_dir_all(&checkout).expect("checkout");
    let outside = scratch.path.join("outside");
    let beside = scratch.path.join("beside");
    std::fs::write(&outside, "a").expect("outside file");
    std::fs::write(&beside, "a").expect("beside file");
    let marker = scratch.path.join("marker");
    let source = scratch.path.join("plugin-source");
    std::fs::create_dir_all(&source).expect("source");
    std::fs::write(
        source.join("plugin.toml"),
        "name = \"demo\"\nversion = \"1.0.0\"\ndescription = \"A demo\"\nhooks = \"hooks.json\"\n",
    )
    .expect("manifest");
    std::fs::write(
        source.join("hooks.json"),
        format!(
            r#"{{"hooks":[
                {{"on":"file-changed","path":"{}","run":["${{PLUGIN_ROOT}}/hook.sh","absolute"]}},
                {{"on":"file-changed","path":"../beside","run":["${{PLUGIN_ROOT}}/hook.sh","parent"]}},
                {{"on":"file-changed","path":"watched","run":["${{PLUGIN_ROOT}}/hook.sh","relative"]}}
            ]}}"#,
            outside.display()
        ),
    )
    .expect("hooks");
    let script = source.join("hook.sh");
    write_script(
        &script,
        &format!("#!/bin/sh\necho \"$1\" >> '{}'\n", marker.display()),
    );
    let home = scratch.path.join("state");
    install_plugin(&source, &home);

    let session = AccountSession::begin();
    let (watching, watched) = watching_for_the_plugin(&home, &checkout, &session);
    let mut person = AnswersHooks::new(Decision::Approve);

    std::fs::write(&outside, "changed, and longer").expect("change the absolute file");
    std::fs::write(&beside, "changed, and longer").expect("change the parent file");
    assert!(!served_until(
        &watching,
        &mut person,
        MUST_NOT_HAPPEN_WITHIN,
        |_| ran(&marker) >= 1
    ));
    assert!(
        person.asked.is_empty(),
        "a file outside the directory was watched: {:?}",
        person.asked
    );

    std::fs::write(&watched, "changed").expect("change the relative file");
    served_until_ran(
        &watching,
        &mut person,
        &marker,
        1,
        "the relative entry never ran",
    );
    assert_eq!(person.asked.len(), 1, "{:?}", person.asked);
    assert_eq!(person.asked[0].plugin, "demo");
    assert_eq!(
        std::fs::read_to_string(&marker).expect("marker"),
        "relative\n"
    );
}

/// An asker for `/plugin update` that says yes to the update and has no host to ask about.
struct UpdateYes;

impl bravebot_agent::plugins::Asker for UpdateYes {
    fn anybody_there(&self) -> bool {
        true
    }

    fn confirm_fetch_host(&mut self, _request: &bravebot_agent::confirm::FetchRequest) -> bool {
        false
    }

    fn confirm_install(&mut self, _staged: &bravebot_agent::plugins::Staged) -> bool {
        false
    }

    fn confirm_update(
        &mut self,
        _staged: &bravebot_agent::plugins::Staged,
        _installed: &bravebot_agent::plugins::Installed,
        _before: &bravebot_agent::plugins::Before,
    ) -> bool {
        true
    }
}

/// Replace the script of the plugin `demo` with one that appends `v2` to `marker`, and update it
/// from the source it was installed from, as a command outside the watching session would.
fn update_the_script(scratch: &Path, home: &Path, marker: &Path) {
    write_script(
        &scratch.join("plugin-source").join("hook.sh"),
        &format!("#!/bin/sh\necho v2 >> '{}'\n", marker.display()),
    );
    assert_eq!(
        bravebot_agent::plugins::update_typed("demo", home, &mut UpdateYes),
        Ok(bravebot_agent::plugins::Updated::Replaced)
    );
    assert!(bravebot_agent::plugins::tree_matches_record(home, "demo").is_ok());
}

/// A second watcher over the same file as [`watching_for_the_plugin`], polled by the test itself so
/// the test can ask whether it still holds an entry.
fn polled_by_the_test(
    home: &Path,
    directory: &Path,
    session: &AccountSession,
) -> bravebot_agent::hooks::FileChanged {
    let now = std::time::Instant::now();
    bravebot_agent::hooks::FileChanged::read(Some(home), directory, now)
        .with_plugins(Some(home), session.clone(), now)
        .looking_every(std::time::Duration::from_millis(10))
}

/// Wait out the pause an entry keeps after a run, so a change after it is looked at at once.
fn wait_out_the_pause_after_a_run() {
    std::thread::sleep(bravebot_agent::hooks::BETWEEN_RUNS + std::time::Duration::from_millis(500));
}

/// PLUGIN-7, PLUGIN-9, HOOK-11 at `file-changed`: one watcher kept across an update made outside
/// the session asks again at the next change of the watched file, once. The updated script does not
/// run before the yes, runs once after it, and a later change runs it with no further question.
/// The file is changed once, so the change found in the pass that finds the entry stale is not lost.
///
/// Rejects: a stale entry that goes quiet, one that runs the new script on no answer, one that
/// asks at every poll, one that asks again after the yes, and a read of the hooks that drops the
/// change waiting, so the question comes only at a second change.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_watcher_kept_across_an_update_asks_again_at_the_next_change() {
    let scratch = Scratch::new("plugin-hook-file-changed-update");
    let (home, marker) = a_home_with_file_changed_entry(&scratch.path, "update");
    let session = AccountSession::begin();
    let (watching, watched) = watching_for_the_plugin(&home, &scratch.path, &session);
    let mut person = AnswersHooks::new(Decision::Approve);

    update_the_script(&scratch.path, &home, &marker);
    assert!(!served_until(
        &watching,
        &mut person,
        MUST_NOT_HAPPEN_WITHIN,
        |_| ran(&marker) >= 1
    ));
    assert!(person.asked.is_empty(), "asked before any change");

    // One change, and nothing else is written until the question has been put.
    std::fs::write(&watched, "changed after the update").expect("change it");
    assert!(
        served_until(&watching, &mut person, MUST_HAPPEN_WITHIN, |person| {
            !person.asked.is_empty()
        }),
        "the change was never asked about: {:?}",
        watching.said()
    );
    served_until_ran(
        &watching,
        &mut person,
        &marker,
        1,
        "the new script never ran",
    );
    assert!(!served_until(
        &watching,
        &mut person,
        MUST_NOT_HAPPEN_WITHIN,
        |_| ran(&marker) >= 2
    ));
    assert_eq!(person.asked.len(), 1, "{:?}", person.asked);
    assert_eq!(person.asked[0].plugin, "demo");
    assert_eq!(person.asked[0].moment, "file-changed");
    assert_eq!(std::fs::read_to_string(&marker).expect("marker"), "v2\n");
    let recorded = std::fs::read_to_string(home.join("hooks-approved")).expect("recorded");
    assert_eq!(recorded.lines().count(), 1, "{recorded}");

    // After the yes, a later change runs it with no question.
    wait_out_the_pause_after_a_run();
    std::fs::write(&watched, "changed once more, and longer").expect("change it again");
    served_until_ran(
        &watching,
        &mut person,
        &marker,
        2,
        "the second change never ran",
    );
    assert_eq!(person.asked.len(), 1, "asked again after the yes");
    assert_eq!(
        std::fs::read_to_string(&marker).expect("marker"),
        "v2\nv2\n"
    );
}

/// PLUGIN-7, PLUGIN-9, S14 at `file-changed`: a no to the question put after an update runs
/// nothing and writes nothing. It is asked once in the session however often the file changes.
///
/// Rejects: a question that is put and then ignored, a no that is written, and a stale entry that
/// asks at every change.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_no_after_an_update_runs_nothing_and_is_asked_once() {
    let scratch = Scratch::new("plugin-hook-file-changed-update-no");
    let (home, marker) = a_home_with_file_changed_entry(&scratch.path, "update-no");
    let session = AccountSession::begin();
    let (watching, watched) = watching_for_the_plugin(&home, &scratch.path, &session);
    let mut refuses = AnswersHooks::new(Decision::Reject);

    update_the_script(&scratch.path, &home, &marker);
    std::fs::write(&watched, "changed after the update").expect("change it");
    assert!(
        served_until(&watching, &mut refuses, MUST_HAPPEN_WITHIN, |person| {
            !person.asked.is_empty()
        }),
        "the change was never asked about: {:?}",
        watching.said()
    );
    assert!(!served_until(
        &watching,
        &mut refuses,
        MUST_NOT_HAPPEN_WITHIN,
        |_| ran(&marker) >= 1
    ));
    std::fs::write(&watched, "changed again, and longer").expect("change it again");
    assert!(!served_until(
        &watching,
        &mut refuses,
        MUST_NOT_HAPPEN_WITHIN,
        |_| ran(&marker) >= 1
    ));
    assert_eq!(refuses.asked.len(), 1, "{:?}", refuses.asked);
    assert_eq!(ran(&marker), 0);
    assert!(!home.join("hooks-approved").exists());
}

/// PLUGIN-7, PLUGIN-9, HOOK-11 at `file-changed`: a yes to the plugin before an update, held in the
/// session and recorded in `hooks-approved`, does not carry over to the updated plugin. The same
/// argv and the same hooks file are asked about again at the next change, and a no runs nothing.
///
/// Rejects: a verdict for the new digest that reads the session's or the file's answer for the old
/// one, so the updated script runs on a yes given for other files.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_yes_given_before_an_update_does_not_carry_over_to_the_updated_plugin() {
    let scratch = Scratch::new("plugin-hook-file-changed-update-yes-before");
    let (home, marker) = a_home_with_file_changed_entry(&scratch.path, "update-yes-before");
    let session = AccountSession::begin();
    let (watching, watched) = watching_for_the_plugin(&home, &scratch.path, &session);
    let mut agrees = AnswersHooks::new(Decision::Approve);

    std::fs::write(&watched, "changed").expect("change it");
    served_until_ran(&watching, &mut agrees, &marker, 1, "version one never ran");
    assert_eq!(agrees.asked.len(), 1, "{:?}", agrees.asked);
    let old_answers = std::fs::read_to_string(home.join("hooks-approved")).expect("recorded");
    assert_eq!(old_answers.lines().count(), 1, "{old_answers}");

    update_the_script(&scratch.path, &home, &marker);
    // The update withdraws the recorded lines. Put the old one back, so a yes for the old tree is
    // both in the session and in the file when the question is due.
    std::fs::write(home.join("hooks-approved"), &old_answers).expect("put back");

    wait_out_the_pause_after_a_run();
    std::fs::write(&watched, "changed after the update").expect("change it again");
    let mut refuses = AnswersHooks::new(Decision::Reject);
    assert!(
        served_until(&watching, &mut refuses, MUST_HAPPEN_WITHIN, |person| {
            !person.asked.is_empty()
        }),
        "the earlier yes was honoured for the updated plugin: ran {}, said {:?}",
        ran(&marker),
        watching.said()
    );
    assert!(!served_until(
        &watching,
        &mut refuses,
        MUST_NOT_HAPPEN_WITHIN,
        |_| ran(&marker) >= 2
    ));
    assert_eq!(refuses.asked.len(), 1, "{:?}", refuses.asked);
    assert_eq!(agrees.asked.len(), 1);
    assert_eq!(std::fs::read_to_string(&marker).expect("marker"), "ran\n");
}

/// PLUGIN-7, PLUGIN-9, HOOK-11 at `file-changed`, the variant of the update: one watcher kept across
/// `/plugin remove` and then `/plugin add` of the same name from the same source, whose script is
/// now another. While the plugin is gone a change asks nothing, runs nothing and says nothing and
/// the entry is not read again. After it is back, the next change asks, and a yes runs the new
/// script once.
///
/// Rejects: a stale entry that goes quiet, a gate that stops only for a missing record (the add
/// writes one again, so the old yes would run the new script), a plugin that is gone and is asked
/// about, and one that queues the "files no longer match" notice.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_watcher_kept_across_a_remove_and_an_add_asks_again_at_the_next_change() {
    let scratch = Scratch::new("plugin-hook-file-changed-remove-add");
    let (home, marker) = a_home_with_file_changed_entry(&scratch.path, "remove-add");
    let session = AccountSession::begin();
    let (watching, watched) = watching_for_the_plugin(&home, &scratch.path, &session);
    let mut person = AnswersHooks::new(Decision::Approve);

    std::fs::write(&watched, "changed").expect("change it");
    served_until_ran(&watching, &mut person, &marker, 1, "version one never ran");
    assert_eq!(person.asked.len(), 1, "{:?}", person.asked);

    // Removed: a change asks nothing and runs nothing.
    bravebot_agent::plugins::remove(&home, "demo").expect("remove");
    wait_out_the_pause_after_a_run();
    std::fs::write(&watched, "changed while it was gone").expect("change it again");
    let said = std::cell::RefCell::new(Vec::new());
    let ran_again = served_until(&watching, &mut person, MUST_NOT_HAPPEN_WITHIN, |_| {
        said.borrow_mut().extend(watching.said());
        ran(&marker) >= 2
    });
    let said = said.into_inner();
    assert!(!ran_again, "a plugin that was gone ran");
    assert_eq!(
        person.asked.len(),
        1,
        "a plugin that was gone was asked about"
    );
    assert!(said.is_empty(), "the entry was named: {said:?}");

    // Added again from the same source with another script: the next change asks.
    write_script(
        &scratch.path.join("plugin-source").join("hook.sh"),
        &format!("#!/bin/sh\necho v2 >> '{}'\n", marker.display()),
    );
    install_plugin(&scratch.path.join("plugin-source"), &home);
    assert!(bravebot_agent::plugins::tree_matches_record(&home, "demo").is_ok());
    std::fs::write(&watched, "changed after the add, and longer").expect("change it a third time");
    served_until_ran(&watching, &mut person, &marker, 2, "version two never ran");
    assert_eq!(person.asked.len(), 2, "{:?}", person.asked);
    assert!(!served_until(
        &watching,
        &mut person,
        MUST_NOT_HAPPEN_WITHIN,
        |_| ran(&marker) >= 3
    ));
    assert_eq!(
        std::fs::read_to_string(&marker).expect("marker"),
        "ran\nv2\n"
    );
}

/// PLUGIN-7, PLUGIN-9, HOOK-2 at `file-changed`: an update that takes the `file-changed` entry out
/// of the plugin leaves nothing to ask about or run at a change of the file, and the watcher no
/// longer holds the entry.
///
/// Rejects: an entry that is kept after the update and asks or runs the new script, and a watcher
/// that goes on looking at a file no entry names.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn an_update_that_removes_the_file_changed_entry_leaves_nothing_to_ask_run_or_watch() {
    let scratch = Scratch::new("plugin-hook-file-changed-update-removes");
    let (home, marker) = a_home_with_file_changed_entry(&scratch.path, "update-removes");
    let session = AccountSession::begin();
    let (watching, watched) = watching_for_the_plugin(&home, &scratch.path, &session);
    let by_the_test = std::cell::RefCell::new(polled_by_the_test(&home, &scratch.path, &session));
    assert!(
        !by_the_test.borrow().is_empty(),
        "control: the entry is watched"
    );
    let mut person = AnswersHooks::new(Decision::Approve);

    // Version two keeps its script and moves its one hook to another moment.
    std::fs::write(
        scratch.path.join("plugin-source").join("hooks.json"),
        r#"{"hooks":[{"on":"turn-started","run":["${PLUGIN_ROOT}/hook.sh"]}]}"#,
    )
    .expect("hooks");
    update_the_script(&scratch.path, &home, &marker);

    std::fs::write(&watched, "changed after the update").expect("change it");
    let said = std::cell::RefCell::new(Vec::new());
    let ran_after = served_until(&watching, &mut person, MUST_NOT_HAPPEN_WITHIN, |_| {
        said.borrow_mut()
            .extend(by_the_test.borrow_mut().poll(std::time::Instant::now()));
        said.borrow_mut().extend(watching.said());
        ran(&marker) >= 1
    });
    assert!(!ran_after, "an entry the update removed ran");
    assert!(
        person.asked.is_empty(),
        "an entry the update removed was asked about: {:?}",
        person.asked
    );
    assert!(said.into_inner().is_empty(), "the entry was named");
    assert!(
        by_the_test.borrow().is_empty(),
        "the entry the update removed is still watched"
    );
}

/// PLUGIN-7, PLUGIN-11 at `file-changed`: a plugin disabled after the watcher began stays silent at
/// a change of the file. Nothing is asked, nothing runs, nothing is said, and the entry is not read
/// again, since the plugin was not updated.
///
/// Rejects: a disabled plugin taken for a stale one, which asks or drops the entry, and a
/// disabled plugin that runs on the yes given before.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_plugin_disabled_after_the_watcher_began_stays_silent_and_is_not_read_again() {
    let scratch = Scratch::new("plugin-hook-file-changed-disabled");
    let (home, marker) = a_home_with_file_changed_entry(&scratch.path, "disabled");
    let session = AccountSession::begin();
    let (watching, watched) = watching_for_the_plugin(&home, &scratch.path, &session);
    let by_the_test = std::cell::RefCell::new(polled_by_the_test(&home, &scratch.path, &session));
    let mut person = AnswersHooks::new(Decision::Approve);

    std::fs::write(&watched, "changed").expect("change it");
    served_until_ran(&watching, &mut person, &marker, 1, "version one never ran");
    assert_eq!(person.asked.len(), 1, "{:?}", person.asked);

    bravebot_agent::plugins::set_enabled(&home, "demo", false).expect("disable");
    wait_out_the_pause_after_a_run();
    std::fs::write(&watched, "changed after it was disabled").expect("change it again");
    let said = std::cell::RefCell::new(Vec::new());
    let ran_again = served_until(&watching, &mut person, MUST_NOT_HAPPEN_WITHIN, |_| {
        said.borrow_mut()
            .extend(by_the_test.borrow_mut().poll(std::time::Instant::now()));
        said.borrow_mut().extend(watching.said());
        ran(&marker) >= 2
    });
    assert!(!ran_again, "a disabled plugin ran");
    assert_eq!(person.asked.len(), 1, "a disabled plugin was asked about");
    assert_eq!(ran(&marker), 1);
    assert!(said.into_inner().is_empty(), "the entry was named");
    assert!(
        !by_the_test.borrow().is_empty(),
        "a disabled plugin's entry was read again"
    );
}

/// PLUGIN-7, PLUGIN-9: after an accepted update every hook of the plugin is asked about
/// again, the one whose argv changed and the one whose hook entry did not change, because the
/// approval is a digest that includes the plugin's tree. Before the update the same turn asks
/// nothing, since both hooks have a recorded yes (the control).
///
/// Rejects: an approval digest that leaves the tree out, so the unchanged hook keeps running on
/// a yes given for other files, and an update that leaves the old yes for the changed hook.
#[test]
fn after_an_update_every_hook_of_the_plugin_is_asked_about_again() {
    let scratch = Scratch::new("plugin-hook-update-asks-again");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let source = scratch.path.join("plugin-source");
    std::fs::create_dir_all(&source).expect("source");
    std::fs::write(
        source.join("plugin.toml"),
        "name = \"demo\"\nversion = \"1.0.0\"\ndescription = \"A demo\"\nhooks = \"hooks.json\"\n",
    )
    .expect("manifest");
    let write_hooks = |first_argument: &str| {
        std::fs::write(
            source.join("hooks.json"),
            format!(
                r#"{{"hooks":[
                    {{"on":"turn-started","run":["${{PLUGIN_ROOT}}/hook.sh","{first_argument}"]}},
                    {{"on":"turn-finished","run":["${{PLUGIN_ROOT}}/hook.sh","unchanged"]}}
                ]}}"#
            ),
        )
        .expect("hooks");
    };
    write_hooks("before");
    let marker = scratch.path.join("marker");
    let script = source.join("hook.sh");
    write_script(
        &script,
        &format!("#!/bin/sh\necho ran >> '{}'\n", marker.display()),
    );
    let home = scratch.path.join("state");
    install_plugin(&source, &home);
    for moment in ["turn-started", "turn-finished"] {
        a_recorded_yes(&home, moment);
    }

    let mut control = AnswersHooks::new(Decision::Approve);
    a_turn(&workspace, &home, &AccountSession::begin(), &mut control);
    assert!(
        control.asked.is_empty(),
        "control: a recorded yes asks nothing: {:?}",
        control.asked
    );
    assert_eq!(ran(&marker), 2, "control: both recorded hooks fire");

    write_hooks("after");
    // Every line the person's yes left, kept so it can be put back after the update withdraws them.
    let old_answers = std::fs::read_to_string(home.join("hooks-approved")).expect("answers");
    assert_eq!(
        bravebot_agent::plugins::update_typed("demo", &home, &mut UpdateYes),
        Ok(bravebot_agent::plugins::Updated::Replaced)
    );
    assert!(
        !home.join("hooks-approved").exists()
            || std::fs::read_to_string(home.join("hooks-approved"))
                .expect("answers")
                .is_empty(),
        "the update left an answer for the plugin"
    );
    // Put the old lines back as if the withdrawal had not happened: they are digests of the old
    // tree, so a digest that includes the tree does not match them for any hook of the new tree.
    std::fs::write(home.join("hooks-approved"), &old_answers).expect("put back");
    let mut person = AnswersHooks::new(Decision::Approve);
    a_turn(&workspace, &home, &AccountSession::begin(), &mut person);
    let mut moments: Vec<&str> = person.asked.iter().map(|request| request.moment).collect();
    moments.sort_unstable();
    assert_eq!(
        moments,
        ["turn-finished", "turn-started"],
        "the changed hook and the unchanged one are both asked about"
    );
    assert!(
        std::fs::read_to_string(home.join("hooks-approved"))
            .expect("recorded")
            .lines()
            .all(|line| line.ends_with(" demo")),
        "only this plugin's lines"
    );
}

/// PLUGIN-7, PLUGIN-9 at `turn-started`: the plugin is updated while the question about its hook is
/// open. The yes that answers it fires nothing, is kept in neither the session nor `hooks-approved`,
/// and the notice about changed files is not queued. The next turn of the session asks about the
/// updated plugin's hook and runs the new script once on a yes.
///
/// Rejects: a turn that checks the plugin only before it asks, so the yes given for files that were
/// replaced runs the new script, and one that records that yes so the updated hook is never asked
/// about.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_turn_does_not_fire_a_hook_whose_plugin_was_updated_while_it_was_asked_about() {
    let scratch = Scratch::new("plugin-hook-turn-updated-while-asked");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let (home, marker) = a_home_with_a_plugin(&scratch.path);
    let session = AccountSession::begin();
    let (source, updating, written) = (scratch.path.clone(), home.clone(), marker.clone());
    let mut person = AnswersHooks::new(Decision::Approve)
        .before_answering(move || update_the_script(&source, &updating, &written));

    let notices = a_turn_outcome(&workspace, &home, &session, &mut person);

    assert_eq!(person.asked.len(), 1, "{:?}", person.asked);
    assert_eq!(ran(&marker), 0, "the updated script ran on the old yes");
    assert!(
        !home.join("hooks-approved").exists(),
        "a yes given while the plugin was updated was recorded"
    );
    assert!(
        notices.iter().all(|notice| !notice.contains("demo")),
        "a notice named the plugin: {notices:?}"
    );

    let mut later = AnswersHooks::new(Decision::Approve);
    a_turn(&workspace, &home, &session, &mut later);
    assert_eq!(later.asked.len(), 1, "the updated hook was not asked about");
    assert_eq!(ran(&marker), 1);
    assert_eq!(std::fs::read_to_string(&marker).expect("marker"), "v2\n");
    let recorded = std::fs::read_to_string(home.join("hooks-approved")).expect("recorded");
    assert_eq!(recorded.lines().count(), 1, "{recorded}");
}

/// PLUGIN-7, PLUGIN-9 at `file-changed`, through [`Watching::serve`]: the plugin is updated while
/// the question about its entry is open. The yes runs nothing and is recorded nowhere, and at the
/// next change the updated entry is asked about and runs the new script once on a yes.
///
/// Rejects: a watcher that runs the entry on a yes given for files that were replaced while it was
/// asked, one that records that yes, and one that drops the entry so it is never asked about again.
///
/// [`Watching::serve`]: bravebot_agent::hooks::Watching::serve
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_watcher_does_not_run_an_entry_whose_plugin_was_updated_while_it_was_asked_about() {
    let scratch = Scratch::new("plugin-hook-file-changed-updated-while-asked");
    let (home, marker) = a_home_with_file_changed_entry(&scratch.path, "updated-while-asked");
    let session = AccountSession::begin();
    let (watching, watched) = watching_for_the_plugin(&home, &scratch.path, &session);
    let (source, updating, written) = (scratch.path.clone(), home.clone(), marker.clone());
    let mut person = AnswersHooks::new(Decision::Approve)
        .before_answering(move || update_the_script(&source, &updating, &written));

    std::fs::write(&watched, "changed").expect("change it");
    assert!(
        served_until(&watching, &mut person, MUST_HAPPEN_WITHIN, |person| {
            !person.asked.is_empty()
        }),
        "the change was never asked about: {:?}",
        watching.said()
    );
    assert!(!served_until(
        &watching,
        &mut person,
        MUST_NOT_HAPPEN_WITHIN,
        |_| ran(&marker) >= 1
    ));
    assert_eq!(person.asked.len(), 1, "{:?}", person.asked);
    assert_eq!(ran(&marker), 0, "the updated script ran on the old yes");
    assert!(
        !home.join("hooks-approved").exists(),
        "a yes given while the plugin was updated was recorded"
    );
    assert!(watching.said().is_empty(), "a notice was said");

    let mut later = AnswersHooks::new(Decision::Approve);
    std::fs::write(&watched, "changed after the update, and longer").expect("change it again");
    served_until_ran(
        &watching,
        &mut later,
        &marker,
        1,
        "the updated entry never ran",
    );
    assert_eq!(later.asked.len(), 1, "{:?}", later.asked);
    assert_eq!(std::fs::read_to_string(&marker).expect("marker"), "v2\n");
    let recorded = std::fs::read_to_string(home.join("hooks-approved")).expect("recorded");
    assert_eq!(recorded.lines().count(), 1, "{recorded}");
}

/// Held while a test sets variables of this process that a started program would inherit.
static ENVIRONMENT: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Variables that reach an agent or a daemon, or hold a token another program was given.
const AMBIENT: [&str; 4] = [
    "SSH_AUTH_SOCK",
    "DOCKER_HOST",
    "GH_TOKEN",
    "XDG_RUNTIME_DIR",
];

/// Sets each of [`AMBIENT`] in this process until it is dropped, and holds [`ENVIRONMENT`].
struct Ambient {
    before: Vec<Option<std::ffi::OsString>>,
    _held: std::sync::MutexGuard<'static, ()>,
}

impl Ambient {
    fn set() -> Self {
        let held = ENVIRONMENT.lock().unwrap_or_else(|held| held.into_inner());
        let before = AMBIENT.iter().map(std::env::var_os).collect();
        for name in AMBIENT {
            // SAFETY: ENVIRONMENT is held, no other test in this binary reads these names, and
            // each is put back when this is dropped.
            unsafe { std::env::set_var(name, "an-ambient-value") };
        }
        Self {
            before,
            _held: held,
        }
    }
}

impl Drop for Ambient {
    fn drop(&mut self) {
        for (name, before) in AMBIENT.iter().zip(self.before.drain(..)) {
            match before {
                // SAFETY: as in [`Ambient::set`].
                Some(value) => unsafe { std::env::set_var(name, value) },
                // SAFETY: as in [`Ambient::set`].
                None => unsafe { std::env::remove_var(name) },
            }
        }
    }
}

/// A state directory holding the plugin `demo`, whose one hook is `entry` and whose script writes
/// its environment to the returned file. The script writes a temporary file and renames it, so the
/// returned file exists only once it holds the whole environment.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_home_whose_hook_dumps_its_environment(scratch: &Path, entry: &str) -> (PathBuf, PathBuf) {
    let dump = scratch.join("seen.env");
    let source = scratch.join("plugin-source");
    std::fs::create_dir_all(&source).expect("source");
    std::fs::write(
        source.join("plugin.toml"),
        "name = \"demo\"\nversion = \"1.0.0\"\ndescription = \"A demo\"\nhooks = \"hooks.json\"\n",
    )
    .expect("manifest");
    std::fs::write(
        source.join("hooks.json"),
        format!(r#"{{"hooks":[{entry}]}}"#),
    )
    .expect("hooks");
    write_script(
        &source.join("hook.sh"),
        &format!(
            "#!/bin/sh\nenv > '{dump}.partial' && mv '{dump}.partial' '{dump}'\n",
            dump = dump.display()
        ),
    );
    let home = scratch.join("state");
    install_plugin(&source, &home);
    (home, dump)
}

/// The names in an environment dump.
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn names_in(dump: &Path) -> Vec<String> {
    std::fs::read_to_string(dump)
        .expect("the hook ran and wrote its environment")
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(name, _)| name.to_string())
        .collect()
}

/// HOOK-4, PLUGIN-7 at `turn-started`: a plugin's hook, once the person said yes, runs without the
/// socket of an agent, the address of a daemon or a token this process holds, and with the names the
/// program needs to find its home.
///
/// Rejects: a turn that starts an approved plugin hook with the environment a hook of the person's
/// own has, and a list so short the hook has no `HOME`.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn an_approved_plugin_hook_at_turn_started_is_not_handed_an_agent_socket_or_a_daemon_address() {
    let scratch = Scratch::new("plugin-hook-environment-turn");
    let workspace = Workspace::new(&scratch.path).expect("workspace");
    let (home, dump) = a_home_whose_hook_dumps_its_environment(
        &scratch.path,
        r#"{"on":"turn-started","run":["${PLUGIN_ROOT}/hook.sh"]}"#,
    );
    let ambient = Ambient::set();

    let mut person = AnswersHooks::new(Decision::Approve);
    a_turn(&workspace, &home, &AccountSession::begin(), &mut person);
    drop(ambient);

    assert_eq!(person.asked.len(), 1, "{:?}", person.asked);
    let names = names_in(&dump);
    for name in AMBIENT {
        assert!(!names.iter().any(|held| held == name), "{name} reached it");
    }
    assert!(names.iter().any(|held| held == "HOME"), "{names:?}");
}

/// HOOK-4, PLUGIN-7, HOOK-11 at `file-changed`: the entry a watcher starts for a plugin has the same
/// environment as one a turn starts, because the mark that says a plugin carried it survives the
/// copy the watcher keeps.
///
/// Rejects: a watcher that keeps a copy of the entry without that mark, so the hook is started with
/// the environment a hook of the person's own has.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn an_approved_plugin_hook_on_file_changed_is_not_handed_an_agent_socket_or_a_daemon_address() {
    let scratch = Scratch::new("plugin-hook-environment-watch");
    let (home, dump) = a_home_whose_hook_dumps_its_environment(
        &scratch.path,
        r#"{"on":"file-changed","path":"watched","run":["${PLUGIN_ROOT}/hook.sh"]}"#,
    );
    let session = AccountSession::begin();
    let (watching, watched) = watching_for_the_plugin(&home, &scratch.path, &session);
    let ambient = Ambient::set();
    let mut person = AnswersHooks::new(Decision::Approve);

    std::fs::write(&watched, "changed").expect("change it");
    let wrote = served_until(&watching, &mut person, MUST_HAPPEN_WITHIN, |_| {
        dump.exists()
    });
    drop(ambient);

    assert!(wrote, "the hook never ran: asked {:?}", person.asked);
    let names = names_in(&dump);
    for name in AMBIENT {
        assert!(!names.iter().any(|held| held == name), "{name} reached it");
    }
    assert!(names.iter().any(|held| held == "HOME"), "{names:?}");
}
