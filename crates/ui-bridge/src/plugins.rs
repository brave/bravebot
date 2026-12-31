//! Plugins: the installed list, turning one on or off, and removing one, from the window.
//!
//! A projection over `bravebot_agent::plugins` and nothing more. What is installed is read from the
//! records alone, so listing hashes nothing (PLUGIN-9), and turning a plugin on or off or removing
//! it asks nothing (PLUGIN-11). A refusal is said in the words `/plugin` says it in.
//!
//! Adding and updating run as a job ([`Jobs`]) on a thread of their own, through the shared
//! `plugins::install_typed` and `plugins::update_typed`, which put the questions in their fixed
//! order. The window answers them through [`WindowAsker`]: each question is an event and waits for
//! `plugins.reply`, and every way out but a yes to that very question is a no (PLUGIN-3, PLUGIN-4).

// The install listing and the update difference the add and update job puts to the window.
mod listing;

use crate::emit::Emitter;
use crate::protocol::{ErrorCode, Event, Failure, Request};
use bravebot_agent::chatgpt::AccountSession;
use bravebot_agent::confirm::{FetchRequest, printable_spelled};
use bravebot_agent::plugin_hooks::PluginChange;
use bravebot_agent::plugin_said;
use bravebot_agent::plugin_source::{Requested, Source, classify};
use bravebot_agent::plugins::{
    self, Asker, Before, Installed, ManageRefusal, Refusal, Staged, Updated,
};
use bravebot_agent::skills::Catalogue;
use bravebot_core::delegate::Definitions;
use bravebot_i18n::t;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Every installed plugin, as its record says it.
pub fn list() -> Result<Value, Failure> {
    let home = state()?;
    Ok(listed(&home, bravebot_agent::home::writable().is_some()))
}

/// Turn the plugin `name` on or off, and say what is installed afterwards.
///
/// `sessions` are the open sessions' accounts, whose answers about a plugin's hooks this change
/// leaves or drops as [`bravebot_agent::plugin_hooks::Answers::after_plugin_change`] says.
pub fn set_enabled(
    request: &Request,
    enabled: bool,
    sessions: &[AccountSession],
) -> Result<Value, Failure> {
    let home = writable_state()?;
    let name = request.string("name")?;
    enabled_in(&home, &name, enabled, sessions)
}

/// Delete the plugin `name` and its record, and say what is installed afterwards.
pub fn remove(request: &Request, sessions: &[AccountSession]) -> Result<Value, Failure> {
    let home = writable_state()?;
    let name = request.string("name")?;
    removed_in(&home, &name, sessions)
}

/// Tell each open session what was done to the plugin `name`, so each decides what it keeps of
/// its answers about the plugin's hooks (PLUGIN-9, PLUGIN-11). The plugins are the person's, not
/// a session's, so every session that is open may hold answers about it.
fn changed(sessions: &[AccountSession], name: &str, change: PluginChange) {
    for session in sessions {
        session
            .plugin_hook_answers()
            .after_plugin_change(name, change);
    }
}

fn listed(home: &Path, writable: bool) -> Value {
    json!({
        "state": home.display().to_string(),
        "writable": writable,
        "plugins": plugins::list(home).iter().map(drawn).collect::<Vec<_>>(),
    })
}

fn enabled_in(
    home: &Path,
    name: &str,
    enabled: bool,
    sessions: &[AccountSession],
) -> Result<Value, Failure> {
    plugins::set_enabled(home, name, enabled).map_err(|refusal| refused(name, &refusal))?;
    changed(
        sessions,
        name,
        if enabled {
            PluginChange::Enabled
        } else {
            PluginChange::Disabled
        },
    );
    Ok(listed(home, true))
}

fn removed_in(home: &Path, name: &str, sessions: &[AccountSession]) -> Result<Value, Failure> {
    plugins::remove(home, name).map_err(|refusal| refused(name, &refusal))?;
    changed(sessions, name, PluginChange::Removed);
    Ok(listed(home, true))
}

/// One record as the window draws it. Every field but `enabled` is text the plugin or the person
/// wrote; the window draws it as such.
fn drawn(plugin: &Installed) -> Value {
    let (requested_ref, commit) = match &plugin.source {
        Source::Local(_) => (None, None),
        Source::Git {
            requested_ref,
            commit,
            ..
        } => (requested_ref.clone(), Some(commit.as_str().to_string())),
    };
    json!({
        "name": plugin.name,
        "version": plugin.version,
        "source": plugin.source.to_string(),
        "requestedRef": requested_ref,
        "commit": commit,
        "digest": plugin.digest,
        "enabled": plugin.enabled,
    })
}

/// The sentence `/plugin remove`, `enable` and `disable` say a refusal in. The name is the one the
/// window sent, drawn through [`printable_spelled`].
fn refused(name: &str, refusal: &ManageRefusal) -> Failure {
    let sentence = plugin_said::manage_refused(name, refusal, printable_spelled);
    match refusal {
        ManageRefusal::BadName | ManageRefusal::NotInstalled(_) => Failure::bad_request(sentence),
        ManageRefusal::Io(_) => Failure::new(ErrorCode::Internal, sentence),
    }
}

/// How often a question that waits for its answer looks again whether the window has gone.
const LOOK_AGAIN: Duration = Duration::from_millis(200);

/// The add or update job running, if there is one. One at a time, since each puts its questions to
/// the one person at the window and two installs could take the same name.
#[derive(Default)]
pub(crate) struct Jobs {
    running: Arc<Mutex<Option<Running>>>,
    next: u64,
}

struct Running {
    job: String,
    /// Where `plugins.reply` sends the answer. A cancel drops it, so the question open now and
    /// every later one reads no.
    replies: Option<Sender<Reply>>,
}

/// The answer the window gave to the question numbered `question`.
struct Reply {
    question: u64,
    yes: bool,
}

/// How a job ended: the word the window keys on, and the sentence it shows.
type Ended = (&'static str, String);

impl Jobs {
    /// `plugins.add {source}`: answer with the job at once, and put its questions and its end as
    /// events. The source is what the person typed or picked. A relative path is refused, since the
    /// window has no workspace to read it from.
    ///
    /// `sessions` are the accounts of the sessions open now, which the job tells what it did.
    pub(crate) fn add(
        &mut self,
        request: &Request,
        emitter: &Emitter,
        sessions: Vec<AccountSession>,
        settings: Option<&Path>,
    ) -> Result<Value, Failure> {
        let home = writable_state()?;
        let source = request.string("source")?;
        if let Ok(Requested::Local(path)) = classify(&source)
            && path.is_relative()
        {
            return Err(Failure::bad_request(
                t!(
                    desktop_plugin_add_not_absolute,
                    path = printable_spelled(&source)
                )
                .to_string(),
            ));
        }
        // The home directory is the root, though no relative path reaches it.
        self.spawn(home.clone(), settings, emitter, move |asker| {
            added(&source, &home, &home, asker, &sessions)
        })
    }

    /// `plugins.update {name}`: as `plugins.add`, for the installed plugin `name`.
    pub(crate) fn update(
        &mut self,
        request: &Request,
        emitter: &Emitter,
        sessions: Vec<AccountSession>,
        settings: Option<&Path>,
    ) -> Result<Value, Failure> {
        let home = writable_state()?;
        let name = request.string("name")?;
        self.spawn(home.clone(), settings, emitter, move |asker| {
            updated(&name, &home, asker, &sessions)
        })
    }

    fn spawn(
        &mut self,
        home: PathBuf,
        settings: Option<&Path>,
        emitter: &Emitter,
        work: impl FnOnce(&mut WindowAsker) -> Ended + Send + 'static,
    ) -> Result<Value, Failure> {
        let mut running = self.running.lock().map_err(|_| {
            Failure::new(ErrorCode::Internal, "the plugin job state is unavailable")
        })?;
        if running.is_some() {
            return Err(Failure::bad_request(
                t!(desktop_plugin_job_running).to_string(),
            ));
        }
        self.next += 1;
        let job = self.next.to_string();
        let (sender, receiver) = mpsc::channel();
        *running = Some(Running {
            job: job.clone(),
            replies: Some(sender),
        });
        drop(running);
        let slot = Arc::clone(&self.running);
        let mut asker = WindowAsker {
            job: job.clone(),
            asked: 0,
            emitter: emitter.clone(),
            replies: receiver,
            home: home.clone(),
            settings: settings.map(Path::to_path_buf),
        };
        // Not joined at shutdown: the bridge ending drops the reply channel, so a question open
        // then reads no and the job writes nothing it was waiting to write.
        std::thread::spawn(move || {
            let (outcome, sentence) = work(&mut asker);
            if let Ok(mut running) = slot.lock()
                && running
                    .as_ref()
                    .is_some_and(|running| running.job == asker.job)
            {
                *running = None;
            }
            asker.emitter.send(Event::global(
                "plugins.ended",
                json!({
                    "job": asker.job,
                    "outcome": outcome,
                    // The terminal prints these without a stop; the window shows them as sentences.
                    "sentence": format!("{sentence}."),
                    "plugins": listed(&home, true)["plugins"],
                }),
            ));
        });
        Ok(json!({ "job": job }))
    }

    /// `plugins.reply {job, question, yes}`: hand the answer to the job named. A reply to a job that
    /// has ended is not an error, since the end may have crossed it.
    pub(crate) fn reply(&self, request: &Request) -> Result<Value, Failure> {
        let job = request.string("job")?;
        let question = request
            .params
            .get("question")
            .and_then(Value::as_u64)
            .ok_or_else(|| Failure::bad_request("`question` must be a number"))?;
        let yes = request
            .params
            .get("yes")
            .and_then(Value::as_bool)
            .ok_or_else(|| Failure::bad_request("`yes` must be true or false"))?;
        if let Ok(running) = self.running.lock()
            && let Some(running) = running.as_ref()
            && running.job == job
            && let Some(replies) = &running.replies
        {
            // A job that has already ended reads no more replies, so a failed send needs nothing.
            replies.send(Reply { question, yes }).ok();
        }
        Ok(json!({}))
    }

    /// `plugins.cancel {job}`: the open question and every later one of the job named read no.
    pub(crate) fn cancel(&self, request: &Request) -> Result<Value, Failure> {
        let job = request.string("job")?;
        if let Ok(mut running) = self.running.lock()
            && let Some(running) = running.as_mut()
            && running.job == job
        {
            running.replies = None;
        }
        Ok(json!({}))
    }

    /// The bridge is ending: whatever job runs reads no to every question, and nobody waits for it.
    pub(crate) fn stop_running(&self) {
        if let Ok(mut running) = self.running.lock()
            && let Some(running) = running.as_mut()
        {
            running.replies = None;
        }
    }
}

/// The window's side of the questions an add or an update puts (PLUGIN-3, PLUGIN-4, PLUGIN-9).
///
/// Each question is a `plugins.question` event, numbered within the job, and waits for the
/// `plugins.reply` that carries its number. A reply to another number, a cancel, the bridge ending
/// and the window going quiet are each a no. No permission mode, rule or setting is read here.
struct WindowAsker {
    job: String,
    /// The number of the last question put.
    asked: u64,
    emitter: Emitter,
    replies: Receiver<Reply>,
    /// The state directory, whose own skills and definitions the shadow marks are checked against.
    home: PathBuf,
    /// The settings file the desktop named, whose `sharedSkillDirectories` the shadow marks follow.
    settings: Option<PathBuf>,
}

impl WindowAsker {
    fn ask(&mut self, kind: &str, listing: &Value) -> bool {
        if self.emitter.is_quiet() {
            return false;
        }
        // An answer sent before this question was put is not an answer to it.
        while self.replies.try_recv().is_ok() {}
        self.asked += 1;
        self.emitter.send(Event::global(
            "plugins.question",
            json!({
                "job": self.job,
                "question": self.asked,
                "kind": kind,
                "listing": listing,
            }),
        ));
        loop {
            match self.replies.recv_timeout(LOOK_AGAIN) {
                Ok(reply) => return reply.question == self.asked && reply.yes,
                Err(RecvTimeoutError::Timeout) if !self.emitter.is_quiet() => {}
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return false,
            }
        }
    }

    /// The skills and definitions the state directory itself offers. The window has no session to
    /// read a project's from, so a project skill that would shadow a plugin's is not marked, and
    /// the question says so (`homeSourcesOnly`).
    fn offered(&self) -> (Catalogue, Definitions) {
        let Ok(workspace) = bravebot_agent::workspace::Workspace::new(&self.home) else {
            return (Catalogue::default(), Definitions::default());
        };
        // The directories a session would read: the setting's, or else the kept answers (INSTR-18).
        let settings = crate::settings::layers(None, self.settings.as_deref());
        let workspace = workspace.with_shared_skills(
            settings.shared_skill_setting(),
            bravebot_agent::home::directory().as_deref(),
        );
        let trust = || bravebot_core::trust::TrustStore::new(&self.home);
        let permissions = bravebot_core::permissions::Permissions::default;
        let mut trail = bravebot_session::audit::Trail::default();
        let catalogue = bravebot_agent::skills::resolved(
            &workspace,
            Some(&self.home),
            trust(),
            permissions(),
            &mut trail,
        );
        let definitions = bravebot_agent::agents::resolved(
            &workspace,
            Some(&self.home),
            trust(),
            permissions(),
            &mut trail,
        );
        (catalogue, definitions)
    }
}

impl Asker for WindowAsker {
    fn anybody_there(&self) -> bool {
        !self.emitter.is_quiet()
    }

    fn confirm_fetch_host(&mut self, request: &FetchRequest) -> bool {
        self.ask("host", &json!({ "host": request.host, "url": request.url }))
    }

    fn confirm_install(&mut self, staged: &Staged) -> bool {
        let (catalogue, definitions) = self.offered();
        let mut shown = listing::install(staged, &catalogue, &definitions);
        shown["homeSourcesOnly"] = json!(true);
        self.ask("install", &shown)
    }

    fn confirm_update(&mut self, staged: &Staged, installed: &Installed, before: &Before) -> bool {
        let (catalogue, definitions) = self.offered();
        let mut shown = listing::update(staged, installed, before, &catalogue, &definitions);
        shown["homeSourcesOnly"] = json!(true);
        self.ask("update", &shown)
    }
}

/// An add, said as `/plugin add` says it.
fn added<A: Asker + ?Sized>(
    source: &str,
    root: &Path,
    home: &Path,
    asker: &mut A,
    sessions: &[AccountSession],
) -> Ended {
    let result = plugins::install_typed(source, root, home, asker);
    let word = match &result {
        Ok(name) => {
            changed(sessions, name, PluginChange::Added);
            "installed"
        }
        Err(refusal) => ended_word(refusal),
    };
    (word, plugin_said::added(source, &result, printable_spelled))
}

/// An update, said as `/plugin update` says it.
fn updated<A: Asker + ?Sized>(
    name: &str,
    home: &Path,
    asker: &mut A,
    sessions: &[AccountSession],
) -> Ended {
    let result = plugins::update_typed(name, home, asker);
    if let Ok(updated) = &result {
        changed(sessions, name, PluginChange::Updated(*updated));
    }
    let word = match &result {
        Ok(Updated::Replaced) => "updated",
        Ok(Updated::Unchanged { .. }) => "unchanged",
        Err(refusal) => ended_word(refusal),
    };
    (word, plugin_said::updated(name, &result, printable_spelled))
}

/// The word `plugins.ended` carries for a refusal: whether the person said no, nobody could be
/// asked, or the job was refused.
fn ended_word(refusal: &Refusal) -> &'static str {
    match refusal {
        Refusal::Declined => "declined",
        Refusal::NobodyToAsk => "nobody",
        _ => "refused",
    }
}

fn state() -> Result<PathBuf, Failure> {
    bravebot_agent::home::directory()
        .ok_or_else(|| Failure::new(ErrorCode::NoHome, t!(plugin_command_no_home).to_string()))
}

/// The state directory, where this run may write it, which an incognito one may not.
fn writable_state() -> Result<PathBuf, Failure> {
    let home = state()?;
    bravebot_agent::home::writable()
        .map(|_| home)
        .ok_or_else(|| Failure::bad_request(t!(plugin_manage_not_writable).to_string()))
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
mod tests {
    use super::*;

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    fn scratch() -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix("bravebot-bridge-plugins-")
            .tempdir()
            .expect("a scratch state directory")
    }

    /// An installed plugin as `commit_install` leaves one: its directory and the record beside it.
    fn installed(home: &Path, name: &str, record: &str) {
        let plugins = home.join("plugins");
        std::fs::create_dir_all(plugins.join(name).join("skills")).unwrap();
        std::fs::write(plugins.join(name).join("plugin.toml"), "name = \"x\"\n").unwrap();
        std::fs::write(plugins.join(format!("{name}.record")), record).unwrap();
    }

    fn local(home: &Path, name: &str) {
        installed(
            home,
            name,
            "source = /src/local\nversion = 1.0.0\nenabled = true\ndigest = abc\n",
        );
    }

    fn git(home: &Path, name: &str) {
        installed(
            home,
            name,
            &format!(
                "source = https://example.com/p.git\nrequested-ref = v2\ncommit = {COMMIT}\n\
                 version = 2.3.4\nenabled = false\ndigest = def\n"
            ),
        );
    }

    /// PLUGIN-9: the list is the records' fields, and only a git source has a commit or a ref.
    #[test]
    fn the_list_is_what_each_record_says_and_only_git_has_a_commit() {
        let home = scratch();
        local(home.path(), "alpha");
        git(home.path(), "beta");

        let shown = listed(home.path(), true);

        assert_eq!(shown["state"], json!(home.path().display().to_string()));
        assert_eq!(shown["writable"], json!(true));
        assert_eq!(
            shown["plugins"],
            json!([
                {"name": "alpha", "version": "1.0.0", "source": "/src/local", "requestedRef": null,
                 "commit": null, "digest": "abc", "enabled": true},
                {"name": "beta", "version": "2.3.4", "source": "https://example.com/p.git",
                 "requestedRef": "v2", "commit": COMMIT, "digest": "def", "enabled": false},
            ])
        );
    }

    /// An asker whose window answers each question with what `answer` returns for its number, and
    /// the questions it was put. `None` sends nothing. The sender is held by the window alone, so
    /// dropping it from the script drops the channel.
    fn window(
        answer: impl Fn(u64) -> Option<Reply> + Send + 'static,
    ) -> (WindowAsker, Arc<Mutex<Vec<Value>>>) {
        let (sender, replies) = mpsc::channel();
        let put = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&put);
        let sender = Mutex::new(Some(sender));
        let emitter = Emitter::new(Box::new(move |event: Event| {
            if event.name != "plugins.question" {
                return;
            }
            let question = event.data["question"].as_u64().unwrap();
            seen.lock().unwrap().push(event.data);
            let mut held = sender.lock().unwrap();
            match answer(question) {
                Some(reply) => {
                    held.as_ref().map(|sender| sender.send(reply));
                }
                None => *held = None,
            }
        }));
        (
            WindowAsker {
                job: "7".to_string(),
                asked: 0,
                emitter,
                replies,
                home: PathBuf::new(),
                settings: None,
            },
            put,
        )
    }

    /// PLUGIN-12, INSTR-18: the window's install and update question marks a plugin skill that a
    /// shared directory the settings name, or a kept yes allows, would shadow. Rejects marks checked
    /// without the setting, or without the kept answers.
    #[test]
    fn the_window_marks_what_a_named_shared_skill_directory_shadows() {
        if !crate::bridge::test_profile::in_isolated_profile() {
            return;
        }
        let profile = bravebot_agent::home::profile().expect("a profile directory");
        let skill = profile.join(".agents/skills/borrowed");
        std::fs::create_dir_all(&skill).unwrap();
        std::fs::write(
            skill.join("SKILL.md"),
            "---\nname: borrowed\ndescription: Theirs.\n---\n\nBody.\n",
        )
        .unwrap();
        let settings = profile.join("named-settings.json");
        std::fs::write(
            &settings,
            r#"{"sharedSkillDirectories": ["~/.agents/skills"]}"#,
        )
        .unwrap();
        let state = bravebot_agent::home::directory().expect("a state directory");
        std::fs::create_dir_all(&state).unwrap();
        let offered = |settings| {
            let (mut asker, _) = window(yes);
            asker.home = state.clone();
            asker.settings = settings;
            asker
                .offered()
                .0
                .iter()
                .any(|skill| skill.name == "borrowed")
        };

        assert!(!offered(None));
        assert!(offered(Some(settings)));

        let mut answering = bravebot_agent::workspace::Workspace::new(&state)
            .unwrap()
            .with_shared_skills(None, Some(&state));
        let kept = bravebot_agent::opening::answer_shared_skills(
            &mut answering,
            "~/.agents/skills",
            true,
            Some(&state),
        );
        assert_eq!(kept, Some(true));
        assert!(offered(None));
    }

    fn yes(question: u64) -> Option<Reply> {
        Some(Reply {
            question,
            yes: true,
        })
    }

    /// PLUGIN-4: only a yes to the question put is a yes. The question carries the job, its number
    /// and its kind. Rejects an asker that takes any yes, or one that numbers no question.
    #[test]
    fn only_a_yes_to_the_question_put_is_a_yes() {
        let (mut asker, put) = window(yes);
        assert!(asker.anybody_there());
        assert!(asker.ask("install", &json!({"x": 1})));
        assert_eq!(
            put.lock().unwrap()[0],
            json!({"job": "7", "question": 1, "kind": "install", "listing": {"x": 1}})
        );

        let (mut asker, _) = window(|question| yes(question + 1));
        assert!(!asker.ask("host", &json!({})), "a yes to another number");

        let (mut asker, _) = window(|question| {
            Some(Reply {
                question,
                yes: false,
            })
        });
        assert!(!asker.ask("update", &json!({})));
    }

    /// A yes the window sent before the question was put does not answer it.
    #[test]
    fn a_reply_sent_before_the_question_is_not_its_answer() {
        let (sender, replies) = mpsc::channel();
        let (mut asker, put) = window(|_| None);
        asker.replies = replies;
        sender.send(yes(1).unwrap()).unwrap();
        let waiting = std::thread::spawn(move || asker.ask("install", &json!({})));
        std::thread::sleep(Duration::from_millis(300));
        drop(sender);
        assert!(!waiting.join().unwrap());
        assert_eq!(put.lock().unwrap().len(), 1);
    }

    /// A dropped channel, which is what a cancel and the bridge ending leave, is a no.
    #[test]
    fn a_dropped_channel_is_a_no() {
        let (mut asker, put) = window(|_| None);
        assert!(!asker.ask("install", &json!({})));
        assert_eq!(put.lock().unwrap().len(), 1);
    }

    /// A window that has gone is nobody: nothing is asked, and a question open when it goes is a no.
    #[test]
    fn a_quiet_window_is_nobody_and_a_question_open_when_it_goes_is_a_no() {
        let (mut asker, put) = window(|_| {
            Some(Reply {
                question: 0,
                yes: false,
            })
        });
        asker.emitter.go_quiet();
        assert!(!asker.anybody_there());
        assert!(!asker.ask("install", &json!({})));
        assert!(put.lock().unwrap().is_empty());

        // A window that never answers, and then goes.
        let (sender, replies) = mpsc::channel::<Reply>();
        let (mut asker, put) = window(|_| {
            Some(Reply {
                question: 0,
                yes: false,
            })
        });
        asker.replies = replies;
        let emitter = asker.emitter.clone();
        let waiting = std::thread::spawn(move || asker.ask("install", &json!({})));
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while put.lock().unwrap().len() != 1 {
            assert!(std::time::Instant::now() < until, "the question was put");
            std::thread::sleep(Duration::from_millis(10));
        }
        emitter.go_quiet();
        assert!(!waiting.join().unwrap());
        assert_eq!(put.lock().unwrap().len(), 1);
        drop(sender);
    }

    /// PLUGIN-4: with no window, an add reads nothing, asks nothing and writes nothing.
    #[test]
    fn with_no_window_an_add_is_nobody_to_ask_and_writes_nothing() {
        let (mut asker, put) = window(yes);
        asker.emitter.go_quiet();
        let home = scratch();
        let (outcome, sentence) =
            added("/nowhere/plugin", home.path(), home.path(), &mut asker, &[]);
        assert_eq!(outcome, "nobody");
        assert_eq!(
            sentence,
            t!(
                plugin_add_refused,
                path = "/nowhere/plugin",
                why = t!(plugin_refused_nobody_to_ask).to_string()
            )
            .to_string()
        );
        assert!(put.lock().unwrap().is_empty());
        assert!(!home.path().join("plugins").exists());
    }

    #[test]
    fn nothing_installed_is_an_empty_list() {
        let home = scratch();
        assert_eq!(listed(home.path(), false)["plugins"], json!([]));
    }

    /// An asker that says yes to every question, for a job that is to run to its end.
    struct Agrees;

    impl Asker for Agrees {
        fn anybody_there(&self) -> bool {
            true
        }
        fn confirm_fetch_host(&mut self, _request: &FetchRequest) -> bool {
            true
        }
        fn confirm_install(&mut self, _staged: &Staged) -> bool {
            true
        }
        fn confirm_update(
            &mut self,
            _staged: &Staged,
            _installed: &Installed,
            _before: &Before,
        ) -> bool {
            true
        }
    }

    /// A plugin source named `demo` holding one hook, with `notes` as the content of a file the
    /// hook does not name, so two contents are two trees and one content is one tree.
    fn hooked_source(scratch: &Path, notes: &str) -> PathBuf {
        let source = scratch.join("hooked-source");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(
            source.join("plugin.toml"),
            "name = \"demo\"\nversion = \"1.0.0\"\ndescription = \"A demo\"\nhooks = \"hooks.json\"\n",
        )
        .unwrap();
        std::fs::write(
            source.join("hooks.json"),
            r#"{"hooks":[{"on":"turn-started","run":["${PLUGIN_ROOT}/hook.sh"]}]}"#,
        )
        .unwrap();
        std::fs::write(source.join("hook.sh"), "#!/bin/sh\n").unwrap();
        std::fs::write(source.join("notes.txt"), notes).unwrap();
        source
    }

    /// Put the question about `demo`'s hook to a person who says no, as a turn of `session` does,
    /// and answer how many times the session had to ask. A no is kept by the session, so a second
    /// call with the answer held asks nothing.
    fn asked_about_the_hook(home: &Path, session: &AccountSession) -> usize {
        use bravebot_agent::confirm::{AnswersHooks, Decision};
        use bravebot_agent::plugin_hooks::PluginHooks;
        let mut person = AnswersHooks::new(Decision::Reject);
        PluginHooks::read(Some(home)).firing(
            bravebot_config::hooks::Moment::TurnStarted,
            None,
            session.plugin_hook_answers(),
            &mut person,
        );
        person.asked.len()
    }

    /// PLUGIN-9, PLUGIN-11: the Plugins page's remove, enable and disable each drop what every open
    /// session answered about the plugin.
    ///
    /// Rejects: a remove that does not tell the sessions, which keeps a no for a plugin installed
    /// again with the same files; one that tells only the first session; and an enable or a
    /// disable that does not tell them to drop.
    #[test]
    fn the_pages_remove_enable_and_disable_drop_every_open_sessions_answers() {
        let scratch = scratch();
        let home = scratch.path().join("home");
        let source = hooked_source(scratch.path(), "one");
        plugins::install(&source, &home).expect("installed");
        let sessions = [AccountSession::begin(), AccountSession::begin()];
        for session in &sessions {
            assert_eq!(asked_about_the_hook(&home, session), 1);
            assert_eq!(asked_about_the_hook(&home, session), 0, "the no is held");
        }

        enabled_in(&home, "demo", false, &sessions).expect("disabled");
        for session in &sessions {
            assert_eq!(
                asked_about_the_hook(&home, session),
                0,
                "disabled offers no hook"
            );
        }
        enabled_in(&home, "demo", true, &sessions).expect("enabled");
        for session in &sessions {
            assert_eq!(asked_about_the_hook(&home, session), 1, "after an enable");
            assert_eq!(asked_about_the_hook(&home, session), 0, "the no is held");
        }

        removed_in(&home, "demo", &sessions).expect("removed");
        plugins::install(&source, &home).expect("installed again");
        for session in &sessions {
            assert_eq!(asked_about_the_hook(&home, session), 1, "after a remove");
        }
    }

    /// PLUGIN-9: the page's add drops what a session answered about a plugin of that name, and its
    /// update drops them where it replaced the plugin and keeps them where it found nothing to
    /// replace.
    ///
    /// Rejects: an add or an update that does not tell the sessions, which keeps a no for files
    /// that are installed again, and an update that tells them when it replaced nothing.
    #[test]
    fn the_pages_add_and_a_replacing_update_drop_the_answers_and_an_unchanged_update_keeps_them() {
        let scratch = scratch();
        let home = scratch.path().join("home");
        let source = hooked_source(scratch.path(), "one");
        plugins::install(&source, &home).expect("installed");
        let session = AccountSession::begin();
        let sessions = [session.clone()];
        assert_eq!(asked_about_the_hook(&home, &session), 1);

        // Nothing to replace: the source holds the tree that is installed.
        let (word, _) = updated("demo", &home, &mut Agrees, &sessions);
        assert_eq!(word, "unchanged");
        assert_eq!(asked_about_the_hook(&home, &session), 0, "unchanged update");

        // Replaced by another tree, then by the first tree again: the first tree's no is asked
        // about again only if the replacing update dropped it.
        hooked_source(scratch.path(), "two");
        let (word, _) = updated("demo", &home, &mut Agrees, &sessions);
        assert_eq!(word, "updated");
        hooked_source(scratch.path(), "one");
        let (word, _) = updated("demo", &home, &mut Agrees, &sessions);
        assert_eq!(word, "updated");
        assert_eq!(asked_about_the_hook(&home, &session), 1, "replacing update");
        assert_eq!(asked_about_the_hook(&home, &session), 0);

        // The same tree installed again under the name: the add drops the no.
        plugins::remove(&home, "demo").expect("removed with no session told");
        let (word, _) = added(
            &source.display().to_string(),
            &home,
            &home,
            &mut Agrees,
            &sessions,
        );
        assert_eq!(word, "installed");
        assert_eq!(asked_about_the_hook(&home, &session), 1, "add");
    }

    /// PLUGIN-11: disabling then enabling changes the enabled state and nothing else in the record.
    #[test]
    fn disabling_then_enabling_flips_only_enabled() {
        let home = scratch();
        git(home.path(), "beta");
        let record = home.path().join("plugins").join("beta.record");
        let before = listed(home.path(), true)["plugins"][0].clone();

        let enabled = enabled_in(home.path(), "beta", true, &[]).expect("enabled");
        let mut expected = before.clone();
        expected["enabled"] = json!(true);
        assert_eq!(enabled["plugins"], json!([expected]));

        let disabled = enabled_in(home.path(), "beta", false, &[]).expect("disabled");
        assert_eq!(disabled["plugins"], json!([before]));
        assert!(home.path().join("plugins").join("beta").is_dir());
        assert!(
            std::fs::read_to_string(&record)
                .unwrap()
                .contains(&format!("commit = {COMMIT}"))
        );
    }

    /// PLUGIN-9: removing deletes the directory and the record, and the answer lists the rest.
    #[test]
    fn removing_deletes_the_directory_and_the_record() {
        let home = scratch();
        local(home.path(), "alpha");
        git(home.path(), "beta");

        let after = removed_in(home.path(), "alpha", &[]).expect("removed");

        let plugins = home.path().join("plugins");
        assert!(!plugins.join("alpha").exists());
        assert!(!plugins.join("alpha.record").exists());
        assert!(plugins.join("beta").is_dir());
        assert_eq!(after["plugins"].as_array().map(Vec::len), Some(1));
        assert_eq!(after["plugins"][0]["name"], json!("beta"));
    }

    /// A name that is not a plugin's, or one not installed, is refused in `/plugin`'s sentence and
    /// changes nothing. The name is drawn printable, so a control character in it is pictured.
    #[test]
    fn a_bad_or_missing_name_is_refused_in_a_sentence() {
        let home = scratch();
        local(home.path(), "alpha");

        let bad = enabled_in(home.path(), "../alpha\u{1b}", false, &[]).expect_err("bad name");
        assert_eq!(bad.code, ErrorCode::BadRequest);
        assert_eq!(
            bad.message,
            t!(
                plugin_not_a_name,
                name = printable_spelled("../alpha\u{1b}")
            )
            .to_string()
        );
        assert!(!bad.message.contains('\u{1b}'));

        let missing = removed_in(home.path(), "gamma", &[]).expect_err("not installed");
        assert_eq!(missing.code, ErrorCode::BadRequest);
        assert_eq!(
            missing.message,
            t!(plugin_not_installed, name = "gamma").to_string()
        );
        let missing = enabled_in(home.path(), "gamma", true, &[]).expect_err("not installed");
        assert_eq!(
            missing.message,
            t!(plugin_not_installed, name = "gamma").to_string()
        );

        assert_eq!(
            listed(home.path(), true)["plugins"][0]["enabled"],
            json!(true)
        );
    }
}
