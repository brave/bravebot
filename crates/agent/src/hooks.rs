//! Running the commands a person attached to a moment.
//!
//! What a hook is and where it is declared belongs to [`bravebot_config::hooks`]. This is what
//! happens when one fires: a process starts, it is given a short line on standard input saying
//! which moment this is, and it is waited for. Nothing it prints is read and nothing it returns is
//! consulted.
//!
//! # A hook decides nothing
//!
//! The exit status is recorded so the person can be told their hook is failing, and it is the only
//! use it is put to. No branch anywhere takes a hook's status, its output, or the fact that it ran
//! at all as a reason to do or not do something else.
//!
//! That is not caution about a person's own program. A hook runs beside a turn that is reading
//! files, so anything it says is a function of bytes nobody vouched for: a hook that grepped a file
//! and exited non-zero would be a file deciding whether the next tool call happens. Refusing an
//! effect is not the safe direction of that, either. A file that could stop exactly the writes it
//! did not want would be choosing what the agent does, which is the one thing this repository is
//! built to prevent.
//!
//! # Not confined
//!
//! Like a program `run` starts, and for the same reason: the person named this command in a file in
//! their own directory, so it gets the access their own shell would give it. `bravebot-sandbox`
//! confines processes running code we did not write, and this is code they wrote.
//!
//! # Nothing from the environment that a run would not get
//!
//! The environment is inherited less the names [`bravebot_config::scrub::withheld`], so this agent's own
//! credentials do not travel into a program the person attached to a moment any more than they
//! travel into one the planner asked for. Its `PATH` is reduced as the section below says.
//!
//! # What `checkout-made` is handed
//!
//! A hook is told the moment and nothing else, with one exception: the hook for a checkout that
//! has just been written is also given the checkout's directory and the working directory it was
//! made from, in two variables of its environment ([`Made`]). A setup command copies from the one
//! to the other, and a path is the whole of what it needs. Neither is a string a model wrote or one
//! read out of a file: the first is the driver's (the state directory, the workspace's key and the
//! checkout's number) and the second is the directory the person's session works in. They travel as
//! the bytes the file system holds, which a JSON line could not do for a directory whose name is
//! not text.
//!
//! # Where a bare name is found
//!
//! Not confined does not mean found anywhere. A bare program name is looked up by
//! [`bravebot_sandbox::programs::find`], which skips every `PATH` directory a confined stage may
//! write (SANDBOX-30), so a stage cannot choose what runs with the person's access by writing a
//! file under a hook's name.
//!
//! The same holds for the names the hook looks up itself: a script with an `env` shebang, or a
//! launcher that starts another program by name. The hook is started with bravebot's `PATH` reduced
//! by [`bravebot_sandbox::programs::SearchPath::Reduced`] to the entries that lookup searches, so a
//! stage cannot choose what runs by writing a file under its interpreter's name either.

use crate::plugin_hooks::{Carried, PluginHooks, Verdict};
use bravebot_config::hooks::{Hook, Hooks, Moment};
use std::ffi::OsStr;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

/// How long a hook that states no `timeout` may run before it is stopped, except for one on
/// `session-ended`, which has [`SESSION_END_LIMIT`].
///
/// Short, because every hook holds the turn open while it runs and a person watching a session has
/// no way to tell a slow hook from a slow model. A formatter or a notification finishes well inside
/// this; anything that does not wants to be a background job of its own rather than something a
/// turn waits on.
pub const LIMIT: Duration = Duration::from_secs(30);

/// How long a `session-ended` hook that states no `timeout` may run before it is stopped.
///
/// Shorter than [`LIMIT`], because the person is leaving: this hook holds the process open after
/// everything else is done, with nothing on screen to say why. An entry that states its own
/// `timeout` keeps it, since that is a bound the person wrote (HOOK-7).
pub const SESSION_END_LIMIT: Duration = Duration::from_secs(5);

/// How long a hook on `moment` that states no `timeout` may run before it is stopped.
///
/// The one place that says, so what a front end shows an entry as being held to is what is applied.
/// Matched without a wildcard, so a moment added to the vocabulary has to say which bound it has.
pub fn default_limit(moment: Moment) -> Duration {
    match moment {
        Moment::SessionEnded => SESSION_END_LIMIT,
        Moment::FileChanged
        | Moment::TurnStarted
        | Moment::ToolFinished
        | Moment::TurnFinished
        | Moment::PromptShown
        | Moment::CheckoutMade
        | Moment::Compacted
        | Moment::SessionStarted => LIMIT,
    }
}

/// How often the wait looks up to see whether the process is done.
const TICK: Duration = Duration::from_millis(50);

/// Whether the person has asked for the work a hook runs beside to stop, read each [`TICK`] while
/// the hook runs.
///
/// A person's own key, set from the interface and read here, so what it decides is the person's.
/// It is never a function of what a hook printed or how it ended (HOOK-6).
pub type Stop<'a> = &'a dyn Fn() -> bool;

/// The variable naming the checkout a `checkout-made` hook is run for.
pub const CHECKOUT_VARIABLE: &str = "BRAVEBOT_CHECKOUT";

/// The variable naming the working directory the checkout was made from.
pub const WORKING_DIRECTORY_VARIABLE: &str = "BRAVEBOT_WORKING_DIRECTORY";

/// The two directories a `checkout-made` hook is handed beside the moment (HOOK-5).
///
/// Only [`fire_checkout_made`] takes them, so no other moment can be fired with them.
#[derive(Debug, Clone, Copy)]
pub struct Made<'a> {
    /// The checkout's root, where the hook runs.
    pub checkout: &'a Path,
    /// The directory the checkout was made from, which holds what a checkout does not: the files
    /// the repository ignores.
    pub working_directory: &'a Path,
}

/// What became of one hook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fired {
    /// The program, as the file named it. Its arguments are left out: this exists to be said back
    /// to whoever wrote the file, and the first word is what they will recognise.
    pub program: String,
    /// The moment that fired it, in the word the file spells it with.
    pub moment: &'static str,
    /// What went wrong, where something did. `None` is a hook that ran and ended well, which is
    /// nothing anybody needs to be told.
    pub trouble: Option<Trouble>,
}

/// The ways a hook can fail to be a hook that ran and ended well.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// The program could not be started, with what the operating system said about it: it is not
    /// there, or it is not executable. The reason is carried because the two are one sentence to a
    /// person and two different things to fix.
    NotStarted(String),
    /// It ran and ended badly, with the platform's own word for how. A status rather than a
    /// number because a process killed by a signal has no number, and inventing one for it would
    /// report a hook that was killed as a hook that chose to fail.
    Ended(String),
    /// It was still running when its bound ran out, and was stopped. Carries the bound it was
    /// held to, which is the entry's own `timeout` where it stated one.
    Stopped(Duration),
}

/// Run every hook attached to `moment`, in the order the file declared them, and say what became
/// of each.
///
/// `tool` is the name of the call that just finished, where the moment is about one. It selects
/// which entries fire and reaches no process: what a hook is told is the moment and nothing else.
///
/// One at a time rather than all at once. Two hooks on one moment are two things a person asked
/// for in an order they wrote down, and a formatter racing a commit would be this deciding that
/// the order did not matter.
pub fn fire(hooks: &Hooks, moment: Moment, tool: Option<&str>, directory: &Path) -> Vec<Fired> {
    fire_within(hooks, moment, tool, directory, default_limit(moment))
}

/// [`fire`], for a stated default bound rather than the one [`default_limit`] gives the moment. A
/// hook that declared its own `timeout` keeps it.
///
/// So that a test of what happens to a hook that outstays its welcome does not have to wait the
/// real bound out. Nothing else states one but [`SessionMoments`], for the same reason: how long a
/// turn will wait on a hook is this module's decision and the file's, not a caller's.
pub fn fire_within(
    hooks: &Hooks,
    moment: Moment,
    tool: Option<&str>,
    directory: &Path,
    limit: Duration,
) -> Vec<Fired> {
    fire_watched(hooks, moment, tool, directory, limit, &mut |_| {})
}

/// The hooks in force for a run that reads them once: what the file in the state directory declares,
/// and none in a safe session, which is what leaves nothing to fire.
pub fn in_force(home: Option<&Path>) -> Hooks {
    match bravebot_core::safe::engaged() {
        true => Hooks::default(),
        false => Hooks::load(home),
    }
}

/// The two ends of a session an interface opened, which that interface fires (HOOK-10).
///
/// A turn fires none of this. A session is many turns, and a command that should run once when it
/// opens would otherwise run again at each turn, so the interface owning the session holds one of
/// these for as long as the session lasts and the turns never see it.
///
/// The hooks are read once, when the session begins, and the same ones fire at its end: a file
/// edited halfway through does not give a session an end it did not begin with. Both run in the
/// directory the session opened in, so a relative path in a `session-ended` hook is the one its
/// `session-started` twin ran from, however far `/cd` has since moved the session.
///
/// No rewind coverage gap is marked for either, as a turn's hooks mark one. A rewind point puts back
/// what a turn wrote: `session-started` runs before the first turn does and `session-ended` after
/// the last, so there is no turn whose restore either could leave incomplete.
pub struct SessionMoments {
    hooks: Hooks,
    /// The state directory the hooks were read from, which a plugin's hooks are read from too.
    home: Option<PathBuf>,
    /// The hooks the enabled plugins carry, read only for an interface that can ask about them
    /// ([`Self::keep_answers`]). Empty for every other interface, which fires none of them.
    plugins: PluginHooks,
    /// The session whose answers about plugin hooks hold at both ends. Set by an interface where a
    /// person can be asked, and by no other.
    account: Option<crate::chatgpt::AccountSession>,
    directory: PathBuf,
    /// The bound of a `session-ended` hook that states no `timeout`.
    end_limit: Duration,
    started: bool,
    ended: bool,
}

impl SessionMoments {
    /// Read the hooks for a session opened in `directory`.
    pub fn read(home: Option<&Path>, directory: &Path) -> Self {
        Self {
            hooks: in_force(home),
            home: home.map(Path::to_path_buf),
            plugins: PluginHooks::default(),
            account: None,
            directory: directory.to_path_buf(),
            end_limit: default_limit(Moment::SessionEnded),
            started: false,
            ended: false,
        }
    }

    /// The same, for a stated bound on a `session-ended` hook that states none of its own.
    ///
    /// So that a test of a hook that outstays it does not have to wait the real bound out, as
    /// [`fire_within`] is for the turn's.
    pub fn ending_within(mut self, limit: Duration) -> Self {
        self.end_limit = limit;
        self
    }

    /// For an interface where a person can be asked: read the plugins' hooks and hold `account`,
    /// whose answers about them are the ones that count for this session at both ends
    /// (PLUGIN-7).
    ///
    /// [`Self::started_asking`] then puts the question for a plugin's `session-started` hook, and
    /// [`Self::ended`] fires a plugin's `session-ended` hook that already has a yes and asks about
    /// nothing. An interface that never calls this fires no plugin hook at either end: a one-shot
    /// run, an editor over ACP and the local host cannot put the question.
    pub fn keep_answers(&mut self, account: crate::chatgpt::AccountSession) {
        self.plugins = PluginHooks::read(self.home.as_deref());
        self.account = Some(account);
    }

    /// Whether a plugin carries a `session-started` hook that [`Self::started_asking`] may put a
    /// question about, so an interface draws its opening screen before the question.
    pub fn may_ask_at_start(&self) -> bool {
        !self.started
            && self.account.is_some()
            && self.plugins.declares(Moment::SessionStarted, None)
    }

    /// Whether [`Self::started`] is about to run a hook, so an interface can draw what the person
    /// is waiting on before the hook holds it back.
    pub fn will_start_a_hook(&self) -> bool {
        !self.started
            && self
                .hooks
                .firing(Moment::SessionStarted, None)
                .next()
                .is_some()
    }

    /// Fire `session-started`, and say what went wrong where something did.
    ///
    /// Once: a call after the first fires nothing, so an interface that begins another conversation
    /// inside the session it has open (`/resume`) cannot fire it a second time.
    pub fn started(&mut self) -> Vec<String> {
        self.started_watched(&mut |_| {})
    }

    /// [`Self::started`], telling `watch` as each hook starts and ends (HOOK-9).
    ///
    /// For an interface whose first turn is running while the hook does, such as a window, so the
    /// person is told what the turn is waiting on.
    pub fn started_watched(&mut self, watch: &mut dyn FnMut(Watch<'_>)) -> Vec<String> {
        if std::mem::replace(&mut self.started, true) {
            return Vec::new();
        }
        crate::turn::trouble_sentences(fire_watched(
            &self.hooks,
            Moment::SessionStarted,
            None,
            &self.directory,
            default_limit(Moment::SessionStarted),
            watch,
        ))
    }

    /// [`Self::started`] for an interface that called [`Self::keep_answers`] and holds a
    /// `confirmer` that can put the question: the person's own hooks fire as they do there, and a
    /// plugin's `session-started` hook fires after the same decision a turn's moments make
    /// ([`PluginHooks::firing`]), asking first where it has no answer.
    ///
    /// Where `confirmer` cannot ask, or no answers were kept, no plugin hook fires. The sentences
    /// include the one that names a plugin whose files no longer match its record.
    pub fn started_asking<C: crate::confirm::Confirmer + ?Sized>(
        &mut self,
        confirmer: &mut C,
    ) -> Vec<String> {
        self.started_asking_watched(confirmer, &mut |_| {})
    }

    /// [`Self::started_asking`], telling `watch` as each hook starts and ends (HOOK-9).
    ///
    /// Every question is answered before the first hook is announced, so nobody is told a hook is
    /// running while they are being asked about one. A hook answered no is never announced.
    pub fn started_asking_watched<C: crate::confirm::Confirmer + ?Sized>(
        &mut self,
        confirmer: &mut C,
        watch: &mut dyn FnMut(Watch<'_>),
    ) -> Vec<String> {
        let Some(account) = &self.account else {
            return self.started_watched(watch);
        };
        if std::mem::replace(&mut self.started, true) {
            return Vec::new();
        }
        let answers = account.plugin_hook_answers();
        let joined = self.plugins.joined_with(
            &self.hooks,
            Moment::SessionStarted,
            None,
            answers,
            confirmer,
        );
        let mut said = crate::turn::trouble_sentences(fire_watched(
            &joined,
            Moment::SessionStarted,
            None,
            &self.directory,
            default_limit(Moment::SessionStarted),
            watch,
        ));
        said.extend(answers.stopped_sentences());
        said
    }

    /// Fire `session-ended`, and say what went wrong where something did.
    ///
    /// Only for a session that fired `session-started`, so one that never began leaves nothing to
    /// end, and once however the interface is left.
    pub fn ended(&mut self) -> Vec<String> {
        if !self.started || std::mem::replace(&mut self.ended, true) {
            return Vec::new();
        }
        // Never a question: the interface is being left, with the terminal handed back or its input
        // ended. A plugin's hook fires only where an interface kept the answers and the hook
        // already has a yes, in this session or recorded (PLUGIN-7).
        let joined = match &self.account {
            Some(account) => self.plugins.joined_without_asking(
                &self.hooks,
                Moment::SessionEnded,
                account.plugin_hook_answers(),
                true,
            ),
            None => self.hooks.clone(),
        };
        let mut said = crate::turn::trouble_sentences(fire_within(
            &joined,
            Moment::SessionEnded,
            None,
            &self.directory,
            self.end_limit,
        ));
        if let Some(account) = &self.account {
            said.extend(account.plugin_hook_answers().stopped_sentences());
        }
        said
    }
}

/// How many `file-changed` entries a session keeps, so a file of them cannot become a directory
/// of paths looked at every few seconds. Entries past it, in the order the file lists them, are
/// not kept.
pub const MAX_WATCHED: usize = 8;

/// How often a watched file is looked at, which is how late a change is noticed.
pub const BETWEEN_LOOKS: Duration = Duration::from_secs(5);

/// The least time between the end of one run of an entry and the start of its next, so a command
/// that writes the file it is watching runs once in this time and not continuously.
pub const BETWEEN_RUNS: Duration = Duration::from_secs(5);

/// What one look at a watched file found: its size and modification time, or nothing where it is
/// not there. The whole of what is kept of it, so no byte of the file and no name the filesystem
/// produced reaches anything.
type Token = Option<(u64, std::time::SystemTime)>;

fn looked_at(path: &Path) -> Token {
    let found = std::fs::metadata(path).ok()?;
    Some((found.len(), found.modified().ok()?))
}

/// Whether a path a plugin names is a file below the directory the session opened in: not empty, not
/// absolute, with no `..` and no drive prefix. A plugin's text must not make the watcher look at a
/// file elsewhere, so an entry that fails this is not watched. The person's own entries are not
/// held to it.
fn stays_in_the_directory(path: &Path) -> bool {
    use std::path::Component;
    let mut named_something = false;
    for part in path.components() {
        match part {
            Component::Normal(_) => named_something = true,
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    named_something
}

/// Add to `watched` an entry for each `file-changed` hook of `plugins` (of the plugin named `only`
/// where one is named) whose path stays in `directory`, up to [`MAX_WATCHED`] entries in all, taking
/// the first look at each file now.
fn push_plugin_entries(
    watched: &mut Vec<Watched>,
    directory: &Path,
    plugins: &PluginHooks,
    only: Option<&str>,
    now: Instant,
) {
    for carried in plugins.entries_for(Moment::FileChanged) {
        if watched.len() >= MAX_WATCHED {
            break;
        }
        if only.is_some_and(|name| name != carried.plugin()) {
            continue;
        }
        let Some(named) = carried.hook().path() else {
            continue;
        };
        if !stays_in_the_directory(Path::new(named)) {
            continue;
        }
        let path = directory.join(named);
        watched.push(Watched {
            hook: carried.hook().clone(),
            plugin: Some(carried),
            seen: looked_at(&path),
            path,
            next_look: now + BETWEEN_LOOKS,
            pending: false,
            not_before: now,
        });
    }
}

struct Watched {
    hook: Hook,
    /// The plugin this entry came from and what an approval of it is a digest of. `None` for the
    /// person's own entry, which is never asked about.
    plugin: Option<Carried>,
    path: PathBuf,
    seen: Token,
    next_look: Instant,
    /// A change seen and not yet run, because the entry ran too lately to run again.
    pending: bool,
    /// Measured from the end of a run, so a command slower than the interval is not started again
    /// the moment it finishes.
    not_before: Instant,
}

/// The `file-changed` entries of a session, each looking at the one file it names (HOOK-2).
///
/// Looks and nothing else: a change is a size or modification time that differs between two looks,
/// and what a hook is told is the moment alone (HOOK-5), so no filesystem-produced string reaches
/// it and none reaches a turn. It begins no turn, as a watch a turn armed does
/// ([`crate::watch`]), and nothing it holds is written to disk, so it ends with the process
/// (FSWATCH-11).
pub struct FileChanged {
    watched: Vec<Watched>,
    directory: PathBuf,
    between_looks: Duration,
    /// The plugins' hooks, shared with each question put about one of them.
    plugins: std::sync::Arc<PluginHooks>,
    /// The session whose answers about plugin hooks hold. Set by an interface where a person can be
    /// asked, and by no other, so no other watches a file for a plugin.
    account: Option<crate::chatgpt::AccountSession>,
}

impl FileChanged {
    /// Read the entries for a session opened in `directory`, taking the first look at each file
    /// now. A relative path is the file in that directory.
    pub fn read(home: Option<&Path>, directory: &Path, now: Instant) -> Self {
        let watched = in_force(home)
            .firing(Moment::FileChanged, None)
            .filter_map(|hook| {
                let path = directory.join(hook.path()?);
                Some(Watched {
                    hook: hook.clone(),
                    plugin: None,
                    seen: looked_at(&path),
                    path,
                    next_look: now + BETWEEN_LOOKS,
                    pending: false,
                    not_before: now,
                })
            })
            .take(MAX_WATCHED)
            .collect();
        Self {
            watched,
            directory: directory.to_path_buf(),
            between_looks: BETWEEN_LOOKS,
            plugins: std::sync::Arc::default(),
            account: None,
        }
    }

    /// For an interface where a person can be asked: also watch the file each enabled plugin's
    /// `file-changed` hook names, up to the same [`MAX_WATCHED`] with the person's own entries
    /// first. A change to one fires its hook only after the decision of [`PluginHooks`], which
    /// asks first where there is no answer (PLUGIN-7), through [`Watching::serve`].
    pub fn with_plugins(
        mut self,
        home: Option<&Path>,
        account: crate::chatgpt::AccountSession,
        now: Instant,
    ) -> Self {
        let plugins = PluginHooks::read(home);
        push_plugin_entries(&mut self.watched, &self.directory, &plugins, None, now);
        self.plugins = std::sync::Arc::new(plugins);
        self.account = Some(account);
        self
    }

    /// The same, looking at the stated interval rather than every [`BETWEEN_LOOKS`], so a test does
    /// not wait the real one out.
    pub fn looking_every(mut self, interval: Duration) -> Self {
        self.between_looks = interval;
        for entry in &mut self.watched {
            entry.next_look = entry.next_look.min(Instant::now() + interval);
        }
        self
    }

    pub fn is_empty(&self) -> bool {
        self.watched.is_empty()
    }

    /// Look at each file whose look is due and run the entries whose file changed, once each however
    /// many changes the window held, and say what went wrong where something did.
    pub fn poll(&mut self, now: Instant) -> Vec<String> {
        self.poll_asking(now, &mut |_, _, _| false)
    }

    /// [`Self::poll`], where `ask` settles a plugin's entry that has no answer yet. It is handed the
    /// plugins' hooks, the entry and the session, and answers whether the entry may run.
    ///
    /// Everything else about a plugin's entry is decided here by [`PluginHooks::verdict`]: a tree
    /// that changed or a no stops it, a yes runs it. `ask` is reached only for an entry nobody has
    /// answered, and a `false` runs nothing.
    pub(crate) fn poll_asking(
        &mut self,
        now: Instant,
        ask: &mut dyn FnMut(
            &std::sync::Arc<PluginHooks>,
            &Carried,
            &crate::chatgpt::AccountSession,
        ) -> bool,
    ) -> Vec<String> {
        let mut fired = Vec::new();
        // The plugins found stale in this pass, read again once the loop has ended.
        let mut stale: Vec<String> = Vec::new();
        for entry in &mut self.watched {
            if now >= entry.next_look {
                entry.next_look = now + self.between_looks;
                let token = looked_at(&entry.path);
                if token != entry.seen {
                    entry.seen = token;
                    entry.pending = true;
                }
            }
            if entry.pending && now >= entry.not_before {
                entry.pending = false;
                if let (Some(carried), Some(account)) = (&entry.plugin, &self.account) {
                    let mut found_stale = false;
                    let may = match self.plugins.verdict(carried, account.plugin_hook_answers()) {
                        Verdict::Fire => true,
                        Verdict::Silent => {
                            // An entry read before an update, or before a remove and an add, is
                            // read again and run through the verdict once more, which asks.
                            if self.plugins.is_stale(carried) {
                                found_stale = true;
                                if !stale.iter().any(|name| name == carried.plugin()) {
                                    stale.push(carried.plugin().to_string());
                                }
                            }
                            false
                        }
                        Verdict::Ask => ask(&self.plugins, carried, account),
                    };
                    if found_stale {
                        entry.pending = true;
                    }
                    if !may {
                        continue;
                    }
                } else if entry.plugin.is_some() {
                    continue;
                }
                let began = Instant::now();
                let trouble = run(
                    &entry.hook,
                    &announcement(Moment::FileChanged),
                    &self.directory,
                    default_limit(Moment::FileChanged),
                    None,
                    None,
                );
                entry.not_before = now + began.elapsed() + BETWEEN_RUNS;
                fired.push(Fired {
                    program: entry.hook.run().first().cloned().unwrap_or_default(),
                    moment: Moment::FileChanged.as_str(),
                    trouble,
                });
            }
        }
        for plugin in &stale {
            self.refresh(plugin, now);
        }
        let mut said = crate::turn::trouble_sentences(fired);
        if let Some(account) = &self.account {
            said.extend(account.plugin_hook_answers().stopped_sentences());
        }
        said
    }

    /// Read the hooks of `plugin` again from its current files and watch those in place of the
    /// entries read before (PLUGIN-7, PLUGIN-9, HOOK-11).
    ///
    /// An entry whose watched path is the same keeps what it had seen, whether a change is waiting
    /// and when it may run next, so a change that was found is not lost and the entry that found it
    /// is still pending for the next pass, which asks. An entry the update removed is dropped, and
    /// one it added is watched under the limit and the rule that [`Self::with_plugins`] applies. The
    /// plugins held are replaced by the ones just read, so later verdicts compare with the digest
    /// the record holds now. Nothing is read out of the plugin's files except by the reader of
    /// hooks, and which entries are replaced was decided by comparing two digests.
    fn refresh(&mut self, plugin: &str, now: Instant) {
        let Some(home) = self.plugins.home().map(Path::to_path_buf) else {
            return;
        };
        let fresh = PluginHooks::read(Some(&home));
        let (old, mut kept): (Vec<Watched>, Vec<Watched>) = std::mem::take(&mut self.watched)
            .into_iter()
            .partition(|entry| {
                entry
                    .plugin
                    .as_ref()
                    .is_some_and(|carried| carried.plugin() == plugin)
            });
        let first_new = kept.len();
        push_plugin_entries(&mut kept, &self.directory, &fresh, Some(plugin), now);
        for entry in &mut kept[first_new..] {
            if let Some(before) = old.iter().find(|before| before.path == entry.path) {
                entry.seen = before.seen;
                entry.pending = before.pending;
                entry.not_before = before.not_before;
            }
        }
        self.watched = kept;
        self.plugins = std::sync::Arc::new(fresh);
    }
}

/// A question about a plugin's `file-changed` entry, sent by the thread that looks at the file to
/// the interface that holds the terminal.
struct Query {
    plugins: std::sync::Arc<PluginHooks>,
    carried: Carried,
    account: crate::chatgpt::AccountSession,
    reply: std::sync::mpsc::Sender<bool>,
}

/// A [`FileChanged`] looked at on a thread of its own, for an interface that has no turn to hold
/// open and must not stop drawing while a command runs.
///
/// What a hook said when it went wrong is collected by [`Self::said`]. Dropping it asks the thread
/// to stop; a command already running ends or reaches its bound (HOOK-7).
pub struct Watching {
    said: std::sync::mpsc::Receiver<Vec<String>>,
    queries: std::sync::mpsc::Receiver<Query>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Watching {
    /// Begin looking, or `None` where no entry is kept.
    pub fn begin(mut watched: FileChanged) -> Option<Self> {
        if watched.is_empty() {
            return None;
        }
        let (send, said) = std::sync::mpsc::channel();
        let (put, queries) = std::sync::mpsc::channel();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let asked = stop.clone();
        std::thread::spawn(move || {
            while !asked.load(std::sync::atomic::Ordering::Relaxed) {
                let trouble =
                    watched.poll_asking(Instant::now(), &mut |plugins, carried, account| {
                        // The question is put by the interface that holds the terminal. This thread
                        // waits for the answer, and a stop, a lost interface or no answer is a no.
                        let (reply, answer) = std::sync::mpsc::channel();
                        let query = Query {
                            plugins: plugins.clone(),
                            carried: carried.clone(),
                            account: account.clone(),
                            reply,
                        };
                        if put.send(query).is_err() {
                            return false;
                        }
                        loop {
                            match answer.recv_timeout(TICK) {
                                Ok(yes) => return yes,
                                Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                                    if !asked.load(std::sync::atomic::Ordering::Relaxed) => {}
                                Err(_) => return false,
                            }
                        }
                    });
                if !trouble.is_empty() && send.send(trouble).is_err() {
                    return;
                }
                std::thread::sleep(TICK);
            }
        });
        Some(Self {
            said,
            queries,
            stop,
        })
    }

    /// Put each question the thread is waiting on to `confirmer` and give it the answer, and say
    /// whether any was put, so the caller draws the screen again.
    ///
    /// The decision is [`PluginHooks::may_fire`], the same one a turn's moments make: the tree is
    /// hashed again, then the session's answer, then a recorded yes, then the question. Called by
    /// the interface that holds the terminal, between frames and never while a turn waits on an
    /// answer of its own.
    pub fn serve<C: crate::confirm::Confirmer + ?Sized>(&self, confirmer: &mut C) -> bool {
        let mut asked = false;
        while let Ok(query) = self.queries.try_recv() {
            asked = true;
            let yes = query.plugins.may_fire(
                &query.carried,
                query.account.plugin_hook_answers(),
                confirmer,
            );
            query.reply.send(yes).ok();
        }
        asked
    }

    /// What the entries have said since the last call.
    pub fn said(&self) -> Vec<String> {
        self.said.try_iter().flatten().collect()
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// A [`Watching`] whose sentences are handed to a sink on a thread of their own, for an interface
/// that has nowhere to draw them as they come (HOOK-2, HOOK-7).
///
/// The sink is called with what the entries said, each time something was said and never with
/// nothing, and once more after the stop is seen, so what was left is delivered before the thread
/// ends. It decides nothing from a hook's output (HOOK-6): the sentences are the driver's own and
/// reach the sink as they are, and the only thing tested is whether there are any.
///
/// Dropping it asks the looks to stop and waits for the thread that collects what the hooks said.
/// It does not wait for a hook that is running, which ends at its own bound (HOOK-7), and a pass
/// of the looks already under way may finish.
pub struct Looking {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Looking {
    /// How often what the entries said is collected and handed to the sink.
    const COLLECTING: Duration = Duration::from_millis(50);

    /// Begin looking, or `None` where `watched` keeps no entry.
    pub fn begin(
        watched: FileChanged,
        mut sink: impl FnMut(Vec<String>) + Send + 'static,
    ) -> Option<Self> {
        let watching = Watching::begin(watched)?;
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let asked = std::sync::Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            loop {
                let ending = asked.load(std::sync::atomic::Ordering::Relaxed);
                let said = watching.said();
                if !said.is_empty() {
                    sink(said);
                }
                if ending {
                    return;
                }
                std::thread::sleep(Self::COLLECTING);
            }
        });
        Some(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Looking {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            drop(thread.join());
        }
    }
}

/// One edge of a hook running, for whoever is drawing the wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Watch<'a> {
    /// About to start this program, for this moment. Said before anything is spawned.
    Starting {
        moment: &'static str,
        program: &'a str,
    },
    /// The hook is over, however it ended: finished, failed, never started, or stopped at its
    /// bound. Said after the process has been reaped.
    Over,
}

/// [`fire_within`], telling `watch` when each hook is about to start and when it is over.
///
/// So that a person can be told what holds the turn while it is held (HOOK-8). The two edges
/// carry the moment's own word and the program as the person's file spelled it, and nothing a
/// hook produced: no branch here or in a caller takes a hook's output or status as a reason.
///
/// The moment for a new checkout is [`fire_checkout_made`], which also hands its hooks the
/// directories they are for.
pub fn fire_watched(
    hooks: &Hooks,
    moment: Moment,
    tool: Option<&str>,
    directory: &Path,
    limit: Duration,
    watch: &mut dyn FnMut(Watch<'_>),
) -> Vec<Fired> {
    fire_each(hooks, moment, tool, directory, limit, None, None, watch)
}

/// [`fire_watched`], ending the hook that is running once `stop` reads true, and starting no later
/// one (HOOK-7).
///
/// `stop` is the person's own key. A hook the person stopped is ended with every program it started,
/// as one at its bound is, and is not reported as having failed.
pub fn fire_watched_until(
    hooks: &Hooks,
    moment: Moment,
    tool: Option<&str>,
    directory: &Path,
    limit: Duration,
    stop: Stop<'_>,
    watch: &mut dyn FnMut(Watch<'_>),
) -> Vec<Fired> {
    fire_each(
        hooks,
        moment,
        tool,
        directory,
        limit,
        None,
        Some(stop),
        watch,
    )
}

/// Run the hooks attached to [`Moment::CheckoutMade`], in the checkout, each handed the two
/// directories of `made` beside the moment (HOOK-5), telling `watch` as [`fire_watched`] does.
///
/// A function of its own rather than a payload [`fire_watched`] takes, so that the directories can
/// reach this moment's hooks and no other's.
pub fn fire_checkout_made(
    hooks: &Hooks,
    made: Made<'_>,
    limit: Duration,
    watch: &mut dyn FnMut(Watch<'_>),
) -> Vec<Fired> {
    fire_checkout_made_until(hooks, made, limit, None, watch)
}

/// [`fire_checkout_made`], ending the hook that is running once `stop` reads true, when there is
/// one, and starting no later one (HOOK-7).
pub fn fire_checkout_made_until(
    hooks: &Hooks,
    made: Made<'_>,
    limit: Duration,
    stop: Option<Stop<'_>>,
    watch: &mut dyn FnMut(Watch<'_>),
) -> Vec<Fired> {
    fire_each(
        hooks,
        Moment::CheckoutMade,
        None,
        made.checkout,
        limit,
        Some(made),
        stop,
        watch,
    )
}

/// Run each hook `moment` selects, one after the other, handing `made` to each where there is any.
///
/// Once `stop` reads true, the hook running is ended and no later one is started: the display is
/// not told about a hook that never began.
#[expect(
    clippy::too_many_arguments,
    reason = "the moment's selection, the hook's directory, bound and handed directories, the stop and the display's watcher are each a caller's"
)]
fn fire_each(
    hooks: &Hooks,
    moment: Moment,
    tool: Option<&str>,
    directory: &Path,
    limit: Duration,
    made: Option<Made<'_>>,
    stop: Option<Stop<'_>>,
    watch: &mut dyn FnMut(Watch<'_>),
) -> Vec<Fired> {
    if hooks.is_empty() {
        return Vec::new();
    }
    let said = announcement(moment);
    hooks
        .firing(moment, tool)
        .filter_map(|hook| {
            if stop.is_some_and(|stopped| stopped()) {
                return None;
            }
            let program = hook.run().first().cloned().unwrap_or_default();
            watch(Watch::Starting {
                moment: moment.as_str(),
                program: &program,
            });
            let trouble = run(hook, &said, directory, limit, made, stop);
            watch(Watch::Over);
            Some(Fired {
                program,
                moment: moment.as_str(),
                trouble,
            })
        })
        .collect()
}

/// The whole of what a hook is told, as one line of JSON.
///
/// Built from the moment's own word, which is a literal of this crate's. Nothing a model wrote and
/// nothing read out of a file is in it, so there is no question of what a hook is told: the same
/// line for a moment, forever, whatever the turn was doing.
///
/// An object rather than the bare word so the line has somewhere to grow a second key without every
/// hook that reads the first having to be taught that the shape changed.
fn announcement(moment: Moment) -> String {
    format!("{{\"event\":\"{}\"}}\n", moment.as_str())
}

/// The program a hook starts, or `None` when its bare name is found only where a confined stage may
/// write.
///
/// A name with a separator in it is the person's own path, absolute or relative to the directory the
/// hook runs in (HOOK-4), and `PATH` plays no part in it. A bare name is looked up as every program
/// bravebot starts unconfined is (SANDBOX-30), so a `.venv/bin/ruff` written by a stage is not the
/// `ruff` that runs.
fn program_to_start(program: &str) -> Option<PathBuf> {
    if crate::programs::has_separator(program) {
        return Some(PathBuf::from(program));
    }
    bravebot_sandbox::programs::find(OsStr::new(program))
}

/// The only variables a hook a plugin carried inherits from this process, each where this process
/// holds it, and the reduced `PATH` the start gives it (HOOK-4): where the account's home,
/// temporary files and shell are, who it is, the terminal type, the time zone and the language, and
/// on Windows the names a program there needs to start. The rest of this process's environment stays
/// here, so a socket that reaches an agent (`SSH_AUTH_SOCK`) or a daemon (`DOCKER_HOST`) and a
/// token a person exported are not handed to a program they only read the argv of. The runtime
/// directory (`XDG_RUNTIME_DIR`) is not among them: it holds the sockets of a rootless container
/// daemon, the GPG agent and the SSH agent. A `checkout-made` hook is also given the checkout and
/// the working directory (`CHECKOUT_VARIABLE`, `WORKING_DIRECTORY_VARIABLE`), which the start sets
/// after this list, for a plugin's hook as for the person's own.
const PLUGIN_HOOK_PASSED: [&str; 18] = [
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "TERM",
    "TZ",
    "TMPDIR",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "LC_MESSAGES",
    "USERPROFILE",
    "SystemRoot",
    "ComSpec",
    "PATHEXT",
    "TEMP",
    "TMP",
    "APPDATA",
];

/// Start one hook, hand it the line, and wait for it.
fn run(
    hook: &Hook,
    said: &str,
    directory: &Path,
    default: Duration,
    made: Option<Made<'_>>,
    stop: Option<Stop<'_>>,
) -> Option<Trouble> {
    let limit = hook.timeout().unwrap_or(default);
    let (program, arguments) = hook.run().split_first()?;
    let Some(program) = program_to_start(program) else {
        return Some(Trouble::NotStarted(
            std::io::Error::from(std::io::ErrorKind::NotFound).to_string(),
        ));
    };
    // `program_to_start` gives the person's own path, which has a separator, or an absolute path
    // from the lookup, so a bare name is refused here only if that changes.
    let Some(resolved) = bravebot_sandbox::programs::Resolved::named_by_person(program) else {
        return Some(Trouble::NotStarted(
            std::io::Error::from(std::io::ErrorKind::NotFound).to_string(),
        ));
    };
    // Without this agent's own credentials, and with the names the hook starts itself (an `env`
    // shebang, a launcher) searching only the entries the lookup above searches, whether it was
    // named bare or by a path (SANDBOX-30).
    let withheld = bravebot_config::scrub::withheld();
    // A hook a plugin carried is somebody else's program, so it inherits the names of
    // `PLUGIN_HOOK_PASSED` and no others, and holds no name that reaches an agent or a daemon
    // (HOOK-4); a `checkout-made` hook is then given the checkout and the working directory as
    // well. The person's own hook keeps the environment it was started from.
    let inherits = if hook.is_from_a_plugin() {
        bravebot_sandbox::programs::Inherits::Only(&PLUGIN_HOOK_PASSED)
    } else {
        bravebot_sandbox::programs::Inherits::Without(&withheld)
    };
    let mut command = bravebot_sandbox::programs::start(
        &resolved,
        inherits,
        bravebot_sandbox::programs::SearchPath::Reduced,
        // A hook is a command the person wrote for themselves (SANDBOX-30).
        bravebot_sandbox::programs::CodeSelectors::Kept,
    );
    // The vector, never a string. There is no shell between the file and the process, so an
    // argument holding a space or a semicolon is one argument and arrives as one.
    command.args(arguments).current_dir(directory);
    // A group of its own, so the time limit can end the programs the hook started along with it:
    // `Child::kill` ends only the one the person named. A run stage does the same.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    // The directories as the bytes the file system holds, so a name that is not text reaches the
    // hook as it is, and without the `\\?\` Windows puts before a resolved path, which a batch file
    // or `cmd` does not take.
    if let Some(made) = made {
        let spelled = |directory: &Path| {
            bravebot_sandbox::rules::without_verbatim_prefix(directory.to_path_buf())
        };
        command
            .env(CHECKOUT_VARIABLE, spelled(made.checkout))
            .env(WORKING_DIRECTORY_VARIABLE, spelled(made.working_directory));
    }
    command
        .stdin(Stdio::piped())
        // Discarded rather than inherited or collected. Inherited, a hook would draw over the
        // interface; collected, something here would be holding output nothing is allowed to read.
        // A hook with something to say says it the way any other program on the machine does.
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    let mut child = match start(&mut command) {
        Ok(child) => child,
        Err(problem) => return Some(Trouble::NotStarted(problem.to_string())),
    };

    // Written and then dropped, so a hook reading to end-of-file gets one. The line is a few dozen
    // bytes, which no pipe buffer has ever been too small for, and a hook that exits without
    // reading it closes the pipe: that is a write that fails, and a hook which did not want to be
    // told is not a hook that went wrong.
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(said.as_bytes());
    }

    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return None,
            Ok(Some(status)) => return Some(Trouble::Ended(status.to_string())),
            // A child we cannot ask about is not one to keep waiting for.
            Err(problem) => return Some(Trouble::Ended(problem.to_string())),
            Ok(None) => {}
        }
        // The person's own key. Read the same way the limit is, and ending the hook the same way,
        // so the programs it started end with it. Nothing is said about it: a stop the person asked
        // for is not the hook failing.
        if stop.is_some_and(|stopped| stopped()) {
            end(&mut child);
            return None;
        }
        if started.elapsed() >= limit {
            end(&mut child);
            return Some(Trouble::Stopped(limit));
        }
        std::thread::sleep(TICK);
    }
}

/// A hook that has been started, and what ending it reaches.
///
/// On Unix the process leads a group of its own. On Windows it is in a job of its own. Either way
/// ending it ends the programs it started.
#[cfg(unix)]
type Started = std::process::Child;

/// See the Unix definition.
#[cfg(windows)]
type Started = bravebot_sandbox::process::JobChild;

/// Start `command`, in the group (Unix) or the job (Windows) that [`end`] ends.
fn start(command: &mut std::process::Command) -> std::io::Result<Started> {
    #[cfg(unix)]
    {
        bravebot_sandbox::process::starting_a_program(|| command.spawn())
    }
    // The job is made, and the process put in it before it runs, inside the same gate a start of a
    // program takes.
    #[cfg(windows)]
    {
        bravebot_sandbox::process::spawn_in_a_job(command)
    }
}

/// End a hook that is still running, with every program it started, and reap it.
fn end(child: &mut Started) {
    // The group first. The child has not been waited for, so its number still names its group and
    // cannot belong to anything else.
    #[cfg(unix)]
    if let Some(group) = i32::try_from(child.id())
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    {
        rustix::process::kill_process_group(group, rustix::process::Signal::KILL).ok();
    }
    // On Windows this ends the job, which holds every program the hook started.
    let _ = child.kill();
    // Reaped rather than left. The turn goes on for as long as the session does, and a hook firing
    // every round would otherwise leave one zombie per round behind it.
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// HOOK-5: the line is built from the moment's own word and holds nothing else.
    #[test]
    fn the_line_a_hook_is_told_is_built_from_the_moment_alone() {
        assert_eq!(
            announcement(Moment::TurnStarted),
            "{\"event\":\"turn-started\"}\n"
        );
        assert_eq!(
            announcement(Moment::ToolFinished),
            "{\"event\":\"tool-finished\"}\n"
        );
        assert_eq!(
            announcement(Moment::TurnFinished),
            "{\"event\":\"turn-finished\"}\n"
        );
        assert_eq!(
            announcement(Moment::CheckoutMade),
            "{\"event\":\"checkout-made\"}\n"
        );
        assert_eq!(
            announcement(Moment::Compacted),
            "{\"event\":\"compacted\"}\n"
        );
        assert_eq!(
            announcement(Moment::SessionStarted),
            "{\"event\":\"session-started\"}\n"
        );
        assert_eq!(
            announcement(Moment::SessionEnded),
            "{\"event\":\"session-ended\"}\n"
        );
        assert_eq!(
            announcement(Moment::FileChanged),
            "{\"event\":\"file-changed\"}\n"
        );
    }

    /// HOOK-7, HOOK-10: a session begins holding its end to the bound that moment has by default,
    /// five seconds, which is the bound a front end is told. The regression it rejects is a bound
    /// of its own at the start of a session, which the tests that pass a short one in its place
    /// would not see.
    #[test]
    fn a_session_begins_holding_its_end_to_the_bound_that_moment_has() {
        let moments = SessionMoments::read(None, Path::new("."));

        assert_eq!(moments.end_limit, default_limit(Moment::SessionEnded));
        assert_eq!(moments.end_limit, Duration::from_secs(5));
    }

    /// SANDBOX-30: a hook's bare program name is looked up as every program started unconfined is,
    /// so a file a confined stage wrote under that name is never the one that runs. The test binary
    /// runs again with `PATH` holding a directory the session keeps out ahead of an installed one.
    /// `only-planted` exists in the kept-out directory alone and must not start at all. `in-both`
    /// exists in each and must start the installed one. A lookup that searched `PATH` itself runs
    /// the planted files and fails the child.
    #[cfg(unix)]
    #[test]
    fn a_hook_named_bare_never_starts_a_file_found_only_where_a_stage_may_write() {
        use std::os::unix::fs::PermissionsExt;
        const TEST: &str = "hooks::tests::a_hook_named_bare_never_starts_a_file_found_only_where_a_stage_may_write";
        const SESSION: &str = "BRAVEBOT_TEST_HOOK_KEPT_OUT_SESSION";

        if let Some(session) = std::env::var_os(SESSION) {
            let session = PathBuf::from(session);
            bravebot_sandbox::programs::keep_out(&session);
            std::fs::write(session.join("ran"), "").unwrap();

            let fire_one = |name: &str| {
                let hooks = Hooks::parse(&format!(
                    r#"{{"hooks": [{{"on": "turn-finished", "run": ["{name}"]}}]}}"#
                ));
                fire(&hooks, Moment::TurnFinished, None, &session)
            };
            let only_planted = fire_one("only-planted");
            let in_both = fire_one("in-both");

            assert!(
                matches!(only_planted[0].trouble, Some(Trouble::NotStarted(_))),
                "a hook found only where a stage may write was started: {only_planted:?}"
            );
            assert!(
                !session.join("planted-ran").exists(),
                "the planted program ran"
            );
            assert_eq!(in_both[0].trouble, None, "{in_both:?}");
            assert!(
                session.join("installed-ran").exists(),
                "the installed program did not run"
            );
            return;
        }

        let session = crate::testutil::scratch_dir("hooks-kept-out-session");
        let system = crate::testutil::scratch_dir("hooks-kept-out-system");
        let _ = std::fs::remove_dir_all(&session);
        let _ = std::fs::remove_dir_all(&system);
        let planted = session.join(".venv/bin");
        std::fs::create_dir_all(&planted).unwrap();
        std::fs::create_dir_all(&system).unwrap();
        let write = |directory: &Path, name: &str, marker: &str| {
            let file = directory.join(name);
            std::fs::write(
                &file,
                format!("#!/bin/sh\n: > '{}'\n", session.join(marker).display()),
            )
            .unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        write(&planted, "only-planted", "planted-ran");
        write(&planted, "in-both", "planted-ran");
        write(&system, "in-both", "installed-ran");
        let path = std::env::join_paths([planted, system.clone()]).unwrap();

        // nosemgrep: rust.lang.security.current-exe.current-exe
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", TEST, "--test-threads=1", "--nocapture"])
            .env(SESSION, &session)
            .env("PATH", &path)
            .output()
            .unwrap();

        let ran = session.join("ran").exists();
        let report = String::from_utf8_lossy(&child.stderr).into_owned();
        let _ = std::fs::remove_dir_all(&session);
        let _ = std::fs::remove_dir_all(&system);
        assert!(ran, "the child did not run the test: {report}");
        assert!(child.status.success(), "{report}");
    }

    /// SANDBOX-30: a hook that is a script with an `env` shebang, or a launcher that runs another
    /// program by name, looks that program up on the `PATH` the hook was started with. An
    /// interpreter a confined stage wrote into a directory the session keeps out, first on that
    /// `PATH`, must not be the one that runs: the hook is started unconfined, with the person's
    /// access to `~/.ssh` and `~/.aws`. The test binary runs again with `PATH` holding the
    /// session's `.venv/bin`, an installed directory and the system directories, in that order.
    /// `env-hook` is `#!/usr/bin/env interp` and sits in the installed directory, where each
    /// `interp` records that it ran. It is named bare and then by its absolute path, since a hook
    /// started either way looks its interpreter up through the same `PATH`. A hook started with
    /// bravebot's whole `PATH` runs the planted `interp`.
    #[cfg(unix)]
    #[test]
    fn a_hook_that_starts_another_program_by_name_never_runs_one_a_stage_may_have_written() {
        use std::os::unix::fs::PermissionsExt;
        const TEST: &str = "hooks::tests::a_hook_that_starts_another_program_by_name_never_runs_one_a_stage_may_have_written";
        const SESSION: &str = "BRAVEBOT_TEST_HOOK_INTERPRETER_SESSION";
        const INSTALLED: &str = "BRAVEBOT_TEST_HOOK_INTERPRETER_INSTALLED";

        if let Some(session) = std::env::var_os(SESSION) {
            let session = PathBuf::from(session);
            let installed = PathBuf::from(std::env::var_os(INSTALLED).unwrap());
            bravebot_sandbox::programs::keep_out(&session);
            std::fs::write(session.join("ran"), "").unwrap();

            let absolute = installed.join("env-hook");
            for name in ["env-hook", absolute.to_str().unwrap()] {
                let hooks = Hooks::parse(&format!(
                    r#"{{"hooks": [{{"on": "turn-finished", "run": [{name:?}]}}]}}"#
                ));
                let fired = fire(&hooks, Moment::TurnFinished, None, &session);

                assert_eq!(
                    fired[0].trouble, None,
                    "the hook named {name} did not run to its end: {fired:?}"
                );
                assert!(
                    !session.join("planted-ran").exists(),
                    "the hook named {name} looked its interpreter up in a directory a stage may write"
                );
                assert!(
                    session.join("installed-ran").exists(),
                    "the hook named {name} did not run the installed interpreter"
                );
                std::fs::remove_file(session.join("installed-ran")).unwrap();
            }
            return;
        }

        let session = crate::testutil::scratch_dir("hooks-interpreter-session");
        let installed = crate::testutil::scratch_dir("hooks-interpreter-installed");
        for directory in [&session, &installed] {
            let _ = std::fs::remove_dir_all(directory);
        }
        let planted = session.join(".venv/bin");
        std::fs::create_dir_all(&planted).unwrap();
        std::fs::create_dir_all(&installed).unwrap();
        let write = |directory: &Path, name: &str, body: String| {
            let file = directory.join(name);
            std::fs::write(&file, body).unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        let records =
            |marker: &str| format!("#!/bin/sh\n: > '{}'\n", session.join(marker).display());
        write(&planted, "interp", records("planted-ran"));
        write(&installed, "interp", records("installed-ran"));
        write(
            &installed,
            "env-hook",
            "#!/usr/bin/env interp\n".to_string(),
        );
        let path = std::env::join_paths([
            planted,
            installed.clone(),
            PathBuf::from("/usr/bin"),
            PathBuf::from("/bin"),
        ])
        .unwrap();

        // nosemgrep: rust.lang.security.current-exe.current-exe
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", TEST, "--test-threads=1", "--nocapture"])
            .env(SESSION, &session)
            .env(INSTALLED, &installed)
            .env("PATH", &path)
            .output()
            .unwrap();

        let ran = session.join("ran").exists();
        let report = String::from_utf8_lossy(&child.stderr).into_owned();
        for directory in [&session, &installed] {
            let _ = std::fs::remove_dir_all(directory);
        }
        assert!(ran, "the child did not run the test: {report}");
        assert!(child.status.success(), "{report}");
    }

    /// HOOK-4: a path with a separator is the person's own, relative to the directory the hook runs
    /// in, and `PATH` plays no part in it. Searching for it as a bare name would find nothing.
    #[cfg(unix)]
    #[test]
    fn a_hook_named_by_a_path_is_not_looked_up() {
        assert_eq!(
            program_to_start("./tools/format"),
            Some(PathBuf::from("./tools/format"))
        );
        assert_eq!(
            program_to_start("/usr/bin/true"),
            Some(PathBuf::from("/usr/bin/true"))
        );
    }

    /// HOOK-7: a turn with no hooks declared starts no process and looks at no moment.
    #[test]
    fn a_file_that_declared_nothing_fires_nothing() {
        let fired = fire(&Hooks::default(), Moment::TurnStarted, None, Path::new("."));
        assert!(fired.is_empty());
    }
}
