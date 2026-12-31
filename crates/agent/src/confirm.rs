//! Asking the user to approve an effect, and putting the planner's questions to them.
//!
//! Four questions travel this way, and they differ in what is at stake. A write and a run ask for
//! permission, and the answer decides whether an effect happens. A question the planner posed asks
//! for information, and the answer decides nothing on its own: it is text the model reads. What
//! they share is consent, so all three live here rather than in [`crate::report`], which announces
//! and expects no reply.
//!
//! A model-proposed write path cannot be promoted the way a read path can: a read that
//! goes to the wrong file wastes a step, while a write to the wrong file destroys work.
//! So the trust for a write comes from a person.
//!
//! The approval is what mints the endorsement. That endorsement is single-use and bound to
//! the exact path shown, so an approval cannot be replayed against a second write or
//! redirected to a different file after the fact.
//!
//! What is shown is a diff, not a body. An approval the reviewer cannot actually read is
//! decorative, and a whole-file body asks them to spot the difference themselves.

use crate::diff::Diff;
use bravebot_core::Pipeline;
use bravebot_core::ask::{Answer, Asking};
use bravebot_core::remembered::{RememberedLine, Scope, scopes};
use bravebot_core::vetting::Verdict;
use bravebot_i18n::t;
use bravebot_sandbox::scope::Requested;
use std::fmt;

/// How a proposed write came about.
///
/// A reviewer needs this distinction: an edit replaces a passage the model located, while
/// an overwrite discards whatever the file held. The resulting diff may look similar, so
/// the intent is carried explicitly rather than inferred from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    /// A file that does not exist yet.
    Create,
    /// A whole-file replacement.
    Overwrite,
    /// A targeted replacement of matched text.
    Edit,
    /// The file is deleted, which an apply of a checkout does for a file deleted there
    /// (CHECKOUT-14). No tool a model calls directly raises it, and of the permission modes only
    /// planning, which refuses it, and bypassing, which approves it, answer it (MODE-2).
    Remove,
}

impl Intent {
    /// `Overwrite` where the path already names a file, and `Create` where it does not.
    pub(crate) fn of_a_write(replaces: bool) -> Self {
        if replaces {
            Self::Overwrite
        } else {
            Self::Create
        }
    }
}

/// A write the model has asked to perform.
///
/// `path` and `contents` are untrusted strings at this point. They are shown to a person
/// precisely because nothing else can vouch for them. `contents` is always the complete
/// resulting file, including for an edit, so a reviewer sees the outcome rather than
/// having to apply a patch mentally.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteRequest {
    /// Workspace-relative path, as the model proposed it.
    pub path: String,
    /// The complete body that would end up on disk.
    pub contents: String,
    /// The current contents, when the file already exists, so a reviewer can see what
    /// would be lost.
    pub existing: Option<String>,
    /// The comparison of the two, made before either was released.
    ///
    /// Carried rather than computed here. This is the driver, and a diff is a search of the
    /// bytes on both sides: counting them, comparing them line by line and grouping what it
    /// finds. Doing that from `contents` and `existing` would be reading content released for a
    /// screen, which is the read `docs/specs/labels.md` LABEL-6 refuses. So the comparison is
    /// made in the policy layer while both sides are still labelled, recorded where it happens,
    /// and arrives here already done.
    pub diff: Diff,
    pub intent: Intent,
    /// Whether the body came from somewhere nobody vouched for.
    ///
    /// Shown to the reviewer as untrusted wherever it is drawn. Reading a diff of a file the
    /// model never saw is a different act from reviewing the model's own work, and the screen
    /// should not make the two look alike.
    pub untrusted: bool,
    /// What the isolated processor that produced the body said about it, where one produced it.
    ///
    /// The claim, drawn beside the evidence. A remark is free text a processor authors, nothing
    /// checks it against the document it accompanies and nothing could, so it used to reach the
    /// transcript when the processor returned and be some way up the screen by the time this
    /// question arrived. A person then read the diff with no claim to check it against. Here the
    /// two are one screen: a remark saying a typo was fixed sits above the lines that changed.
    ///
    /// It decides nothing. No gate reads it, the approval is given from the diff, and a write
    /// goes the same way with it as without it.
    pub remark: Option<Remark>,
    /// What the credential scan inferred about this body, where it inferred anything.
    ///
    /// Only the findings a person decides about: a name that says secret beside a value rare enough
    /// to be one. A value that declared itself a credential is refused before this question is
    /// ever put, so nothing listed here is something an approval could let through. See
    /// [`bravebot_core::credentials::Scanned::refused`].
    ///
    /// Each entry is already a kind, a location and a masked preview, so drawing one repeats no
    /// part of the value. They belong on this screen rather than in the transcript because the
    /// decision is about these lines: somebody weighing a `POSTGRES_PASSWORD` wants the diff in
    /// front of them while they weigh it.
    pub credentials: Vec<String>,
    /// Whether the destination is a path where a write runs code later (MODE-2, PERM-9).
    ///
    /// Decided from the routing path and the name it lands on, never from the body. A mode that
    /// answers writes does not answer one of these, and an unattended confirmer refuses it.
    pub protected: bool,
    /// Whether the prompt may offer to stop asking, for the rest of the session, about what the
    /// scan finds in writes to this file ([CRED-13]).
    ///
    /// True exactly where `credentials` is not empty and the write lands somewhere the driver can
    /// name in full. The answer is kept against that full path rather than against `path`, so a
    /// false here means the key is not drawn and an answer carrying it anyway grants nothing.
    ///
    /// [CRED-13]: ../../../docs/specs/credential-protection.md
    pub may_always: bool,
    /// Where an answer that outlives the session would be written, where one may be.
    ///
    /// `Some` only where `may_always` is true, the session can keep such a record at all, and the
    /// file is inside the directory the record belongs to. The path rather than a flag for the
    /// reason [`RunRequest::record`] carries one: a person cannot endorse a record they were not
    /// shown.
    pub record: Option<std::path::PathBuf>,
    /// Whether the driver's own record holds a write to this path in the working directory after
    /// the checkout the body comes from was made (CHECKOUT-14).
    ///
    /// The one thing the driver can say about whether the file changed since: it compares no
    /// bytes, and the person judges from the difference they are shown.
    pub written_since_checkout: bool,
    /// Whether the prompt may offer to open the body in the person's editor and write what they
    /// save ([WRITE-7]).
    ///
    /// True exactly where the body is the planner's own `contents` and carries the integrity of a
    /// context nothing untrusted has been shown to. A body that came from a quarantined reference
    /// is never offered: the text a person saved from it would still be made of bytes nobody read,
    /// and trusting it would promote them. A front end that cannot hand the person an editor
    /// ignores this, and an answer carrying an edit where this is false writes nothing.
    ///
    /// [WRITE-7]: ../../../docs/specs/tools/write-file.md
    pub may_edit: bool,
    /// What approving this write also sends to an external service, where it sends anything.
    ///
    /// `Some` for a call that spends the person's account at a model: the text of the request that
    /// leaves the machine once the person says yes. It is the matter being approved, so a front end
    /// draws it with the destination ([PROMPT-1]) and a front end that cannot draw it does not put
    /// the question to a device. It does not change what the approval is bound to, which is the
    /// path. Its presence keeps the question off a connected device, which cannot draw it
    /// (`local_only` in the UI bridge).
    ///
    /// [PROMPT-1]: ../../../docs/specs/prompting.md
    pub outgoing: Option<Outgoing>,
}

/// The request an approved write sends to an external service, as the person is shown it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outgoing {
    /// The service the request goes to, as the model and host the person chose.
    pub to: String,
    /// The text sent, released for the screen the approval is read on.
    pub text: String,
}

/// What a processor said about the document it produced, released for the screen an approval is
/// read on.
///
/// The same three things [`crate::report::Shown`] carries about any quarantined preview, and
/// drawn the same way: the words are the interface's, since the only fixed parts of this are
/// that it is untrusted and that no model may be sent to read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remark {
    /// The first lines of it, each already trimmed to a sensible width.
    pub preview: Vec<String>,
    /// How many lines there are altogether, so the drawing can say what it left out.
    pub lines: usize,
    /// The label it carries, in the same short form the trail uses.
    pub label: String,
}

impl WriteRequest {
    /// Whether this would replace an existing file rather than create a new one.
    pub fn is_overwrite(&self) -> bool {
        self.existing.is_some()
    }

    /// What the write does to the file's line terminators, where a person would want to be told.
    ///
    /// Read from the comparison, which saw both sides before either was released, so this reads no
    /// content. The diff compares lines without their terminators, so a change that only swaps
    /// `\r\n` for `\n` has no added or removed line and would otherwise show nothing. A write
    /// between files that both end in `\n` has nothing to say.
    pub fn line_endings_note(&self) -> Option<String> {
        use crate::diff::LineEnding::{Crlf, Lf, Mixed};
        let name = |ending| match ending {
            Lf => "LF",
            Crlf => "CRLF",
            Mixed => "LF+CRLF",
        };
        let (before, after) = self.diff.line_endings();
        match (before, after) {
            (_, None) | (Some(Lf), Some(Lf)) | (None, Some(Lf)) => None,
            (Some(kept), Some(now)) if kept == now => {
                Some(t!(write_line_endings_kept, ending = name(now)))
            }
            (Some(was), Some(now)) => Some(t!(
                write_line_endings_changed,
                from = name(was),
                to = name(now)
            )),
            (None, Some(now)) => Some(t!(write_line_endings_new, ending = name(now))),
        }
    }

    /// A short description for a prompt line.
    ///
    /// Formats the counts the comparison already carries. It reads no content: a create has
    /// every one of its lines added, so the count a new file is described by is the same
    /// number, taken from the same place.
    pub fn summary(&self) -> String {
        let verb = match self.intent {
            Intent::Create => "create",
            Intent::Overwrite => "overwrite",
            Intent::Edit => "edit",
            Intent::Remove => "remove",
        };
        match self.intent {
            Intent::Create => {
                let lines = self.diff.added();
                format!("create {} ({lines} lines)", shown_name(&self.path))
            }
            _ => format!(
                "{verb} {} (+{} -{})",
                shown_name(&self.path),
                self.diff.added(),
                self.diff.removed()
            ),
        }
    }
}

/// A pipeline the model has asked to run.
///
/// Carries the [`Plan`](bravebot_core::command::Plan) itself rather than a rendering of it, because
/// the whole point of an argv vector is that the boundaries between arguments are real: a reviewer
/// is shown each argument as its own thing, and nothing has to trust a rendering to have got the
/// boundaries right.
///
/// There is no `needs_approval` field, and there is no variant of this that skips the prompt.
/// Every run asks. See [`bravebot_core::policy::Policy::plan_needs_approval`] for why that has no
/// exceptions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRequest {
    /// The plan, exactly as it will be executed.
    ///
    /// The plan and not the line. Two lines that compile alike are one thing to agree to, and a
    /// person reading the text rather than the plan would be answering for something else.
    pub plan: bravebot_core::command::Plan,
    /// Where an answer that outlives the session would be written, where one may be.
    ///
    /// `Some` exactly where the prompt may offer to remember this line: a session that can keep
    /// such a record at all, and a plan the policy will still consult one for. `None` everywhere
    /// else, and the key is not drawn.
    ///
    /// The path rather than a flag, because the prompt has to show where the record goes. A person
    /// cannot endorse a record they were not shown, and deleting a line from that file is the way
    /// back from having pressed the key.
    pub record: Option<std::path::PathBuf>,
    /// Where a pattern would be written, where this line's arguments will differ next time.
    ///
    /// `Some` exactly where the prompt says so: the same binary has already been put to this
    /// person in this session under a different argument list, and there is a settings file to
    /// name. `None` everywhere else, and nothing about patterns is drawn at all.
    ///
    /// The path rather than a flag, for the reason [`RunRequest::record`] carries one: the advice
    /// is to edit a file, and advice that does not say which file is a chore handed over twice.
    /// The two are independent. A line can repeat and vary in one session, so a prompt may offer
    /// the key and give the advice together, and the key still covers only the line on screen.
    pub pattern: Option<std::path::PathBuf>,
    /// The reference whose contents go to the first step's standard input, where the call named one.
    ///
    /// Shown because it is routing the planner chose and this prompt is where it is endorsed. The
    /// plan carries the *label* of those bytes, which is what decides whether the question has to
    /// be asked at all; it does not carry where they came from, and a person told only that a
    /// program is being fed something has not been told what.
    ///
    /// The reference name, never the bytes. The name is the driver's own, minted when the slot was
    /// written, so there is nothing of the content in it. What the contents are is
    /// `read_output`'s question and is asked separately.
    pub stdin: Option<String>,
    /// What the programs of this plan are confined to, or `None` where the turn starts them with
    /// the access the user's own shell has.
    ///
    /// Built by the same [`crate::confine::Confinement`] that builds each stage's profile, from
    /// the same steps, so the prompt cannot say a program is confined when the executor starts it
    /// unconfined, nor the other way. `None` is the one thing a front end may describe as not
    /// sandboxed.
    pub confined: Option<Confined>,
    /// Where an answer that remembers the reach the planner asked for would be written, where one
    /// may be.
    ///
    /// `Some` exactly where the prompt may offer `m` and `e`: a session that keeps a record of
    /// reach at all, with a session to key a session-long answer to. The path rather than a flag,
    /// for the reason [`RunRequest::record`] carries one.
    pub reach_record: Option<std::path::PathBuf>,
    /// Whether the planner asked for this one line to start with no profile (SANDBOX-29).
    ///
    /// The prompt says so and offers no answer that lasts past the line: nothing recorded can
    /// stand for the same line run under a profile, and no answer remembers a request to run
    /// without one. [`RunRequest::confined`] is `None` for such a line, since its stages start
    /// with no profile.
    pub unconfined: bool,
    /// The keys the prompt may offer the person to choose between for the owner a `git` push of
    /// this line leaves to ssh, where it may offer them (SANDBOX-16).
    ///
    /// `Some` exactly where the digits are bound: a confined line whose one unchosen owner ssh
    /// could offer two or more keys, in a session that may write the answer down. The acting layer
    /// reads the answer against this list and not against what was drawn.
    pub key_choice: Option<Box<KeyChoice>>,
    /// What the auto mode's classifier said about this line, or that it was not asked (AUTO-3).
    ///
    /// A closed word that the driver reads and a mode other than auto ignores, so a word on a
    /// request cannot answer in a session that did not ask for a classifier.
    pub classified: Classified,
    /// Whether a file this line redirects output into is a protected path (PERM-9), as typed, as
    /// it lands after links are followed, or under another name of a file with several hard links.
    ///
    /// Derived by the driver from the plan's destinations and the file system, never from a byte
    /// of any file. Auto does not answer such a line, whatever the classifier said, and the
    /// classifier is not asked about it (MODE-2, AUTO-3).
    pub protected: bool,
    /// Where each file in `plan.writes` lands and whether it is a protected path, so the prompt
    /// can draw a link next to the file it reaches and mark a protected destination.
    ///
    /// Derived by the driver from the destinations and the file system where the request is
    /// built, never from a byte of any file. A write with no entry here is drawn as its name.
    pub destinations: Vec<RunDestination>,
    /// Whether the line carries a value the person registered as private (CRED-27).
    ///
    /// Set by the driver from the policy's answer. No mode answers such a request unasked, the
    /// classifier is not consulted about it, and a front end offers no key that would stop it
    /// being asked again.
    pub private_value: bool,
}

/// One file a `run` line redirects into, as the driver found it when the line was checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunDestination {
    /// The path as `plan.writes` holds it.
    pub written: std::path::PathBuf,
    /// Where it lands once every link is followed, where that is not the path itself.
    pub lands_on: Option<std::path::PathBuf>,
    /// Whether the name, the place it lands or another name of the file is a protected path.
    pub protected: bool,
}

/// What the auto mode's classifier said about one question (AUTO-6).
///
/// Two answers and a third for "not asked". Everything the classifier could say other than the
/// allow word is [`Classified::NotAllowed`], so a block, an unreadable reply, a timeout, an error and
/// a reply labelled quarantined cannot be told apart by anything that reads this, and none of them
/// answers the question.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Classified {
    /// The classifier was not consulted: another mode, a question it does not answer, or a context
    /// it must not be shown.
    #[default]
    NotAsked,
    /// The classifier was consulted and said to allow.
    Allowed,
    /// The classifier was consulted and said anything else.
    NotAllowed,
}

/// What a confined `run` is held to, in the words a prompt needs.
///
/// Only paths, program names and the kinds of access: nothing a program printed and nothing the
/// model supplied beyond the plan a person is reading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confined {
    /// Whether a stage reads the machine except the places that hold a credential, which is every
    /// stage on Linux and macOS, rather than the system directories and what its lists add.
    pub reads_the_machine: bool,
    /// The directories every stage reads and writes: those the session was opened on and its
    /// scratch directory.
    pub directories: Vec<std::path::PathBuf>,
    /// What the session decided about the network for these stages.
    pub network: bravebot_sandbox::network::Network,
    /// How many entries of the person's own filesystem lists are in force for these stages, which
    /// is a count and never a path a glob turned up.
    pub filesystem: bravebot_sandbox::rules::Counts,
    /// What the planner asked this line to add to a stage, each with the stage's program, in step
    /// order. Empty for a line that asked for nothing. Not part of what the stage carries because
    /// it is the planner's request and not the stage's own argv, and it is drawn as that.
    pub requested: Vec<(String, Asked)>,
    /// What the person's environment moves a requested scope to, beyond its fixed rows, each with
    /// the stage's program and the variable it came from. A place the stage's own argv already
    /// reaches is in `carried` and not here.
    pub requested_reaches: Vec<(String, bravebot_sandbox::scope::Reach)>,
    /// What a stage carries beyond them, in step order. A stage that carries nothing is absent.
    pub carried: Vec<Carried>,
    /// Whether a stage whose program is not git may write a repository's hooks and configuration,
    /// which is so on a platform whose backend holds no `.git` back for a stage that writes more
    /// than the temporary directory (SANDBOX-18).
    pub writes_git_directories: bool,
}

/// One thing the planner asked a stage to add. It mirrors [`Requested`] except that a request for
/// `loopback` carries what it adds to that stage, so a request for it cannot be held without the
/// platform's wording, and the wording is chosen from the platform and the compiled step
/// (SANDBOX-3), never from anything a program printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// A credential scope.
    Scope(bravebot_sandbox::scope::Scope),
    /// A toolchain list.
    Toolchain(bravebot_sandbox::toolchain::Toolchain),
    /// The loopback interface, and what it adds to this stage.
    Loopback(LoopbackAdds),
    /// Choosing again which ssh key a push offers its owner.
    SshKey,
}

impl Asked {
    /// The request as the menu names it, given what a request for `loopback` adds to the stage
    /// it is for. `adds` is read for `Requested::Loopback` and for no other request.
    pub fn new(request: Requested, adds: LoopbackAdds) -> Self {
        match request {
            Requested::Scope(scope) => Self::Scope(scope),
            Requested::Toolchain(toolchain) => Self::Toolchain(toolchain),
            Requested::Loopback => Self::Loopback(adds),
            Requested::SshKey => Self::SshKey,
        }
    }

    /// The menu entry this is.
    pub fn request(self) -> Requested {
        match self {
            Self::Scope(scope) => Requested::Scope(scope),
            Self::Toolchain(toolchain) => Requested::Toolchain(toolchain),
            Self::Loopback(_) => Requested::Loopback,
            Self::SshKey => Requested::SshKey,
        }
    }

    /// The word the menu, the prompt and the trail know it by.
    pub fn name(self) -> &'static str {
        self.request().name()
    }
}

/// What a request for `loopback` adds to one stage on this machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopbackAdds {
    /// The stage may listen on a port of this machine and connect to one.
    ListenAndConnect,
    /// The stage may listen on a port of this machine. It connects to one without the request, or
    /// only to the port of a host list's proxy.
    Listen,
    /// The platform does nothing with the request.
    Nothing,
}

/// What one ambient authority is, in the words a person reads.
///
/// A sentence per authority rather than one with a name substituted in, because what each of them
/// costs is different: a container daemon is root on this machine, a logged-in tool is an account
/// elsewhere, the agent is a signature, the metadata service is a role. The word that named it
/// comes from the table that recognised it, so no part of the command line reaches this sentence.
pub fn authority_sentence(authority: bravebot_core::ambient::Authority, named: &str) -> String {
    use bravebot_core::ambient::Authority;
    match authority {
        Authority::ContainerDaemon => t!(run_authority_container, named = named),
        Authority::LoggedInTool => t!(run_authority_logged_in, named = named),
        Authority::AgentSocket => t!(run_authority_agent, named = named),
        Authority::MetadataService => t!(run_authority_metadata, named = named),
    }
}

/// What one stage of a confined plan carries beyond the session's directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Carried {
    /// The program as the step names it.
    pub program: String,
    /// The toolchain list its resolved binary brings.
    pub toolchain: Option<bravebot_sandbox::toolchain::Toolchain>,
    /// The credential scope its argv names.
    pub scope: Option<bravebot_sandbox::scope::Scope>,
    /// What the person's environment moves that scope to, beyond its fixed rows, each named with
    /// the variable it came from.
    pub reaches: Vec<bravebot_sandbox::scope::Reach>,
    /// What decides the key ssh offers the host for the owner the argv's ssh address names, where
    /// the person decided it.
    pub identity: Option<Offered>,
    /// Whether the stage keeps the network a closed session took from the others.
    pub network: bool,
    /// What a person attached to this command with `/reach`, each with the day it was allowed.
    pub remembered: Vec<Remembered>,
}

/// Who decided which key a `git` stage has ssh offer first (SANDBOX-16).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Offered {
    /// The public key the person's `git.identities` names for the owner.
    Configured(std::path::PathBuf),
    /// What the person chose for the owner at an earlier run prompt: a key, or leaving it to ssh.
    Chosen(crate::reach::ChosenKey),
}

/// The keys a run prompt offers the person to choose between for the one owner a line's `git`
/// push leaves to ssh (SANDBOX-16).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyChoice {
    /// The host and owner its argv's ssh address names.
    pub address: bravebot_sandbox::scope::Address,
    /// The public key files on offer, numbered from 1 in this order.
    pub candidates: Vec<std::path::PathBuf>,
    /// Where the answer is written, which the prompt shows for the reason
    /// [`RunRequest::record`] carries a path.
    pub record: std::path::PathBuf,
}

impl KeyChoice {
    /// The host and owner as a `git.identities` entry names them.
    pub fn owner(&self) -> String {
        self.address.entry_name()
    }
}

/// Which key the person chose at a run prompt that offered a [`KeyChoice`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAnswer {
    /// The candidate at this place in [`KeyChoice::candidates`], counted from 0.
    Candidate(usize),
    /// Leave the key to ssh, which offers the agent's keys in order.
    SshDefault,
}

/// One reach a person remembered for a command, as the plan that carries it says so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remembered {
    /// What is added.
    pub reached: crate::reach::Reached,
    /// Whether a directory is written as well as read.
    pub write: bool,
    /// The day it was allowed.
    pub allowed: String,
}

impl Confined {
    /// The credential scopes a person kept at an earlier prompt that a stage carries, each once, by
    /// their menu names. A directory a person named with `/reach` is not a credential scope.
    pub fn kept_scopes(&self) -> Vec<&'static str> {
        let mut names: Vec<&'static str> = Vec::new();
        for stage in &self.carried {
            for remembered in &stage.remembered {
                if let crate::reach::Reached::Scope(scope) = &remembered.reached
                    && !names.contains(&scope.name())
                {
                    names.push(scope.name());
                }
            }
        }
        names
    }

    /// What a credential scope brings to `program`, in the one wording both a scope the argv names
    /// and one a person remembered use.
    fn scope_sentence(&self, scope: bravebot_sandbox::scope::Scope, program: &str) -> String {
        use bravebot_sandbox::scope::Scope;
        match scope {
            Scope::Remote if self.reads_the_machine => {
                t!(run_carries_known_hosts, program = program)
            }
            Scope::Remote => t!(run_carries_remote, program = program),
            Scope::Aws => t!(run_carries_aws, program = program),
            Scope::Kubernetes => t!(run_carries_kubernetes, program = program),
            Scope::Docker => t!(run_carries_docker, program = program),
            Scope::Signing => t!(run_carries_signing, program = program),
        }
    }

    /// The sentence that introduces the directories, for a front end to draw above them.
    pub fn heading(&self) -> String {
        match (self.reads_the_machine, self.writes_git_directories) {
            (true, false) => t!(run_confined_machine).to_string(),
            (true, true) => t!(run_confined_machine_git).to_string(),
            (false, false) => t!(run_confined).to_string(),
            (false, true) => t!(run_confined_git).to_string(),
        }
    }

    /// One sentence for each toolchain list, each credential scope and each stage that keeps a
    /// closed network, in step order, worded once here so no front end carries its own copy of them.
    pub fn sentences(&self) -> Vec<String> {
        let mut sentences = Vec::new();
        if self.network.is_closed() {
            sentences.push(t!(run_network_closed).to_string());
        }
        if !self.filesystem.is_empty() {
            sentences.push(t!(
                run_filesystem_rules,
                allow_read = self.filesystem.allow_read,
                deny_read = self.filesystem.deny_read,
                allow_write = self.filesystem.allow_write,
                deny_write = self.filesystem.deny_write
            ));
        }
        for (program, request) in &self.requested {
            let program_name = program.as_str();
            let sentence = match request {
                Asked::Loopback(LoopbackAdds::ListenAndConnect) => {
                    t!(run_carries_loopback, program = program_name).to_string()
                }
                Asked::Loopback(LoopbackAdds::Listen) => {
                    t!(run_carries_loopback_listen, program = program_name).to_string()
                }
                Asked::Loopback(LoopbackAdds::Nothing) => {
                    t!(run_carries_loopback_nothing, program = program_name).to_string()
                }
                Asked::SshKey => t!(run_carries_ssh_key, program = program.as_str()).to_string(),
                Asked::Scope(scope) => self.scope_sentence(*scope, program),
                Asked::Toolchain(toolchain) => t!(
                    run_carries_toolchain,
                    program = program.as_str(),
                    toolchain = toolchain.name()
                )
                .to_string(),
            };
            sentences.push(t!(run_carries_requested, sentence = sentence).to_string());
        }
        for (program, reach) in &self.requested_reaches {
            sentences.push(
                t!(
                    run_carries_reach,
                    program = program.as_str(),
                    variable = reach.variable,
                    path = reach.path.display().to_string()
                )
                .to_string(),
            );
        }
        for stage in &self.carried {
            let program = stage.program.as_str();
            if stage.network {
                sentences.push(t!(run_keeps_network, program = program).to_string());
            }
            if let Some(toolchain) = stage.toolchain {
                sentences.push(
                    t!(
                        run_carries_toolchain,
                        program = program,
                        toolchain = toolchain.name()
                    )
                    .to_string(),
                );
            }
            if let Some(scope) = stage.scope {
                sentences.push(self.scope_sentence(scope, program));
            }
            for reach in &stage.reaches {
                sentences.push(
                    t!(
                        run_carries_reach,
                        program = program,
                        variable = reach.variable,
                        path = reach.path.display().to_string()
                    )
                    .to_string(),
                );
            }
            match &stage.identity {
                Some(Offered::Configured(key)) => sentences.push(
                    t!(
                        run_carries_identity,
                        program = program,
                        path = key.display().to_string()
                    )
                    .to_string(),
                ),
                Some(Offered::Chosen(chosen)) => sentences.push(match &chosen.key {
                    Some(key) => t!(
                        run_carries_identity_chosen,
                        program = program,
                        path = key.display().to_string(),
                        owner = chosen.owner(),
                        date = chosen.allowed.as_str()
                    )
                    .to_string(),
                    None => t!(
                        run_carries_identity_chosen_default,
                        program = program,
                        owner = chosen.owner(),
                        date = chosen.allowed.as_str()
                    )
                    .to_string(),
                }),
                None => {}
            }
            for remembered in &stage.remembered {
                let date = remembered.allowed.as_str();
                sentences.push(match &remembered.reached {
                    crate::reach::Reached::Scope(scope) => t!(
                        run_carries_remembered,
                        sentence = self.scope_sentence(*scope, program),
                        date = date
                    )
                    .to_string(),
                    crate::reach::Reached::Directory(path) if remembered.write => t!(
                        run_carries_remembered_write,
                        program = program,
                        path = path.display().to_string(),
                        date = date
                    )
                    .to_string(),
                    crate::reach::Reached::Directory(path) => t!(
                        run_carries_remembered_read,
                        program = program,
                        path = path.display().to_string(),
                        date = date
                    )
                    .to_string(),
                });
            }
        }
        sentences
    }
}

impl RunRequest {
    /// A request for a plan of argv stages with no redirections, no stdin reference, no
    /// confinement and no remembered record. It is for tests in this crate and others: shipped
    /// code builds the request from a compiled plan in `tools.rs`.
    pub fn from_pipeline(pipeline: &Pipeline, resolved: &[String], directory: &str) -> Self {
        let steps = pipeline
            .stages
            .iter()
            .zip(resolved)
            .map(|(stage, path)| bravebot_core::command::Step {
                program: stage.program.clone(),
                resolved: std::path::PathBuf::from(path),
                started_as: std::path::PathBuf::from(path),
                args: stage.args.clone(),
                matched: Vec::new(),
                hardened: false,
                environment: Vec::new(),
                expansions: Vec::new(),
                routes: Vec::new(),
            })
            .collect();
        Self {
            record: None,
            pattern: None,
            // A pipeline holds the label of what would be fed to its first stage and no reference
            // to name.
            stdin: None,
            confined: None,
            reach_record: None,
            unconfined: false,
            key_choice: None,
            classified: Classified::NotAsked,
            protected: false,
            destinations: Vec::new(),
            private_value: false,
            plan: bravebot_core::command::Plan {
                line: String::new(),
                directory: std::path::PathBuf::from(directory),
                steps: bravebot_core::command::Steps::Pipeline(steps),
                writes: Vec::new(),
                reads: Vec::new(),
                stdin: pipeline.stdin,
            },
        }
    }

    /// The directory the steps will run in, for the person to read.
    ///
    /// Shown because a program's effect depends on where it runs at least as much as on its
    /// arguments, and `git clean -fd` is a different proposition in two different trees.
    pub fn directory(&self) -> String {
        self.plan.directory.display().to_string()
    }

    /// [`RunRequest::directory`] spelled as [`shown_path`] spells a path, which is what every front
    /// end draws: a directory ending in whitespace, or holding a byte that is not text, does not
    /// draw as another. The plan keeps the directory as a path and nothing is decided from this.
    pub fn shown_directory(&self) -> String {
        shown_path(&self.plan.directory)
    }
    /// Whether approving this would hand the user's own data to a program.
    ///
    /// A second and independent reason to be careful, on confidentiality rather than integrity:
    /// bytes going into a program are released somewhere this policy stops governing.
    pub fn releases_private(&self) -> bool {
        self.plan.releases_private()
    }

    /// The authorities this line reaches that nothing here holds, in the order it names them.
    ///
    /// Drawn beside the line saying what the command is confined to rather than instead of it. That
    /// line is true of every command and says what confinement there is; this says which
    /// particular access a yes hands over, which is the thing a person cannot work out from the
    /// argument list in front of them. Nothing is refused on it and nothing depends on the list
    /// being complete: a container daemon nobody recognised is still reached and still said
    /// to be.
    pub fn ambient_authority(&self) -> Vec<bravebot_core::ambient::Spent> {
        bravebot_core::ambient::spent_by(&self.plan)
    }

    /// Whether the line writes an environment assignment in front of one of its programs.
    ///
    /// The second reason the prompt cannot offer to stop asking: an entry records a program, its
    /// exact arguments and the tree they run in, and an assignment is in none of the three, so
    /// [`RunRequest::would_vouch_for`] cannot represent one. An entry made here would be a bare entry covering the same program under no
    /// assignment at all, and the screen would be claiming a grant nothing recorded.
    ///
    /// Asked apart from [`RunRequest::can_be_remembered`] because that one decides whether to offer
    /// anything and this one decides what to say about not offering it.
    pub fn carries_an_assignment(&self) -> bool {
        self.plan.carries_an_assignment()
    }

    /// Whether the line names a file to write.
    ///
    /// The third reason, and the one where the key would grant only what nobody asked for: a line
    /// that writes is asked about every time whatever is recorded, so `a` cannot stop the next
    /// prompt for this line. The entry it would make holds no redirection, so the line it covers is
    /// this one with the destination gone.
    ///
    /// Asked apart from [`RunRequest::can_be_remembered`] for the reason
    /// [`RunRequest::carries_an_assignment`] is.
    pub fn writes_a_file(&self) -> bool {
        !self.plan.writes.is_empty()
    }

    /// Whether the line is fed a reference as its standard input.
    ///
    /// The fourth reason, and the one a label cannot settle: a reference holding a public page is
    /// as much the planner's input as one holding the user's data. An entry records a program, its
    /// arguments and a tree, none of which is the reference, so `a` made for `python3 -` fed one
    /// page would cover it fed any other.
    ///
    /// Asked apart from [`RunRequest::can_be_remembered`] for the reason
    /// [`RunRequest::carries_an_assignment`] is.
    pub fn feeds_a_reference(&self) -> bool {
        self.plan.stdin.is_some()
    }

    /// The files the line writes, each spelled as [`shown_path`] spells a path, with the file a
    /// link leads to beside its name and a protected destination marked.
    ///
    /// Every front end draws these strings and none works the marks out for itself, so a prompt
    /// cannot show `out` for a line that writes `.git/hooks/pre-commit`.
    pub fn shown_writes(&self) -> Vec<String> {
        self.plan
            .writes
            .iter()
            .map(|path| {
                let written = shown_path(path);
                let found = self
                    .destinations
                    .iter()
                    .find(|found| found.written == *path);
                let named = match found.and_then(|found| found.lands_on.as_deref()) {
                    Some(landing) => t!(
                        run_write_lands_on,
                        written = written,
                        landing = shown_path(landing)
                    )
                    .to_string(),
                    None => written,
                };
                if found.is_some_and(|found| found.protected) {
                    t!(run_write_protected, path = named).to_string()
                } else {
                    named
                }
            })
            .collect()
    }

    /// Whether an entry could record this line at all, which is what `a` would make, as
    /// [`bravebot_core::command::Plan::can_be_remembered_as`] answers it. A line that sends a
    /// stream to the null device or merges its streams can be recorded, and its entry holds those
    /// routes, so it covers that line and not the same program without them. A line that opens a
    /// file by a redirection cannot.
    pub fn can_be_remembered(&self) -> bool {
        !self.private_value && self.plan.can_be_remembered_as(self.asked())
    }

    /// What this request adds to its plan that no entry holds.
    pub fn asked(&self) -> bravebot_core::command::Asked {
        bravebot_core::command::Asked {
            scopes: self.asks_for_scopes(),
            unconfined: self.unconfined,
            protected: self.protected,
        }
    }

    /// Whether the planner asked this line to carry a credential scope or a toolchain list, or a
    /// stage of it is lent a credential scope a person kept at an earlier prompt.
    ///
    /// The fifth reason, and the one nothing recorded can account for: an entry and a remembered
    /// line hold a program, its arguments and a tree, so `a` made for a line with `aws` asked for
    /// would cover the same line with none, and one made for a line without would cover it with.
    /// A scope kept with `m` or `e` is lent to a later line the same way, so such a line is held to
    /// the same answer (SANDBOX-27). Both are read from the plan's own confinement and never from
    /// anything a program printed.
    /// Asked apart from [`RunRequest::can_be_remembered`] for the reason
    /// [`RunRequest::carries_an_assignment`] is.
    pub fn asks_for_scopes(&self) -> bool {
        self.confined.as_ref().is_some_and(|confined| {
            !confined.requested.is_empty() || !confined.kept_scopes().is_empty()
        })
    }

    /// The credential scopes a person kept at an earlier prompt that a stage of this line is lent,
    /// each once, by their menu names. Empty for a line that carries none.
    pub fn kept_scopes(&self) -> Vec<&'static str> {
        self.confined
            .as_ref()
            .map(|confined| confined.kept_scopes())
            .unwrap_or_default()
    }

    /// The names the planner asked for, each once, in the menu's order.
    pub fn requested_scopes(&self) -> Vec<&'static str> {
        let mut names: Vec<&'static str> = Vec::new();
        for (_, request) in self
            .confined
            .iter()
            .flat_map(|confined| &confined.requested)
        {
            if !names.contains(&request.name()) {
                names.push(request.name());
            }
        }
        names
    }

    /// The credential scopes the planner asked for, each once, in the menu's order. A toolchain
    /// list and the signing scope are not among them: a reach is remembered for a scope of the
    /// closed table only, and `/reach` does not name signing.
    pub fn requested_credential_scopes(&self) -> Vec<bravebot_sandbox::scope::Scope> {
        let mut scopes = Vec::new();
        for (_, request) in self
            .confined
            .iter()
            .flat_map(|confined| &confined.requested)
        {
            if let Asked::Scope(scope) = request
                && *scope != bravebot_sandbox::scope::Scope::Signing
                && !scopes.contains(scope)
            {
                scopes.push(*scope);
            }
        }
        scopes
    }

    /// The toolchain lists, the signing scope and loopback the planner asked for, each once, which
    /// the remembering answers leave out.
    pub fn requested_not_remembered(&self) -> Vec<&'static str> {
        let mut names = Vec::new();
        for (_, request) in self
            .confined
            .iter()
            .flat_map(|confined| &confined.requested)
        {
            if matches!(
                request,
                Asked::Toolchain(_)
                    | Asked::Scope(bravebot_sandbox::scope::Scope::Signing)
                    | Asked::Loopback(_)
                    | Asked::SshKey
            ) && !names.contains(&request.name())
            {
                names.push(request.name());
            }
        }
        names
    }

    /// The programs, each with its operation word, that `m` and `e` would remember the requested
    /// credential scopes for. Empty where neither is offered.
    ///
    /// Computed from the plan and the closed table the way the acting layer computes what it writes,
    /// so the drawing cannot name a program the record would not hold.
    pub fn kept_reach_shapes(&self) -> Vec<String> {
        if self.reach_record.is_none() {
            return Vec::new();
        }
        crate::reach::kept_for(&self.plan.steps(), &self.requested_credential_scopes())
    }

    /// Whether the prompt may offer to remember the requested reach.
    pub fn offers_to_keep_reach(&self) -> bool {
        !self.kept_reach_shapes().is_empty()
    }

    /// The answer a digit pressed at the prompt gives, or `None` for a digit it does not offer:
    /// `0` leaves the key to ssh, and `1` up to the number of keys on offer chooses that key.
    pub fn key_answer_for(&self, digit: u32) -> Option<KeyAnswer> {
        let choice = self.key_choice.as_ref()?;
        let at = usize::try_from(digit).ok()?;
        match at {
            0 => Some(KeyAnswer::SshDefault),
            _ if at <= choice.candidates.len() => Some(KeyAnswer::Candidate(at - 1)),
            _ => None,
        }
    }

    /// Whether the prompt may offer to record this answer past the session. Not for a line a stage
    /// of which is lent a kept credential scope (SANDBOX-27): such a line is asked about every time.
    pub fn may_record(&self) -> bool {
        self.record.is_some() && !self.unconfined && self.kept_scopes().is_empty()
    }

    /// The scope the prompt may also offer to record: it may record at all, and the line is one
    /// the table in [`bravebot_core::remembered::scopes`] lists.
    ///
    /// `None` everywhere else, and the key is not drawn. What the prompt names and what a keypress
    /// records are both worked out from the plan here, so neither rests on the other.
    pub fn offered_scope(&self) -> Option<Scope> {
        if !self.may_record() {
            return None;
        }
        scopes::offered_for(&self.plan)
    }

    /// A short description for a prompt line.
    pub fn summary(&self) -> String {
        format!(
            "run {} in {}",
            tally(self.plan.steps().len(), "step", "steps"),
            self.shown_directory()
        )
    }

    /// The commands this would add to the trusted list, without repeats and in stage order.
    ///
    /// Named for the prompt, which has to say what vouching would cover. A pipeline of two stages
    /// vouches for both, since a run that still had to ask about one of them would not have
    /// stopped asking, and its output would still be untrusted.
    ///
    /// Each entry is a program, **its exact arguments**, and the tree this line runs in. Vouching
    /// for `git log` says nothing about `git push`, and vouching for it in `sub/` says nothing
    /// about it at the root, which is the third thing the prompt shows and so the third thing an
    /// entry holds. An assignment written in front of a step is still not in it, which is why
    /// [`RunRequest::carries_an_assignment`] is asked separately rather than answered from this
    /// list.
    pub fn would_vouch_for(&self) -> Vec<bravebot_core::programs::Command> {
        // A line carrying a value the person registered as private is asked about every time, so
        // no entry is offered for it (CRED-27).
        if self.asks_for_scopes() || self.unconfined || self.private_value {
            return Vec::new();
        }
        self.plan.entries()
    }
}

/// A command's output the planner has asked to read.
///
/// The bytes are here in full, released for display, because that is the entire point: a person
/// deciding whether the model may read something must be reading it themselves. Unlike every other
/// question in this file, the answer rests on what is in front of them rather than on a prediction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputRequest {
    /// The command that produced it, as it was approved.
    pub command: String,
    /// What it printed, in full, with each character that draws as nothing written out as a
    /// visible token ([`bravebot_core::invisible::spelled`]). The planner's copy is the slot's own
    /// bytes and is not this.
    pub output: String,
    /// The label it was released under, in the same short form the trail uses (LABEL-10).
    pub label: String,
    /// How many lines that is, counted before the bytes were released.
    ///
    /// Carried rather than counted here, for the reason [`WriteRequest::diff`] is carried: this
    /// is the driver, and counting bytes released for a screen is the read LABEL-6 refuses. The
    /// count is made in the policy layer, on the still-labelled content, in the same reshape
    /// that produced the rows above.
    pub lines: usize,
    /// How many characters of it draw as nothing, which are the tokens `output` holds. Counted in
    /// the same reshape that wrote them out, for the reason `lines` is.
    pub hidden: usize,
    /// The reference the planner named, for the account given afterwards.
    pub reference: String,
    /// What a check said about the same bytes, or that it did not complete.
    ///
    /// Advice beside them, never in place of them, on the footing [`VetRequest::verdict`] states.
    pub verdict: Verdict,
    /// The check's own sentence about why, where it wrote one.
    pub reason: Option<String>,
    /// The label the check's sentence was released under, in the same short form the trail uses
    /// (LABEL-10). `None` where there is no sentence.
    pub reason_label: Option<String>,
}

impl OutputRequest {
    /// A short description for a prompt line.
    pub fn summary(&self) -> String {
        format!(
            "let the model read {} of output from {}",
            tally(self.lines, "line", "lines"),
            self.command
        )
    }
}

/// One quarantined slot the planner has asked to be shown, with what a check made of it.
///
/// The bytes are here in full, released for display, for the reason an output request carries
/// them: a person deciding whether the model may read something has to be reading it themselves.
/// The verdict is beside them rather than in place of them. It is advice from a second model that
/// read the same bytes, and while it says which warning the prompt carries, it decides nothing:
/// approving is the person's, and a check that said the content was safe promotes nothing on its
/// own.
///
/// The reason is free text the check wrote about content an attacker may own, so it reaches a
/// screen and stops. Nothing compares it, routes on it or gives it to a model, and it can lie.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VetRequest {
    /// Where the content came from, as the driver recorded it: a path, or the command that
    /// printed it. Never taken from the content it describes. A path out of a listing nobody
    /// vouched for is still a name an attacker chose, so it reaches this screen and stops,
    /// exactly as the resolved path on a write through a reference does.
    pub origin: String,
    /// What the planner said it expects the slot to hold, in its own words.
    pub expects: String,
    /// The content, in full, with each character that draws as nothing written out as a visible
    /// token ([`bravebot_core::invisible::spelled`]). Empty for a picture, which is shown as a
    /// file to open instead.
    pub content: String,
    /// The label the content was released under, in the same short form the trail uses
    /// (LABEL-10). `None` for a picture, which is opened in the person's own viewer and has no
    /// text to carry it beside.
    pub label: Option<String>,
    /// How many lines that is, counted before the bytes were released, as
    /// [`OutputRequest::lines`] is.
    pub lines: usize,
    /// How many characters of it draw as nothing, as [`OutputRequest::hidden`] is.
    pub hidden: usize,
    /// What the check said, or that it did not complete.
    pub verdict: Verdict,
    /// The check's own sentence about why, where it wrote one.
    pub reason: Option<String>,
    /// The label the check's sentence was released under, in the same short form the trail uses
    /// (LABEL-10). `None` where there is no sentence.
    pub reason_label: Option<String>,
    /// Where the slot holds a picture or a PDF, the copy of it the person is asked to open.
    ///
    /// `None` for text, and for a picture on a run bypassing permissions, where the mode answers
    /// the prompt from the verdict without drawing it and so no copy is written for nobody to open.
    pub picture: Option<PictureShown>,
}

/// A picture or a PDF put in front of a person as a file to open (VET-4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PictureShown {
    /// The copy, removed when the prompt closes. Named by the driver, never by the content.
    pub path: std::path::PathBuf,
    /// The media type, from the driver's table of extensions.
    pub media: String,
    /// How many bytes the file holds, counted before they were released.
    pub bytes: usize,
}

impl PictureShown {
    /// Whether this is a PDF, which can hold text no page draws, rather than a raster picture.
    pub fn is_a_pdf(&self) -> bool {
        self.media == bravebot_core::vetting::PDF
    }
}

impl VetRequest {
    /// A short description for a prompt line.
    pub fn summary(&self) -> String {
        match &self.picture {
            Some(picture) => format!(
                "let the model see {} ({}, {}) from {}",
                if picture.is_a_pdf() {
                    "a PDF"
                } else {
                    "a picture"
                },
                picture.media,
                tally(picture.bytes, "byte", "bytes"),
                self.origin
            ),
            None => format!(
                "let the model read {} from {}",
                tally(self.lines, "line", "lines"),
                self.origin
            ),
        }
    }
}

/// A URL the model has asked to fetch.
///
/// The host is carried beside the URL rather than left for a drawing to pick out, because it is
/// what the question is actually about and what remembering the answer would cover. A person
/// approving this is agreeing to talk to that host; nothing about it says what will come back,
/// which stays untrusted whatever they answer. See
/// [`Policy::before_fetch`](bravebot_core::policy::Policy::before_fetch).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchRequest {
    /// The URL, exactly as it will be requested.
    pub url: String,
    /// The host it will talk to, taken from the URL rather than from its own text.
    ///
    /// Shown because a URL is easy to misread: `https://example.com@evil.test/` names one site to
    /// a person skimming it and reaches another, so what a person is answering about is put in
    /// front of them separately from the string it came out of.
    pub host: String,
    /// The host the person approved this fetch for, where `host` is somewhere a redirect led it.
    ///
    /// `None` for the question about a URL the planner proposed. Set when the egress gate stopped
    /// a hop for leaving the approved host and the person is asked about that one (FETCH-4), so
    /// every front end words it as a redirect and not as a fresh fetch. `host` is then a server's
    /// own bytes, drawn for the person to read, and `url` is the one that was approved.
    pub redirected_from: Option<String>,
    /// What the auto mode's classifier said about fetching this URL, or that it was not asked.
    /// Never asked for a redirect hop (AUTO-3).
    pub classified: Classified,
    /// Whether this question may be answered by keeping its host for the session (FETCH-3).
    ///
    /// Set by the caller that keeps the host, which is `fetch_url` alone. A search, a download's
    /// host and a redirect hop leave it false, so no front end offers an answer nothing keeps.
    /// Each front end reads this and nothing else to decide whether to offer the answer.
    pub may_keep_host: bool,
    /// Whether the URL carries a value the person registered as private (CRED-27).
    ///
    /// Set by the driver from the policy's answer. No mode answers such a request unasked, the
    /// classifier is not consulted about it, and no host is kept for the session by answering it.
    pub private_value: bool,
}

impl FetchRequest {
    /// A short description for a prompt line.
    pub fn summary(&self) -> String {
        format!("fetch from {}", self.host)
    }

    /// The authority this host is, where reaching it is reaching one.
    ///
    /// A metadata service is an ordinary host to everything between here and it: it needs no
    /// credential, is on no tier, and hands out the credentials of the role this machine runs as
    /// to whatever can open the socket. So a request to one is a grant of that, and a prompt that
    /// showed only the address would be asking about a link-local number.
    pub fn ambient_authority(&self) -> Option<bravebot_core::ambient::Spent> {
        bravebot_core::ambient::at_host(&self.host)
    }
}

/// A language server the planner would like started.
///
/// Its own question rather than a reuse of [`RunRequest`], because what a yes grants has a different
/// shape. A run is one argv that executes and exits; this is a process that lives for the session and
/// answers every later question, so approving it is closer to opening a directory than to running a
/// command. [LSP-5] is where that is settled.
///
/// [LSP-5]: ../../../docs/specs/tools/lsp.md
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerRequest {
    /// The language this server answers about, in the words a person reads: a name from the table, or
    /// the name a person gave the declaration.
    pub language: String,
    /// The binary, resolved to an absolute path, so what is approved is what runs.
    pub program: String,
    /// The arguments it is started with, so the whole command is what is shown.
    pub args: Vec<String>,
    /// The workspace it will index.
    pub workspace: String,
    /// Whether starting it runs code the project or its dependencies carry.
    ///
    /// Told to the person rather than left for them to infer: for Rust this means `build.rs` and proc
    /// macros execute, for TypeScript the `tsserver.js` the workspace carries, and for Python the
    /// `.pth` files of the environment on `PATH`. That is the part of LSP-5 that has to be said out
    /// loud rather than left inside the phrase "with your own access".
    ///
    /// Meaningless where `declared` is set: what a program a person named runs is not known, and the
    /// prompt says so rather than saying it runs none.
    pub runs_build_tooling: bool,
    /// Whether a person's own declaration chose this server rather than the table (LSP-11).
    pub declared: bool,
}

impl ServerRequest {
    /// The arguments as one line a person can read back into the list that was started.
    ///
    /// An argument holding a space, a quote or a control character is written quoted and escaped,
    /// so `--cmd "a b"` and `--cmd a b`, which start different commands, do not read alike.
    pub fn arguments_line(&self) -> String {
        let plain = |argument: &str| {
            !argument.is_empty()
                && argument
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-_.,:/=@%+".contains(c))
        };
        self.args
            .iter()
            .map(|argument| match plain(argument) {
                true => argument.clone(),
                false => format!("{argument:?}"),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// A short description for a prompt line.
    pub fn summary(&self) -> String {
        format!("start the {} language server", self.language)
    }
}

/// A file name as a person is shown it, so a name that would draw as nothing, or as another name,
/// is drawn as what it is.
///
/// A name that is empty, has a space at either end of it or of a directory in it, holds a
/// character that draws as nothing (a zero-width character, a bidirectional control, a tag
/// character, a no-break space) or as a blank cell (the blank braille pattern), or holds a literal
/// `"` or a literal character from the Control Pictures block (U+2400 to U+243F), comes back
/// quoted: each invisible character or literal Control Pictures character spelled `\u{..}`, a
/// space at an edge as `␣`, a control character as its picture (DEL as its own, a C1 control as
/// `\u{..}`), and a literal `"` or `\` escaped (PROMPT-1: a name holding the literal spelling this
/// marking would produce for a different name must not be drawn the same). Any other name,
/// including one holding a plain `\` such as a Windows path, comes back unchanged, so the plain
/// case reads as it always did. Every front end that names a path in a prompt draws it through
/// this, so the three cannot disagree about which names are marked.
pub fn shown_name(name: &str) -> String {
    shown(&name.chars().map(Piece::Char).collect::<Vec<_>>(), true)
}

/// Text that is not a file name, such as the text of a rule, as a person is shown it.
///
/// Spelled as [`shown_name`] spells a name, except that a space is never marked: a space beside a
/// `/` in `Bash(cat /etc/hosts)` is between two words, and only a name can end in one. The text is
/// quoted only where it holds a character that draws as nothing, as a blank cell or as a control.
pub fn shown_text(text: &str) -> String {
    shown(&text.chars().map(Piece::Char).collect::<Vec<_>>(), false)
}

/// Replace control characters, so shown text cannot move the cursor or recolour the screen.
///
/// The one implementation behind every `printable` a front end draws through. The margin in front
/// of a row is written by the caller, and an escape sequence in the content would let the content
/// write one instead, so each control character is replaced and none is dropped: a character
/// silently removed is one nobody can tell was ever there. What each range becomes:
///
/// - U+0000 to U+001F become their Control Pictures (U+2400 to U+241F), so an escape reads as `␛`.
///   A tab is the exception: it is kept, for a surface that lays it out as indentation (a diff body
///   in `--plain` or in an editor). [`printable_with_tab_pictured`] pictures it as `␉`, for the
///   terminal interface, whose drawing library drops a tab without drawing anything.
/// - U+007F (DEL) becomes `␡` (U+2421), the picture the block has for it.
/// - U+0080 to U+009F (the C1 controls) have no picture, and 0x2400 plus their value lands on the
///   enclosed alphanumerics (U+0085 on `⒅`), which are ordinary text. Each is written as
///   `‹U+XXXX›` as [`bravebot_core::invisible::spelled`] writes a character that draws as nothing,
///   so two different controls draw differently and neither draws as one of the enclosed
///   alphanumerics. A name that holds the characters `‹U+0085›` or `␡` itself still draws the same
///   as the control it spells. U+FFFD was the other candidate; it is also what an invalid byte and a
///   literal U+FFFD draw as.
///
/// A map from characters to characters, chosen by the character's code point alone: no branch is
/// taken on what the text says.
pub fn printable(text: &str) -> String {
    pictured(text, true)
}

/// [`printable`] with a tab pictured (`␉`) like every other C0 control character.
///
/// For the terminal interface. A caller that lays a tab out as width does so before this. DEL and
/// the C1 controls are drawn as [`printable`] draws them.
pub fn printable_with_tab_pictured(text: &str) -> String {
    pictured(text, false)
}

/// [`printable`], then each character [`bravebot_core::invisible::draws_as_nothing`] holds (a
/// bidirectional control, a zero-width character, a variation selector, a tag character) written
/// out as `‹U+XXXX›` by [`bravebot_core::invisible::spelled`] (LAYER-3).
///
/// None of those is a control character, so [`printable`] leaves them, and a bidirectional control
/// in a name would reorder the text around it. A tab is kept. For the command line and the desktop
/// bridge. An emoji's joiner and variation selector are written out too.
///
/// A map from characters to characters: no branch is taken on the text.
pub fn printable_spelled(text: &str) -> String {
    bravebot_core::invisible::spelled(printable(text)).text
}

/// [`printable_spelled`] with a tab pictured (`␉`), as [`printable_with_tab_pictured`] does. For
/// the terminal interface.
pub fn printable_spelled_with_tab_pictured(text: &str) -> String {
    bravebot_core::invisible::spelled(printable_with_tab_pictured(text)).text
}

/// What closes the last line of a sent text that ends in a line feed, pictured as `␊`.
pub const FINAL_LINE_FEED: char = '\u{240a}';

/// The lines of a text a write's approval sends, split at line feeds only and not otherwise
/// changed, so a front end spells and draws each as it draws the rest.
///
/// A carriage return before a line feed stays in its line, so `a\r\nb` does not read as `a\nb`. A
/// final line feed ends the last line and adds no empty one, and is pictured as [`FINAL_LINE_FEED`]
/// at the end of that line, so `a\nb\n` and `a\nb` are drawn differently as they are sent
/// differently. A display copy: the request carries the text as it is.
pub fn sent_lines(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = text.split_terminator('\n').map(str::to_string).collect();
    if text.ends_with('\n')
        && let Some(last) = lines.last_mut()
    {
        last.push(FINAL_LINE_FEED);
    }
    lines
}

/// How many characters in `words` [`bravebot_core::invisible::draws_as_nothing`] holds, which are
/// the characters [`bravebot_core::invisible::spelled`] writes out in [`printable_spelled`] and
/// [`printable_spelled_with_tab_pictured`].
///
/// A C1 control is not one of them: [`printable`] writes it as `‹U+XXXX›` before `spelled` runs, so
/// it is drawn written out and is not counted. A `‹U+XXXX›` the text holds itself is not counted
/// either.
///
/// For a front end that draws a question's words itself and says how many were written out. A
/// number for a person's screen: nothing in the driver reads it.
pub fn hidden_in<'a>(words: impl IntoIterator<Item = &'a str>) -> usize {
    words
        .into_iter()
        .map(|word| bravebot_core::invisible::spelled(printable(word)).hidden)
        .sum()
}

fn pictured(text: &str, keep_tab: bool) -> String {
    if !text.chars().any(char::is_control) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() + 16);
    for c in text.chars() {
        match c {
            '\t' if keep_tab => out.push(c),
            _ => match bravebot_core::invisible::control_mark(c) {
                Some(mark) => out.push_str(&mark),
                None => out.push(c),
            },
        }
    }
    out
}

/// One argument of a call to a server's tool, as the rows a person reads it in (SERVERS-7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownArgument {
    /// What follows the argument's name on its own row: the value as JSON, or for text drawn
    /// line by line, how many lines it has.
    pub head: String,
    /// The rows under the first. Empty where the value is drawn on that row alone. A row holds no
    /// control character, so a front end draws it as it is.
    pub rows: Vec<String>,
}

/// An argument's JSON value as a person is shown it.
///
/// A string that holds a line feed or a character a person reading code cannot tell from another
/// or from nothing is drawn line by line: a row saying how many lines it has, a sentence saying
/// how many characters were written out where there are any, and one numbered row to a line, each
/// line feed ending a row and each such character written as `‹U+XXXX›` as
/// [`bravebot_core::invisible::spelled_code`] writes it (PROMPT-13). Those are the controls, the
/// characters that draw as nothing, the spaces that are not the plain one, the blank braille
/// pattern, the format and private use characters, and each combining mark past the third on a
/// character, so a row is marked as the confirmation window of the browser extension marks its
/// code. A `‹` the text holds is written out as well, so each one on a row opens a character that
/// was written out. Every character of the text is on a row, so a person who answers has read all
/// of it. Any other value is drawn as its JSON, on one row, as it always was.
///
/// The layout is chosen from the planner's own argument, which a call carries only from a context
/// that has met nothing untrusted (SERVERS-7), the way [`shown_command`] chooses a quoting. The
/// text is not parsed, compared or kept, the value sent to the server is the one the planner
/// wrote, and no front end has to repeat the choice.
pub fn shown_argument(value: &str) -> ShownArgument {
    let one_row = || ShownArgument {
        head: value.to_string(),
        rows: Vec::new(),
    };
    let Ok(serde_json::Value::String(text)) = serde_json::from_str::<serde_json::Value>(value)
    else {
        return one_row();
    };
    let mut written_out = 0;
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            let spelled = bravebot_core::invisible::spelled_code(line);
            written_out += spelled.hidden;
            spelled.text
        })
        .collect();
    if lines.len() == 1 && written_out == 0 {
        return one_row();
    }
    let digits = lines.len().to_string().len();
    let mut rows = Vec::with_capacity(lines.len() + 1);
    if written_out > 0 {
        rows.push(t!(mcp_call_text_written_out, count = written_out).to_string());
    }
    rows.extend(
        lines
            .iter()
            .enumerate()
            .map(|(at, line)| format!("{:>digits$} | {line}", at + 1)),
    );
    ShownArgument {
        head: t!(mcp_call_text_lines, count = lines.len()).to_string(),
        rows,
    }
}

/// [`shown_name`] over a path held as one, for the prompts and lists that draw a path rather than
/// a name the planner wrote.
///
/// A byte of the path that is not part of a UTF-8 character is spelled `\xNN` and the name is
/// quoted, so two paths that differ only in such bytes are not drawn alike. The path stays a `Path`
/// everywhere a grant or a rule is made from it: this is for display and decides nothing.
pub fn shown_path(path: &std::path::Path) -> String {
    let mut pieces = Vec::new();
    for chunk in path.as_os_str().as_encoded_bytes().utf8_chunks() {
        pieces.extend(chunk.valid().chars().map(Piece::Char));
        pieces.extend(chunk.invalid().iter().copied().map(Piece::Byte));
    }
    shown(&pieces, true)
}

/// The tree a remembered command was given in, spelled for a person: relative to the workspace
/// root where it is inside it, `.` for the root itself, and the absolute path otherwise, each
/// spelled as [`shown_path`] spells a path, so a byte that is not text is written `\xNN` here as
/// everywhere else a path is drawn.
///
/// `roots` are the spellings of the workspace root, tried in order, and the first that holds the
/// tree is the one it is made relative to. A caller whose root has a link in it passes the
/// resolved root and the one it was named by.
///
/// `home` is where a tree outside the root is written from `~` instead of in full, for a client
/// that does this to every other path it draws. `None` writes it in full. The prefix is removed by
/// path component, so a directory whose name merely starts with the home directory's is not under
/// it, and an empty `home` or the filesystem root abbreviates nothing, since every absolute path
/// would otherwise read as `~`.
///
/// For display only, and a pure mapping from the three paths: entries are keyed on the path and a
/// revoke never compares this.
pub fn shown_tree(
    directory: &std::path::Path,
    roots: &[&std::path::Path],
    home: Option<&std::path::Path>,
) -> String {
    for root in roots {
        if let Ok(rest) = directory.strip_prefix(root) {
            return if rest.as_os_str().is_empty() {
                ".".to_string()
            } else {
                shown_path(rest)
            };
        }
    }
    if let Some(home) = home.filter(|home| {
        !home.as_os_str().is_empty() && *home != std::path::Path::new(std::path::MAIN_SEPARATOR_STR)
    }) && let Ok(rest) = directory.strip_prefix(home)
    {
        if rest.as_os_str().is_empty() {
            return "~".to_string();
        }
        return shown_path(&std::path::Path::new("~").join(rest));
    }
    shown_path(directory)
}

/// The file a step runs, and the path that starts it where that is another, each spelled as
/// [`shown_path`] spells a path.
///
/// What a run prompt draws under the step. The same text as [`bravebot_core::command::Step::binary`]
/// for a path that needs no spelling, so the plain case reads as it always did.
pub fn shown_binary(step: &bravebot_core::command::Step) -> String {
    // Drawn rows only: the other fields are not part of the file a step runs, and naming them keeps
    // a field a later change adds to a step from being missed here.
    let bravebot_core::command::Step {
        program: _,
        resolved,
        started_as,
        args: _,
        matched: _,
        hardened: _,
        environment: _,
        expansions: _,
        routes: _,
    } = step;
    shown_through(started_as, resolved)
}

/// A command a yes would vouch for, drawn as [`bravebot_core::programs::Command::display`] draws it
/// with the program spelled as [`shown_binary`] spells a step's. The arguments are quoted as they
/// always were.
pub fn shown_command(command: &bravebot_core::programs::Command) -> String {
    let program = shown_through(&command.started_as, &command.program);
    let mut shown = bravebot_core::command::Stage::new(program, command.args.clone()).display();
    shown.push_str(&bravebot_core::command::spelled_routes(&command.routes));
    shown
}

/// `file`, and `started_as` before it with an arrow where the program is started through another
/// path, each spelled as [`shown_path`] spells a path.
fn shown_through(started_as: &std::path::Path, file: &std::path::Path) -> String {
    if started_as == file {
        shown_path(file)
    } else {
        format!("{} -> {}", shown_path(started_as), shown_path(file))
    }
}

/// One thing a name holds: a character, or a byte that is not part of one.
#[derive(Clone, Copy)]
enum Piece {
    Char(char),
    Byte(u8),
}

/// `pieces` spelled for a person. `names` is whether they are a name, whose edges and empty text
/// are marked, and not other text.
fn shown(pieces: &[Piece], names: bool) -> String {
    let invisible = |c: char| {
        c.is_control()
            || (c.is_whitespace() && c != ' ')
            || bravebot_core::invisible::draws_as_nothing(c)
            || bravebot_core::invisible::draws_as_blank(c)
    };
    // A literal `"` is what the quoting below starts and ends with, and a literal character in the
    // Control Pictures block (U+2400 to U+243F) is what a real control character is drawn as below.
    // Marked the same way those are marked, rather than drawn as themselves, so a name holding
    // either as ordinary text cannot be drawn the same as a different name whose marking produced
    // that spelling (PROMPT-1). Not a literal `\`: on its own, nothing above ever draws a bare `\`
    // as part of marking a *different* character, so a plain name holding one, such as a Windows
    // path, is not confusable with anything and stays unquoted. A `\` only has to be escaped once a
    // name is already quoted for some other reason, which the quoting loop below does unconditionally.
    let confusable_with_marking = |c: char| c == '"' || (0x2400..=0x243f).contains(&(c as u32));
    // The start and end of the name and of each directory in it, which is where a space stops
    // being between two words and becomes part of what a name ends in.
    let edge = |at: Option<usize>| match at.and_then(|at| pieces.get(at)) {
        None => true,
        Some(Piece::Char(c)) => std::path::is_separator(*c),
        Some(Piece::Byte(_)) => false,
    };
    let spaced_at_an_edge = |at: usize| names && (edge(at.checked_sub(1)) || edge(Some(at + 1)));
    let plain = (!names || !pieces.is_empty())
        && !pieces.iter().enumerate().any(|(at, piece)| match *piece {
            Piece::Byte(_) => true,
            Piece::Char(' ') => spaced_at_an_edge(at),
            Piece::Char(c) => invisible(c) || confusable_with_marking(c),
        });
    let mut out = String::new();
    if plain {
        for piece in pieces {
            if let Piece::Char(c) = *piece {
                out.push(c);
            }
        }
        return out;
    }
    out.push('"');
    for (at, piece) in pieces.iter().enumerate() {
        match *piece {
            Piece::Byte(byte) => out.push_str(&format!("\\x{byte:02x}")),
            Piece::Char(' ') if spaced_at_an_edge(at) => out.push('\u{2423}'),
            Piece::Char('"') => out.push_str("\\\""),
            Piece::Char('\\') => out.push_str("\\\\"),
            Piece::Char('\u{7f}') => out.push('\u{2421}'),
            Piece::Char(c) if (c as u32) < 0x20 => {
                out.push(char::from_u32(0x2400 + c as u32).unwrap_or('\u{fffd}'));
            }
            Piece::Char(c) if invisible(c) || confusable_with_marking(c) => {
                out.push_str(&format!("\\u{{{:x}}}", c as u32));
            }
            Piece::Char(c) => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A quarantined file the model would like to read.
///
/// Offered at the moment a read is refused, so the trust question is put where it matters rather
/// than only at startup. A yes writes the same rule into the trust map that `@` and the startup
/// question write, so this is the existing decision surfaced, not a second route to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VouchRequest {
    /// The file, as the user knows it. They are the only party shown this.
    pub path: String,
    /// The name the trust map will hold the rule under, in full, which is what a yes writes
    /// (TRUST-8). It covers that path and everything beneath it, so it is drawn under the path:
    /// a name that collapses to the project root says so there. Shown to the person and branched
    /// on by nothing.
    pub rule: String,
    /// The first lines of it, so the decision is about something they have seen, with each
    /// character that draws as nothing written out as a visible token
    /// ([`bravebot_core::invisible::spelled`]). The planner's copy of the file is the file's own
    /// bytes.
    ///
    /// Empty where the file's text cannot be shown, whatever the reason: an empty file, and one
    /// that is not valid UTF-8, arrive here the same way. The prompt says so in place of it, so
    /// whatever it says has to be true of all of them. What a file holds decides how it is
    /// previewed and never whether it is asked about.
    pub preview: String,
    /// The label the preview was released under, in the same short form the trail uses
    /// (LABEL-10).
    pub label: String,
    /// Whether the preview is only part of the file.
    pub truncated: bool,
    /// How many characters of the preview drew as nothing before they were written out, as
    /// [`OutputRequest::hidden`] is. Characters below the cut are not counted. Zero where the
    /// preview is empty.
    pub hidden: usize,
    /// What a check said about the whole file, or that it did not complete.
    ///
    /// The whole file and not the preview: the person is being asked to trust the path, so a
    /// verdict about the first few lines would be answering a smaller question than the one on the
    /// screen. It is advice on the footing [`VetRequest::verdict`] states, and here it is advice
    /// about a standing rule rather than about one read.
    pub verdict: Verdict,
    /// The check's own sentence about why, where it wrote one.
    pub reason: Option<String>,
    /// The label the check's sentence was released under, in the same short form the trail uses
    /// (LABEL-10). `None` where there is no sentence.
    pub reason_label: Option<String>,
}

/// A file the planner has asked to read that holds something the scan took for a credential.
///
/// The one question in this file that is not about an effect. Nothing is written, nothing runs
/// and nothing leaves the machine; what a yes agrees to is a *disclosure*, because the planner's
/// context goes to whoever performs inference and a file handed to it has been handed to them.
///
/// Separate from [`VouchRequest`] because the two ask opposite things about the same file. That
/// one asks whether a file nobody vouched for may be believed, and a yes writes a standing rule
/// into the trust map. This one is about a file already vouched for, asks whether it may be sent,
/// and writes no rule: the trust map already says the planner may read this path, and the scan
/// found a reason the person might not have meant it about this file.
///
/// It carries no preview of the file and no value. A finding is a kind, a location and a mask,
/// which is the whole of what [CRED-19] allows one to hold, and showing the person the line their
/// key is on would put the key on a screen to warn them it was about to be on a screen.
///
/// [CRED-19]: ../../../docs/specs/credential-protection.md
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExposureRequest {
    /// The file, as the person knows it.
    pub path: String,
    /// One line per finding: the kind, where it is, and a mask of the value.
    ///
    /// Already said the one way a finding may be said, so drawing one repeats no part of the
    /// value. See [`bravebot_core::credentials::Finding::describe`].
    pub credentials: Vec<String>,
}

impl ExposureRequest {
    /// A short description for a prompt line.
    pub fn summary(&self) -> String {
        format!(
            "let the model read {}, which holds {}",
            shown_name(&self.path),
            tally(self.credentials.len(), "credential", "credentials")
        )
    }
}

/// A frozen plan a manifest run is about to walk.
///
/// The whole run in one question, which is what makes it different from every other request here:
/// the others ask about one effect at the moment it is due, and this one is asked once, before any
/// of them, because in this mode nothing after the plan can change what the plan says. That is why
/// there is nothing to ask a second time and no answer worth remembering.
///
/// The steps are the driver's own rendering of a plan that came from a context holding the task
/// string and the driver's words, so unlike a write's body they are not somebody else's bytes and
/// are not drawn behind an untrusted margin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestRequest {
    /// The task, as the person typed it. Their own words, so it orients the plan below it.
    pub task: String,
    /// One line per step, in order, each naming its tier and what it would do.
    ///
    /// Rendered rather than structural because every destination in a step is already fixed: what
    /// a person is being shown is the program, and a line per step is the program written down.
    pub steps: Vec<String>,
}

/// The tools an MCP server offers, put to the person before any of them is offered (SERVERS-8).
///
/// The list as the client drew it and nothing else of the server's reply: each tool's name, its
/// arguments, the values each argument takes and its description. A yes promotes exactly this
/// text into the planner's context and records a digest of it, so what is drawn has to be all of
/// it, and that is why the description and each value are here uncut and marked by whoever draws
/// them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolListRequest {
    /// The alias the person gave the server.
    pub alias: String,
    /// Each tool, in the order the list holds them.
    pub tools: Vec<ListedTool>,
    /// How many tools the server listed that are not drawn, because this client refused them.
    pub refused: usize,
    /// How many tools were withheld by the server's allow or deny list.
    pub withheld: usize,
    /// What a check said about the list, or that none was made.
    pub verdict: Verdict,
    /// The check's own sentence about why, where it wrote one.
    pub reason: Option<String>,
}

/// One tool on a server's list, as it is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedTool {
    /// `alias:word`, the name a person reads and a rule matches.
    pub name: String,
    /// Each argument, as its name with its type and whether it is required after it, and apart
    /// from that the values the server says it takes.
    pub arguments: Vec<ListedToolArgument>,
    /// The server's own sentence about the tool, where it wrote one.
    pub description: Option<String>,
    /// Whether the server marks the tool read-only. Its word, not a check of what the tool does.
    pub read_only: bool,
}

/// One argument of a listed tool, as it is drawn (SERVERS-8).
///
/// The name comes from the alphabet of `bravebot_mcp::protocol::is_argument_name` and the type
/// from a fixed list, so `text` is drawn as the client's own. The values are the server's own
/// strings: any printable text up to a bound, so each is drawn behind the margin as a description
/// is, one row to a value, and none is joined into `text`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedToolArgument {
    /// `city (string, required)`: the name, the type and whether it is required.
    pub text: String,
    /// The values the argument takes where the server lists them, in the order it wrote them.
    pub choices: Vec<String>,
}

/// A call to an MCP server's tool the planner has asked for (SERVERS-7).
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is an independent fact a front end draws"
)]
pub struct McpCallRequest {
    /// The alias the person gave the server.
    pub alias: String,
    /// The tool's word on the server's list.
    pub tool: String,
    /// Each argument the planner wrote, as its name and its value in JSON.
    pub arguments: Vec<(String, String)>,
    /// The arguments of the later calls of the same round to the same tool that this question also
    /// covers, each as the planner wrote it (SERVERS-7). Empty where the call is asked on its own.
    pub also: Vec<Vec<(String, String)>>,
    /// The description of the tool on the list the person vouched for.
    pub description: Option<String>,
    /// Whether answer 2 can be recorded, which it cannot where there is no state directory to
    /// write it into, the session writes nothing, the server is declared to ask every call, the
    /// call is asked because its arguments are private, or a capability class asks about it.
    pub may_stand: bool,
    /// Whether the call is asked because its arguments are private, which no stored answer and no
    /// rule covers (SERVERS-7). The prompt says so and offers no answer that lasts. False where
    /// the server's declaration asks every call, since that reason holds for every later call.
    pub asked_for_private_arguments: bool,
    /// Whether the server's declaration says every call is asked about (SERVERS-21). The prompt
    /// says so and offers no answer that lasts, and the permission mode that answers every other
    /// call unasked does not answer this one.
    pub asked_every_call: bool,
    /// Whether a capability class the run is held to asks about this tool every time (SERVERS-34),
    /// which no stored answer covers. The prompt says so and offers no answer that lasts. False
    /// where either reason above holds, which is the one the prompt gives.
    pub asked_by_a_class: bool,
}

impl McpCallRequest {
    /// `weather:get_forecast`.
    pub fn name(&self) -> String {
        format!("{}:{}", self.alias, self.tool)
    }
}

/// A remote MCP server's request was redirected off where it was declared (SERVERS-11).
///
/// The destination is the server's own bytes, out of a `Location` header, released for this prompt
/// and for nothing after it: the planner is told the declared url and never this one. A yes rewrites
/// the declaration to it, so what is drawn has to be the url exactly as it would be written, with the
/// host and port it reaches beside it for the reason [`FetchRequest::host`] is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveRequest {
    /// The alias the person gave the server.
    pub alias: String,
    /// The url the declaration names, which is what somebody wrote.
    pub declared: String,
    /// Where the reply pointed, as a yes would declare it.
    pub destination: String,
    /// The host and port that destination reaches, taken from it rather than from its text.
    pub authority: String,
    /// Whether a yes can be written into the declarations, which it cannot where there is no state
    /// directory or the session writes nothing. Without it the move lasts for this session.
    pub may_record: bool,
}

/// The planner asked for a path the programs it starts cannot reach.
///
/// `path` is the spelling the planner gave, and the planner's own bytes: it is what the person
/// reads and what a yes judges, so what is drawn is exactly what is granted. `why` is content the
/// planner wrote for the person. A yes lasts for the session and marks nothing trusted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathRequest {
    /// The path as the sandbox will be told it, after the refusals have been applied.
    pub path: std::path::PathBuf,
    /// Whether programs may write it as well as read it.
    pub write: bool,
    /// The planner's reason.
    pub why: String,
}

/// The AWS account whose credentials were refused before a request was sent, for
/// [`Confirmer::sign_in`] (BACKEND-83). It is the person's own configuration and holds nothing a
/// model or a service wrote.
#[derive(Debug, Clone)]
pub struct SignInRequest {
    pub account: bravebot_config::bedrock::Bedrock,
}

impl SignInRequest {
    /// The command the sign-in runs, as a person would type it.
    pub fn command(&self) -> String {
        match &self.account.profile {
            Some(profile) => format!("aws sso login --profile {profile}"),
            None => "aws sso login".to_string(),
        }
    }
}

/// Programs a line started asked an allowed-hosts proxy for hosts no entry covers (SANDBOX-24).
///
/// `hosts` are names or addresses a program chose and the proxy refused. Each is a valid host name
/// or IP address as [`bravebot_sandbox::hosts::recordable`] allows and nothing else, so what is
/// drawn is exactly what a yes lists. They are the program's bytes and are not for the planner. A
/// yes lets later lines of the session reach them, subject to `deniedHosts`, and marks nothing
/// trusted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostRequest {
    pub hosts: Vec<String>,
}

/// A message the planner wants to send to another background session (MSG-3).
///
/// The name, the state and the directory are the roster's, read when the call was made. The text is
/// the planner's whole message, and the label is the one it will be sent under, assigned by the
/// policy layer from what the planner's context held. A person who answers yes is approving the
/// session named, and the words as drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageRequest {
    pub name: String,
    pub state: String,
    pub directory: String,
    pub text: String,
    pub label: bravebot_core::label::Label,
}

/// What the person decided about a message (MSG-3, MSG-4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageDecision {
    /// Send this one.
    Once,
    /// Send this one and the later ones to this session until the turn ends.
    ForTheTurn,
    /// Send nothing. Also what nobody being there to ask comes to.
    Decline,
}

/// The calls a plan's `apply` step resolved to, put to the person as one list before any is made
/// (`docs/design/manifest-apply.md`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyRequest {
    /// The alias of the server every call goes to.
    pub alias: String,
    /// The slot the list was read from, as the plan named it.
    pub list: String,
    /// Each call in order. Every value not written by the plan is untrusted content.
    pub calls: Vec<ApplyCall>,
    /// How many of the processor's rows were dropped, and why, in words this process wrote.
    pub dropped: Vec<(String, usize)>,
}

/// One call of an [`ApplyRequest`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyCall {
    /// The tool's word on the list a person vouched for.
    pub tool: String,
    /// Each argument as its name, its value, and where the value came from in this process's own
    /// words: the plan, an entry of the list, the processor, or an earlier call.
    pub arguments: Vec<(String, String, String)>,
    /// The earlier call this one depends on, by its index, which unticking takes with it.
    pub after: Option<usize>,
}

/// What the person decided about the calls of an [`ApplyRequest`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyDecision {
    /// The calls to make, by their index. Empty where none is to be made.
    pub kept: Vec<usize>,
    /// Whether the client refused without a person being asked, because it has no way to put the
    /// list. Only set with nothing kept.
    pub unasked: bool,
}

impl ApplyDecision {
    pub fn keep(kept: Vec<usize>) -> Self {
        Self {
            kept,
            unasked: false,
        }
    }

    /// Nothing kept, with somebody having been asked, so it is a decline and not [`Self::unasked`].
    pub fn reject() -> Self {
        Self::keep(Vec::new())
    }

    /// Make none of them, because nobody could be asked.
    pub fn unasked() -> Self {
        Self {
            kept: Vec::new(),
            unasked: true,
        }
    }
}

/// What the person decided about a fetch: the answer, and whether they kept the host for the
/// session (FETCH-3). The host kept is the one the request showed, never one the answer names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FetchDecision {
    pub decision: Decision,
    /// Never set with a refusal.
    pub keep_host: bool,
}

impl FetchDecision {
    /// An answer that keeps nothing.
    pub fn once(decision: Decision) -> Self {
        Self {
            decision,
            keep_host: false,
        }
    }

    /// A yes that also keeps the host for the session.
    pub fn for_the_session() -> Self {
        Self {
            decision: Decision::Approve,
            keep_host: true,
        }
    }
}

/// What the person decided about a call to a server's tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallDecision {
    pub decision: Decision,
    /// Whether they said to stop asking for this tool in this project. Never set with a refusal.
    pub stand: bool,
    /// What they typed beside the answer ([PROMPT-12]). Read through [`CallDecision::note`].
    ///
    /// [PROMPT-12]: ../../../docs/specs/prompting.md
    pub note: Option<String>,
    /// Whether the client refused without a person being asked, because it has no way to put the
    /// call (SERVERS-21). Only set with a refusal.
    pub unasked: bool,
}

impl CallDecision {
    pub fn approve() -> Self {
        Self {
            decision: Decision::Approve,
            stand: false,
            note: None,
            unasked: false,
        }
    }

    pub fn approve_and_stand() -> Self {
        Self {
            decision: Decision::Approve,
            stand: true,
            note: None,
            unasked: false,
        }
    }

    pub fn reject() -> Self {
        Self {
            decision: Decision::Reject,
            stand: false,
            note: None,
            unasked: false,
        }
    }

    /// A refusal that nobody was asked for: the client cannot put a call to a server declared to
    /// ask every call, so the call is refused and the planner and the person are told that
    /// (SERVERS-21).
    pub fn unasked() -> Self {
        Self {
            unasked: true,
            ..Self::reject()
        }
    }

    /// This answer with the words the person typed beside it ([PROMPT-12]).
    ///
    /// [PROMPT-12]: ../../../docs/specs/prompting.md
    pub fn with_note(self, note: &str) -> Self {
        Self {
            note: tidy_note(note),
            ..self
        }
    }

    /// What the person typed beside this answer, where the answer may carry it: only a plain yes or
    /// a refusal does, and never the answer that stands for the tool ([PROMPT-12]).
    ///
    /// [PROMPT-12]: ../../../docs/specs/prompting.md
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref().filter(|_| !self.stand)
    }
}

/// What the user decided about a run.
///
/// Two answers rather than one, because "yes" and "yes, and stop asking" are different things and
/// the second is the one that changes what happens next time. A refusal never remembers: nothing
/// about saying no is a reason to vouch for the program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunDecision {
    pub decision: Decision,
    /// Whether the person asked for these programs to stop being asked about this session.
    pub remember: bool,
    /// Whether the person asked for this exact line to stop being asked about past the session.
    ///
    /// A separate field from `remember` because the two keys grant different things with different
    /// lifetimes, and one field could not carry both: this one stops the asking and leaves every
    /// label where it was, while `remember` also says what the command prints may be read.
    pub record: bool,
    /// Whether the person asked for the scope this line is in to stop being asked about past the
    /// session ([RUN-20]).
    ///
    /// A third field rather than a variant of `record`, so a front end that sets `record` keeps
    /// meaning exactly the line. Never set together with `record`: the acting layer takes `record`
    /// first.
    ///
    /// [RUN-20]: ../../../docs/specs/tools/run.md
    pub record_scope: bool,
    /// Whether the person asked for the credential scopes the planner requested for this line to be
    /// remembered for the stages they were added to, and for how long ([SANDBOX-27]).
    ///
    /// Its own field: it neither stops the asking nor vouches for anything, so none of the other
    /// three can stand for it. Never set together with them by a front end in this tree, and an
    /// acting layer that sees both honours each one on its own terms.
    ///
    /// [SANDBOX-27]: ../../../docs/specs/sandboxing.md
    pub remember_reach: Option<crate::reach::Lasting>,
    /// The key the person chose for the owner the line's push leaves to ssh, from the prompt's
    /// [`RunRequest::key_choice`] ([SANDBOX-16]). Run with it and remembered for every session.
    ///
    /// [SANDBOX-16]: ../../../docs/specs/sandboxing.md
    pub key: Option<KeyAnswer>,
    /// What they typed beside the answer ([PROMPT-12]). Read through [`RunDecision::note`].
    ///
    /// [PROMPT-12]: ../../../docs/specs/prompting.md
    pub note: Option<String>,
}

impl RunDecision {
    /// This answer with the words the person typed beside it ([PROMPT-12]).
    ///
    /// [PROMPT-12]: ../../../docs/specs/prompting.md
    pub fn with_note(self, note: &str) -> Self {
        Self {
            note: tidy_note(note),
            ..self
        }
    }

    /// What the person typed beside this answer, where the answer may carry it: only a plain yes or
    /// a refusal does. Every answer that stands for more than this one run takes none
    /// ([PROMPT-12]).
    ///
    /// [PROMPT-12]: ../../../docs/specs/prompting.md
    pub fn note(&self) -> Option<&str> {
        let standing = self.remember
            || self.record
            || self.record_scope
            || self.remember_reach.is_some()
            || self.key.is_some();
        self.note.as_deref().filter(|_| !standing)
    }

    /// Run it with the key `answer` names offered first, and remember that choice for the owner.
    ///
    /// Vouches for nothing and records no line: it decides which key a push offers, and the next
    /// line pushing to that owner is asked about as it would have been.
    pub fn approve_with_key(answer: KeyAnswer) -> Self {
        Self {
            key: Some(answer),
            ..Self::approve()
        }
    }

    /// Run it this once.
    pub fn approve() -> Self {
        Self {
            decision: Decision::Approve,
            remember: false,
            record: false,
            record_scope: false,
            remember_reach: None,
            key: None,
            note: None,
        }
    }

    /// Run it, and stop asking about these programs for the rest of the session.
    pub fn approve_always() -> Self {
        Self {
            decision: Decision::Approve,
            remember: true,
            record: false,
            record_scope: false,
            remember_reach: None,
            key: None,
            note: None,
        }
    }

    /// Run it, and record this exact line so every session in this directory runs it unasked.
    ///
    /// Vouches for nothing: what the line prints keeps the label it would have had. The two
    /// lifetimes are separate keys because one is a decision about a label and the other is a
    /// decision about how long an answer lasts.
    pub fn approve_and_record() -> Self {
        Self {
            decision: Decision::Approve,
            remember: false,
            record: true,
            record_scope: false,
            remember_reach: None,
            key: None,
            note: None,
        }
    }

    /// Run it, and record the scope this line is in, so every session in this directory runs each
    /// sub-command of that group on the same repository with any number unasked.
    pub fn approve_and_record_scope() -> Self {
        Self {
            decision: Decision::Approve,
            remember: false,
            record: false,
            record_scope: true,
            remember_reach: None,
            key: None,
            note: None,
        }
    }

    /// Run it, and remember the credential scopes the planner requested for the stages they were
    /// added to, so the next plan for those programs carries them as a row the person reads.
    ///
    /// Vouches for nothing and stops no asking: what the line prints keeps the label it would have
    /// had, and a line that requests a scope is asked about every time ([SANDBOX-26]).
    ///
    /// [SANDBOX-26]: ../../../docs/specs/sandboxing.md
    pub fn approve_and_keep_reach(lasting: crate::reach::Lasting) -> Self {
        Self {
            decision: Decision::Approve,
            remember: false,
            record: false,
            record_scope: false,
            remember_reach: Some(lasting),
            key: None,
            note: None,
        }
    }

    /// Do not run it. Never remembers: a refusal is not a reason to vouch for anything.
    pub fn reject() -> Self {
        Self {
            decision: Decision::Reject,
            remember: false,
            record: false,
            record_scope: false,
            remember_reach: None,
            key: None,
            note: None,
        }
    }

    pub fn approved(&self) -> bool {
        self.decision == Decision::Approve
    }

    /// The line this answer asks to have recorded for `plan`, where it asks for one: the exact
    /// line, for `record`. The caller still asks the policy whether the plan may be remembered at
    /// all.
    pub fn line_to_record(&self, plan: &bravebot_core::command::Plan) -> Option<RememberedLine> {
        (self.approved() && self.record).then(|| RememberedLine::of(plan))
    }

    /// The scope this answer asks to have recorded for `plan`, where it asks for one.
    ///
    /// `record` outranks `record_scope`, so a front end that sets both gets the exact line and no
    /// scope. Only where the table lists the plan: for any other plan this answer records nothing.
    /// The caller still asks the policy whether the plan may be remembered at all.
    pub fn scope_to_record(&self, plan: &bravebot_core::command::Plan) -> Option<Scope> {
        if !self.approved() || self.record || !self.record_scope {
            return None;
        }
        scopes::offered_for(plan)
    }
}

/// Who answered a write question, as the confirmer that put it saw it (TRUST-4, TRACE-7).
///
/// Fixed words and a flag. Nothing a turn read is in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhoAnswered {
    /// The permission mode answered and nobody was asked. Holds the mode's name for the trail.
    Mode(&'static str),
    /// The question was put to a person.
    Person,
}

/// The name of the mode that answered a write, or `None` where a person was asked.
///
/// `said` is what the confirmer reported. Where it reported nothing, `read` is the mode as the
/// caller read it before the question, which is what a confirmer that is not a mode leaves.
pub(crate) fn answered_by(
    said: Option<WhoAnswered>,
    read: impl FnOnce() -> Option<&'static str>,
) -> Option<&'static str> {
    match said {
        Some(WhoAnswered::Mode(name)) => Some(name),
        Some(WhoAnswered::Person) => None,
        None => read(),
    }
}

/// What the user decided about a write.
///
/// The two standing answers are about what the credential scan found and nothing else ([CRED-13]).
/// Neither approves a later write: that is still asked about wherever the mode asks, with its own
/// diff, and only the scan's question is not put again. A refusal never remembers.
///
/// [CRED-13]: ../../../docs/specs/credential-protection.md
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteDecision {
    pub decision: Decision,
    /// Whether the person asked to stop being asked, this session, about what the scan finds in
    /// writes to this file.
    pub remember: bool,
    /// Whether the person asked for the same past the session, in this directory.
    pub record: bool,
    /// What they typed beside the answer ([PROMPT-12]). Read through [`WriteDecision::note`].
    ///
    /// [PROMPT-12]: ../../../docs/specs/prompting.md
    pub note: Option<String>,
    /// The body as the person saved it from their editor, where that is their answer ([WRITE-7]).
    /// Read through [`WriteDecision::edited`].
    ///
    /// [WRITE-7]: ../../../docs/specs/tools/write-file.md
    pub edited: Option<String>,
}

impl WriteDecision {
    /// This answer with the words the person typed beside it ([PROMPT-12]).
    ///
    /// [PROMPT-12]: ../../../docs/specs/prompting.md
    pub fn with_note(self, note: &str) -> Self {
        Self {
            note: tidy_note(note),
            ..self
        }
    }

    /// What the person typed beside this answer, where the answer may carry it: only a plain yes or
    /// a refusal does, and neither standing answer ([PROMPT-12]).
    ///
    /// [PROMPT-12]: ../../../docs/specs/prompting.md
    pub fn note(&self) -> Option<&str> {
        self.note
            .as_deref()
            .filter(|_| !self.remember && !self.record)
    }

    /// The body the person saved from their editor instead of answering, where they did
    /// ([WRITE-7]).
    ///
    /// Not an approval: the write is put to them again with this as its body, so nothing is written
    /// from it until a later answer says yes.
    ///
    /// [WRITE-7]: ../../../docs/specs/tools/write-file.md
    pub fn edited(&self) -> Option<&str> {
        self.edited.as_deref()
    }

    /// Hand back the body the person saved from their editor.
    ///
    /// Refuses, so a driver that does not read [`WriteDecision::edited`] writes nothing from it,
    /// and carries no standing answer and no note.
    pub fn edit(body: String) -> Self {
        Self {
            decision: Decision::Reject,
            remember: false,
            record: false,
            note: None,
            edited: Some(body),
        }
    }

    /// Write it this once.
    pub fn approve() -> Self {
        Self {
            decision: Decision::Approve,
            remember: false,
            record: false,
            note: None,
            edited: None,
        }
    }

    /// Write it, and stop asking about what the scan finds in this file for the session.
    pub fn approve_always() -> Self {
        Self {
            decision: Decision::Approve,
            remember: true,
            record: false,
            note: None,
            edited: None,
        }
    }

    /// Write it, and record the file so every session in this directory stops asking about it.
    pub fn approve_and_record() -> Self {
        Self {
            decision: Decision::Approve,
            remember: false,
            record: true,
            note: None,
            edited: None,
        }
    }

    /// Do not write it. Never remembers.
    pub fn reject() -> Self {
        Self {
            decision: Decision::Reject,
            remember: false,
            record: false,
            note: None,
            edited: None,
        }
    }

    pub fn approved(&self) -> bool {
        self.decision == Decision::Approve
    }
}

impl From<Decision> for WriteDecision {
    /// A yes or a no with no standing answer in it, which is every answer a front end without the
    /// two keys can give.
    fn from(decision: Decision) -> Self {
        match decision {
            Decision::Approve => Self::approve(),
            Decision::Reject => Self::reject(),
        }
    }
}

/// The most characters of a note a person typed beside an answer that reach the planner.
pub const NOTE_LIMIT: usize = 500;

/// A note a person typed beside an answer, as one line the planner is told, or `None` where there
/// is nothing in it.
///
/// Control characters become spaces so a note cannot start a line of its own and read as something
/// the driver said, and it is cut at [`NOTE_LIMIT`]. The words themselves are never read: nothing
/// here decides anything from what they say.
pub fn tidy_note(raw: &str) -> Option<String> {
    let line: String = raw
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') {
                ' '
            } else {
                c
            }
        })
        .take(NOTE_LIMIT)
        .collect();
    let line = line.trim();
    (!line.is_empty()).then(|| line.to_string())
}

/// `1 stage`, `2 stages`. Local rather than shared, since this crate's other copy is private to
/// the tools module.
fn tally(count: usize, one: &str, many: &str) -> String {
    if count == 1 {
        format!("{count} {one}")
    } else {
        format!("{count} {many}")
    }
}

/// A hook a plugin carries, about to fire for the first time in this session (PLUGIN-7).
///
/// Every field is drawn from the plugin's own files except `moment`, which is the driver's word
/// for the moment. The plugin's name and argv are untrusted: a front end draws them inside the
/// margin untrusted content is drawn in, writes out each character that draws as nothing and says
/// how many ([`HookRequest::hidden`], PROMPT-13), and decides nothing from them.
///
/// No field names a mode, a rule or a setting, so nothing but a person's answer can approve it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookRequest {
    /// The plugin's name, as its manifest wrote it.
    pub plugin: String,
    /// The moment the hook is attached to, in the word the hooks file spells it with.
    pub moment: &'static str,
    /// The program and its arguments with `${PLUGIN_ROOT}` already replaced (PLUGIN-13), one word
    /// each. These are the words the approval is a digest of.
    pub argv: Vec<String>,
    /// Whether a yes is written to `~/.bravebot/hooks-approved`. False in an incognito session and
    /// where the state directory cannot be written, and then a yes lasts until the session ends.
    pub records: bool,
}

impl HookRequest {
    /// How many characters in the plugin's name and argv words draw as nothing, which a front end
    /// writes out and says how many (PROMPT-13). The approval and the program that runs keep the
    /// words as they are.
    pub fn hidden(&self) -> usize {
        hidden_in(std::iter::once(self.plugin.as_str()).chain(self.argv.iter().map(String::as_str)))
    }
}

/// What a confirmer calls just before it puts a question to a person who can answer it.
///
/// Takes and returns nothing: what it is told is that a question is coming and not what it is
/// about (HOOK-5), and nothing it does changes the question (HOOK-6).
pub type PromptAlert = std::sync::Arc<dyn Fn() + Send + Sync>;

/// What the user decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Approve,
    Reject,
}

/// Something that can put a question to a person.
///
/// A trait so the kernel and the agent never depend on a terminal: the interactive session
/// prompts, a one-shot run refuses, and tests decide without either.
///
/// An implementer provides `confirm_write` and every other method declared without a body: the
/// questions (`confirm_run`, `confirm_fetch`, `confirm_path` and the rest), `ask_user` and
/// `interjection`. An implementation that cannot ask refuses, and says so itself. Failing closed is
/// the behaviour that matters most here, so the refusal is written out at every implementation
/// rather than inherited from a trait an implementor never read.
///
/// A method with a default body is optional. It reports a fact about the confirmer
/// (`asks_a_person`, `can_ask_about_a_hook`, `can_put_apply_lists`, `can_put_a_server_question`,
/// `answering_unasked`, `arrival`), does nothing (`alert_when_asking`), forwards to a required
/// question (`confirm_fetch_for_the_session`, and the `_noting_the_mode` methods, which also report
/// no mode), or refuses (`confirm_hook`, `confirm_apply`). Each method's own documentation says
/// what its default does.
pub trait Confirmer {
    /// Hand this confirmer what to call each time it is about to put a question to a person.
    ///
    /// A hook that does nothing by default, and not a question: it decides nothing and carries
    /// nothing from the request, so the failing-closed rule for questions does not reach it. Doing
    /// nothing is right for a confirmer that never asks (it is how an unattended run fires nothing,
    /// PROMPT-9) and for one that only forwards. A confirmer that answers some
    /// questions in advance has to call it for the others alone, since a question answered unasked
    /// is nobody being waited on.
    fn alert_when_asking(&mut self, _alert: Option<PromptAlert>) {}

    /// Whether a question put to this confirmer reaches a person.
    ///
    /// False for one that refuses without asking anyone, so a wrapper that would alert before each
    /// question it passes on does not alert for one nobody sees (PROMPT-9). A confirmer that
    /// returns false and does ask some question, as a one-shot run does for a plan, fires the alert
    /// it was handed through [`Confirmer::alert_when_asking`] for that question itself.
    fn asks_a_person(&self) -> bool {
        true
    }

    /// What this confirmer answers without a person, as a view that does not need the confirmer
    /// itself, or `None` where it answers nothing in advance.
    ///
    /// Taken once by whoever lends the confirmer to several runs at once, so that a question the
    /// mode answers is decided at once and only a question that reaches a person waits for the
    /// one confirmer (DELEGATE-16). Not a question, and the other way to fail closed: `None` means
    /// every question is put to the confirmer, which is what a confirmer that returns it did
    /// before this existed. A confirmer that returns a view must answer the same questions the
    /// same way itself, so the view and the confirmer cannot disagree.
    fn answering_unasked(&self) -> Option<crate::permission_mode::Unasked> {
        None
    }

    /// Whether this confirmer only collects the write questions, to show what an apply would ask
    /// (CHECKOUT-24). Where it does, a checkout's file is put to it and nothing more happens: no
    /// write, no removal and no answer in the trail. Such a confirmer also refuses, so a wrapper
    /// that does not forward this writes nothing either.
    fn only_looks(&self) -> bool {
        false
    }

    /// Ask about a write. Implementations must default to refusal when they cannot ask.
    ///
    /// The answer carries whether to stop asking about what the scan found as well as whether to
    /// write. An implementation that cannot ask must refuse **and** not remember, for the reason
    /// [`Confirmer::confirm_run`] gives.
    fn confirm_write(&mut self, request: &WriteRequest) -> WriteDecision;

    /// [`Confirmer::confirm_write`], and with the answer who gave it: the mode, which asked nobody,
    /// or a person who was asked (TRUST-4, TRACE-7).
    ///
    /// One call rather than a question and then a read of the mode, so the answer and who gave it
    /// come from one look at the mode. A mode changed between a read made before the question and
    /// the look the confirmer makes would otherwise leave a write compared as if nobody was asked
    /// after a person was. A confirmer that is not a mode, and a wrapper that does not forward
    /// this, answers `None`, and the caller falls back on the mode it read before asking.
    fn confirm_write_noting_the_mode(
        &mut self,
        request: &WriteRequest,
    ) -> (WriteDecision, Option<WhoAnswered>) {
        (self.confirm_write(request), None)
    }

    /// Ask a person about a write that edit/auto/run mode shortcuts do not answer (`IMAGEGEN-6`).
    ///
    /// `Plan` still refuses unasked and `Bypass` still answers unasked (`MODE-4`); `Ask`,
    /// `AcceptEdits`, `Auto`, and `AcceptRuns` all forward the question to the person.
    fn confirm_personal_write_noting_the_mode(
        &mut self,
        request: &WriteRequest,
    ) -> (WriteDecision, Option<WhoAnswered>) {
        (self.confirm_write(request), None)
    }

    /// Ask about running a pipeline. Implementations must default to refusal when they cannot ask.
    ///
    /// Separate from [`Confirmer::confirm_write`] because the two are not the same question and a
    /// reviewer needs them not to look alike: a write shows a diff of a file, and a run shows argv
    /// that is about to execute with the access the user's own shell has.
    ///
    /// The answer carries whether to remember the programs as well as whether to run them. An
    /// implementation that cannot ask must refuse **and** not remember: inferring a standing
    /// permission from a question nobody answered is worse than inferring a single one.
    fn confirm_run(&mut self, request: &RunRequest) -> RunDecision;

    /// Ask whether the planner may read a command's output. Implementations must default to
    /// refusal when they cannot ask.
    ///
    /// The answer rests on bytes rather than on a prediction, so an implementation that cannot show
    /// them must refuse: approving unseen is the one thing this question cannot mean. The verdict
    /// does not rescue that, on the footing [`Confirmer::confirm_vetted_read`] states.
    fn confirm_read_output(&mut self, request: &OutputRequest) -> Decision;

    /// Ask whether the planner may read one quarantined slot that a check has looked at.
    /// Implementations must default to refusal when they cannot ask.
    ///
    /// Separate from [`Confirmer::confirm_read_output`] because what a yes covers is different.
    /// That one is about what a program printed, and only about that; this one is about any
    /// quarantined slot, including a file, and still vouches for nothing but the bytes in front
    /// of the reader: no trust rule is written, so the next read of the same file asks again.
    ///
    /// The verdict travels with the request and is not an answer to it. It says which warning the
    /// prompt carries; whether the planner gets the bytes is the person's to say, and an
    /// implementation that answered from the verdict would be letting a second model decide.
    fn confirm_vetted_read(&mut self, request: &VetRequest) -> Decision;

    /// Ask about fetching a URL. Implementations must default to refusal when they cannot ask.
    ///
    /// Separate from [`Confirmer::confirm_run`] because what a yes grants is different. Vouching
    /// for a command trusts what it prints, since a person can read one command and answer for
    /// both; a host will send whatever it likes on every later request, so approving one is
    /// consent to talk to it and never a claim about what it returns.
    fn confirm_fetch(&mut self, request: &FetchRequest) -> Decision;

    /// [`Confirmer::confirm_fetch`], where the person may also keep the host for the session
    /// (FETCH-3). Asked only for a URL the planner proposed, never for a redirect hop.
    ///
    /// A confirmer that offers no such answer, which is every one but the terminal and the desktop
    /// window, answers through [`Confirmer::confirm_fetch`] and keeps nothing.
    fn confirm_fetch_for_the_session(&mut self, request: &FetchRequest) -> FetchDecision {
        FetchDecision::once(self.confirm_fetch(request))
    }

    /// Ask whether to start a language server. Implementations must default to refusal when they
    /// cannot ask.
    ///
    /// Separate from [`Confirmer::confirm_run`] because what a yes grants has a different shape: a
    /// run is one argv that executes and exits, and this is a process that lives for the session.
    /// What it does not grant is anything about the answers: a server's output is labelled by the
    /// trust map either way, so this question is about starting a process and never about believing
    /// it.
    fn confirm_server(&mut self, request: &ServerRequest) -> Decision;

    /// [`Confirmer::confirm_server`], and with the answer the name of the mode that gave it where a
    /// mode approved the start without asking anybody (LSP-5, TRACE-7).
    ///
    /// One call rather than a question and then a query about it, so the name is the mode in force
    /// when the question was answered and not at a later read (MODE-8), and no other question can
    /// come between the two. A confirmer that is not a mode, and a wrapper that does not forward
    /// this, answers `None`, which the trail reads as an answer nobody's mode gave.
    fn confirm_server_noting_the_mode(
        &mut self,
        request: &ServerRequest,
    ) -> (Decision, Option<&'static str>) {
        (self.confirm_server(request), None)
    }

    /// Ask whether a frozen plan may run at all. Implementations must default to refusal when they
    /// cannot ask.
    ///
    /// The only question here about a whole run rather than one effect, and the only one asked
    /// before anything has happened. A manifest run fixes every destination while the task string
    /// is the only input in existence, so this is the last moment at which what is about to happen
    /// is still a proposal, and the first at which anybody could have read it.
    ///
    /// A yes covers this plan and stops there. There is no standing form of it: a plan is written
    /// afresh for each run, so remembering an answer would be approving steps nobody has seen. It
    /// is also not an answer to any other question in this trait. What it grants beyond running
    /// the plan is the default question of each call to a server's tool the plan fixed, which the
    /// step then does not put (MANIFEST-15), and only where a person gave it.
    fn confirm_manifest(&mut self, request: &ManifestRequest) -> Decision;

    /// [`Confirmer::confirm_manifest`], and the mode that answered where a mode did rather than a
    /// person, so a plan bypassing approved is not taken for one somebody read (MANIFEST-15).
    fn confirm_manifest_noting_the_mode(
        &mut self,
        request: &ManifestRequest,
    ) -> (Decision, Option<&'static str>) {
        (self.confirm_manifest(request), None)
    }

    /// Ask whether to vouch for a quarantined file the model wants to read. Implementations must
    /// default to refusal when they cannot ask.
    ///
    /// A yes records a rule in the trust map, so it is a standing decision about the path rather
    /// than about one read. That makes it the widest of the three questions a check runs before,
    /// and the verdict travels with it for the same reason it travels with the other two.
    fn confirm_vouch(&mut self, request: &VouchRequest) -> Decision;

    /// [`Confirmer::confirm_vouch`], and with the answer the name of the mode that gave it where a
    /// mode approved the vouch without asking anybody (MODE-4, TRACE-7).
    ///
    /// One call rather than a question and then a query about it, so the name is the mode in force
    /// when the question was answered and not at a later read (MODE-8). A confirmer that is not a
    /// mode, and a wrapper that does not forward this, answers `None`, which the trail reads as a
    /// person having been offered the chance and agreed.
    fn confirm_vouch_noting_the_mode(
        &mut self,
        request: &VouchRequest,
    ) -> (Decision, Option<&'static str>) {
        (self.confirm_vouch(request), None)
    }
    /// Ask whether the planner may be given a vouched file the scan found a credential in.
    /// Implementations must default to refusal when they cannot ask.
    ///
    /// Separate from [`Confirmer::confirm_vouch`] because it is the opposite question about the
    /// same file: that one asks whether a file may be believed, and this asks whether a file that
    /// already is may be sent. A yes covers this path for the session and writes no rule
    /// anywhere, so it widens nothing and the next session asks again.
    ///
    /// An implementation that cannot ask must refuse, and refusing costs only the text: the
    /// planner is told the file was held back and why, so it can work without it or say what it
    /// needed it for.
    fn confirm_exposing_read(&mut self, request: &ExposureRequest) -> Decision;

    /// [`Confirmer::confirm_exposing_read`], and with the answer the name of the mode that gave it
    /// where a mode approved the read without asking anybody (MODE-4, TRACE-7).
    ///
    /// One call rather than a question and then a query about it, so the name is the mode in force
    /// when the question was answered and not at a later read (MODE-8). A confirmer that is not a
    /// mode, and a wrapper that does not forward this, answers `None`, which the trail reads as a
    /// person having agreed.
    fn confirm_exposing_read_noting_the_mode(
        &mut self,
        request: &ExposureRequest,
    ) -> (Decision, Option<&'static str>) {
        (self.confirm_exposing_read(request), None)
    }

    /// Ask whether the tools an MCP server offers may be offered to the planner. Implementations
    /// must default to refusal when they cannot ask.
    ///
    /// A yes promotes the list as drawn, descriptions and all, for the rest of the session and
    /// records nothing, so the next session asks again.
    fn confirm_tool_list(&mut self, request: &ToolListRequest) -> Decision;

    /// Ask about one call to an MCP server's tool. Implementations must default to refusal, and
    /// to recording nothing, when they cannot ask.
    fn confirm_mcp_call(&mut self, request: &McpCallRequest) -> CallDecision;

    /// Ask about the calls a plan's `apply` step resolved to, as one list. Nothing but a person
    /// answers it: no mode, rule or earlier answer does, and a client that cannot put the list
    /// refuses it unasked, which is the default.
    fn confirm_apply(&mut self, _request: &ApplyRequest) -> ApplyDecision {
        ApplyDecision::unasked()
    }

    /// Whether [`Confirmer::confirm_apply`] can put a list to a person here. A plan whose `apply`
    /// step would put its list is refused before it is put to anybody where it cannot, rather than
    /// failing at the step after the person approved it and the reads ran (MANIFEST-16).
    fn can_put_apply_lists(&mut self) -> bool {
        false
    }

    /// Ask whether a remote MCP server is now where its request was redirected. Implementations must
    /// refuse when they cannot ask, and bypassing every check refuses too (SERVERS-13).
    ///
    /// Separate from [`Confirmer::confirm_fetch`] because a yes is not consent to one request. It
    /// rewrites what the person declared, so every later call, and every later session, goes to the
    /// new destination with the server's arguments and its session id.
    fn confirm_move(&mut self, request: &MoveRequest) -> Decision;

    /// Whether [`Confirmer::confirm_hook`] puts its question to a person who can answer it.
    ///
    /// False unless an implementation says otherwise, so a confirmer written without a thought for
    /// plugin hooks fires none (PLUGIN-7: where nobody can be asked, the hook does not fire). True
    /// only for a front end that draws the question and reads an answer. Read once, when a turn
    /// begins, and never from anything a plugin wrote.
    fn can_ask_about_a_hook(&self) -> bool {
        false
    }

    /// Whether [`Confirmer::sign_in`] puts the sign-in in front of a person here (BACKEND-83).
    /// Where it does not, the request path runs `aws sso login` itself and shows nothing of it.
    fn can_show_a_sign_in(&self) -> bool {
        false
    }

    /// Sign in to AWS again, saying why and showing what the command prints (BACKEND-83). True
    /// means the sign-in finished and the request is to be sent again. Nothing is asked first:
    /// the sign-in runs, and a stop key ends it.
    fn sign_in(&mut self, _request: &SignInRequest) -> bool {
        false
    }

    /// Whether a request for input an MCP server made while a call waits is put to a person through
    /// [`Confirmer::ask_user`] (SERVERS-28), and where it is not, why not.
    ///
    /// Not a question, and no method here asks one for the server: the form is put through
    /// `ask_user`, which every front end that can ask already draws, so this adds no moment to
    /// implement. The default is `Err(Headless)`, so a confirmer written without a thought for
    /// servers that ask answers `cancel` for them and nobody is asked: a front end opts in by
    /// returning `Ok`, and only one that draws the form and reads the answer may. A mode that answers
    /// no question about information answers `Err(Bypass)` here, whatever the confirmer behind it
    /// says (MODE-7). Read each time a server asks, and never from anything a server wrote.
    fn can_put_a_server_question(&self) -> Result<(), bravebot_core::policy::NobodyToAsk> {
        Err(bravebot_core::policy::NobodyToAsk::Headless)
    }

    /// Ask whether a hook a plugin carries may fire, naming the plugin, the moment and the argv
    /// (PLUGIN-7). Implementations must refuse when they cannot ask.
    ///
    /// Separate from [`Confirmer::confirm_run`] because a yes is about a program that will start on a
    /// moment of every later turn, and is recorded against the plugin's tree digest. No mode and no
    /// allow rule answers it, as none answers the install prompt (PLUGIN-4): a wrapper passes it to
    /// the confirmer behind it and nothing else. The refusal is the default body, so a test double
    /// that does not mention hooks answers no.
    fn confirm_hook(&mut self, _request: &HookRequest) -> Decision {
        Decision::Reject
    }

    /// Ask whether programs the planner starts may reach one more path for the rest of the session.
    /// Implementations must refuse when they cannot ask.
    ///
    /// Separate from [`Confirmer::confirm_run`] because a yes is not about a line: it widens what
    /// every later line can reach, for the session, and nothing else. It marks no directory
    /// trusted, which is the difference from opening one by name.
    fn confirm_path(&mut self, request: &PathRequest) -> Decision;

    /// Ask whether programs the planner starts may reach hosts that the session's allowed-hosts
    /// list does not cover, for the rest of the session. Implementations must refuse when they
    /// cannot ask.
    ///
    /// Asked after a line has stopped, about hosts its programs already asked for and were refused,
    /// so nothing waits on the answer. Separate from [`Confirmer::confirm_path`] because the hosts
    /// were chosen by a program, and a yes widens the network and no directory.
    fn confirm_host(&mut self, request: &HostRequest) -> Decision;

    /// Ask whether a message the planner wrote may be sent to another background session.
    /// Implementations must decline when they cannot ask.
    ///
    /// Separate from every other question here because what a yes grants is a place for words to go:
    /// the text becomes part of another planner's context, and the person is the only check on it
    /// that does not rest on the sender's model. Only a background session sends, so a front end
    /// that hosts none declines. No mode and no allow rule answers it.
    fn confirm_message(&mut self, request: &MessageRequest) -> MessageDecision;

    /// Put a series of questions to the person, one answer per question in the order they were
    /// asked.
    ///
    /// Implementations that cannot ask must return **no answers at all**, rather than a decline
    /// for each question. The kernel reads a missing answer as a decline anyway, and saying
    /// nothing is the one reply that cannot be wrong about how many questions there were.
    ///
    /// The questions arrive already shaped and released by the kernel, so an implementation
    /// draws what it was handed rather than formatting anything itself.
    fn ask_user(&mut self, asking: &Asking) -> Vec<Answer>;

    /// Whatever the person has typed since the last time this was asked, or `None`.
    ///
    /// The one method here that is not a question, and it is here because this trait is the
    /// person's end of a turn: everything else asks them something, and this asks whether they
    /// have said something unprompted. It is the reverse direction over the same connection, which
    /// is why it lives beside them rather than in [`crate::report::Reporter`], where nothing has a
    /// reply.
    ///
    /// **Must not block.** A question waits because nothing may proceed without an answer; this is
    /// asked between rounds of a turn that is going perfectly well, and an implementation that
    /// waited would stall every turn on a person who is not typing. Nothing waiting is the
    /// ordinary answer and `None` is what says so.
    ///
    /// The line comes back as the user typed it, already whole: anything standing in it for
    /// something else was resolved when they pressed the key. See
    /// [`Policy::admit_interjection`](bravebot_core::policy::Policy::admit_interjection) for what
    /// it may and may not do once it arrives.
    fn interjection(&mut self) -> Option<String>;

    /// A handle that reads whether a line is waiting for [`Confirmer::interjection`], without
    /// taking it.
    ///
    /// For a turn that is waiting on a model and so cannot poll between rounds. It is how a line
    /// typed during the wait ends the wait early when the reply is no more than thinking or a call
    /// being written (INPUT-10), and it ends a `job_output` wait the same way (RUN-17). The answer
    /// is only about whether a line is there: reading it changes nothing, and the line itself still
    /// comes from [`Confirmer::interjection`].
    ///
    /// A confirmer nobody types into has none, which is what the default says.
    fn arrival(&self) -> crate::interjections::Arrival {
        crate::interjections::Arrival::never()
    }
}

/// Nobody to ask: refuses every write and answers no question.
///
/// The right behaviour where no one is there: a one-shot command, a pipeline, a cron job.
/// Silently approving in a non-interactive context would make the confirmation decorative
/// exactly where it matters most, and answering a question on the user's behalf would put words
/// in their mouth that the planner would then treat as theirs.
#[derive(Debug, Default)]
pub struct Unattended;

impl Confirmer for Unattended {
    /// Nobody is asked, so nothing is alerted for.
    fn asks_a_person(&self) -> bool {
        false
    }

    /// Refuses. Nothing about a test double is a person agreeing to start a process.
    fn confirm_server(&mut self, _request: &ServerRequest) -> Decision {
        Decision::Reject
    }

    /// Refuses. Nobody is there to approve reach.
    fn confirm_path(&mut self, _request: &PathRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_host(&mut self, _request: &HostRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_message(&mut self, _request: &MessageRequest) -> MessageDecision {
        MessageDecision::Decline
    }

    /// Refuses. Nobody is there to say a server is where its reply pointed.
    fn confirm_move(&mut self, _request: &MoveRequest) -> Decision {
        Decision::Reject
    }

    /// Refuses, so a manifest run nobody is watching stops before its first step.
    ///
    /// The plan is written by a model during the run, so there is no version of this a script could
    /// have agreed to in advance the way it agrees to a command it typed. What a script may do is
    /// say that nothing will be asked, with `--dangerously-skip-permissions`, and that is the one
    /// path where a plan runs unread.
    fn confirm_manifest(&mut self, _request: &ManifestRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_write(&mut self, _request: &WriteRequest) -> WriteDecision {
        WriteDecision::reject()
    }

    fn confirm_run(&mut self, _request: &RunRequest) -> RunDecision {
        RunDecision::reject()
    }

    fn confirm_read_output(&mut self, _request: &OutputRequest) -> Decision {
        Decision::Reject
    }

    /// Refuses. A check that said the content looked safe is not a person, and a run with nobody
    /// watching that promoted a slot on a second model's word would be the one place in the
    /// system where an approval came from a model.
    fn confirm_vetted_read(&mut self, _request: &VetRequest) -> Decision {
        Decision::Reject
    }

    /// Refuses. Nothing about a test double is a person agreeing to talk to a host.
    fn confirm_fetch(&mut self, _request: &FetchRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_vouch(&mut self, _request: &VouchRequest) -> Decision {
        Decision::Reject
    }

    /// Refuses, so a file nobody can be warned about is not sent to a model. The read itself was
    /// allowed; what this declines is handing the text over, and the planner is told why.
    fn confirm_exposing_read(&mut self, _request: &ExposureRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_tool_list(&mut self, _request: &ToolListRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_mcp_call(&mut self, _request: &McpCallRequest) -> CallDecision {
        CallDecision::reject()
    }

    fn ask_user(&mut self, _asking: &Asking) -> Vec<Answer> {
        Vec::new()
    }

    /// Nobody is typing.
    fn interjection(&mut self) -> Option<String> {
        None
    }
}

/// Collects the write questions an apply would put and refuses each one (CHECKOUT-24). Every other
/// question is answered as [`Unattended`] answers it.
#[derive(Debug, Default)]
pub(crate) struct Looking {
    pub(crate) asked: Vec<WriteRequest>,
}

impl Confirmer for Looking {
    fn asks_a_person(&self) -> bool {
        false
    }

    fn only_looks(&self) -> bool {
        true
    }

    fn confirm_write(&mut self, request: &WriteRequest) -> WriteDecision {
        self.asked.push(request.clone());
        WriteDecision::reject()
    }

    fn confirm_server(&mut self, request: &ServerRequest) -> Decision {
        Unattended.confirm_server(request)
    }

    fn confirm_path(&mut self, request: &PathRequest) -> Decision {
        Unattended.confirm_path(request)
    }

    fn confirm_host(&mut self, request: &HostRequest) -> Decision {
        Unattended.confirm_host(request)
    }

    fn confirm_message(&mut self, request: &MessageRequest) -> MessageDecision {
        Unattended.confirm_message(request)
    }

    fn confirm_move(&mut self, request: &MoveRequest) -> Decision {
        Unattended.confirm_move(request)
    }

    fn confirm_manifest(&mut self, request: &ManifestRequest) -> Decision {
        Unattended.confirm_manifest(request)
    }

    fn confirm_run(&mut self, request: &RunRequest) -> RunDecision {
        Unattended.confirm_run(request)
    }

    fn confirm_read_output(&mut self, request: &OutputRequest) -> Decision {
        Unattended.confirm_read_output(request)
    }

    fn confirm_vetted_read(&mut self, request: &VetRequest) -> Decision {
        Unattended.confirm_vetted_read(request)
    }

    fn confirm_fetch(&mut self, request: &FetchRequest) -> Decision {
        Unattended.confirm_fetch(request)
    }

    fn confirm_vouch(&mut self, request: &VouchRequest) -> Decision {
        Unattended.confirm_vouch(request)
    }

    fn confirm_exposing_read(&mut self, request: &ExposureRequest) -> Decision {
        Unattended.confirm_exposing_read(request)
    }

    fn confirm_tool_list(&mut self, request: &ToolListRequest) -> Decision {
        Unattended.confirm_tool_list(request)
    }

    fn confirm_mcp_call(&mut self, request: &McpCallRequest) -> CallDecision {
        Unattended.confirm_mcp_call(request)
    }

    fn ask_user(&mut self, asking: &Asking) -> Vec<Answer> {
        Unattended.ask_user(asking)
    }

    fn interjection(&mut self) -> Option<String> {
        None
    }
}

/// Answers the question about a plugin's hook with one fixed decision and records each time it was
/// put. Test-only, and named so its use is conspicuous.
///
/// It can be asked, so a turn puts the question to it, and it refuses every other question as
/// [`Unattended`] does.
pub struct AnswersHooks {
    /// What every hook question is answered.
    pub answer: Decision,
    /// The questions put, in order.
    pub asked: Vec<HookRequest>,
    /// Whether a sign-in finishes, or `None` where none can be shown.
    pub signing_in: Option<bool>,
    /// How many sign-ins were run.
    pub sign_ins: u32,
    /// Run each time a question is put, before it is answered, and during a sign-in: what happens
    /// while a person is at it.
    during: Option<Box<dyn FnMut() + Send>>,
}

impl std::fmt::Debug for AnswersHooks {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("AnswersHooks")
            .field("answer", &self.answer)
            .field("asked", &self.asked)
            .finish_non_exhaustive()
    }
}

impl AnswersHooks {
    pub fn new(answer: Decision) -> Self {
        Self {
            answer,
            asked: Vec::new(),
            signing_in: None,
            sign_ins: 0,
            during: None,
        }
    }

    /// Runs `action` each time a question is put, before the answer is returned, as when something
    /// else changes while the person reads the question.
    pub fn before_answering(mut self, action: impl FnMut() + Send + 'static) -> Self {
        self.during = Some(Box::new(action));
        self
    }
}

impl Confirmer for AnswersHooks {
    fn can_show_a_sign_in(&self) -> bool {
        self.signing_in.is_some()
    }

    fn sign_in(&mut self, _request: &SignInRequest) -> bool {
        self.sign_ins += 1;
        if let Some(action) = self.during.as_mut() {
            action();
        }
        self.signing_in.unwrap_or(false)
    }

    fn can_ask_about_a_hook(&self) -> bool {
        true
    }

    fn confirm_hook(&mut self, request: &HookRequest) -> Decision {
        self.asked.push(request.clone());
        if let Some(action) = self.during.as_mut() {
            action();
        }
        self.answer
    }

    fn confirm_server(&mut self, request: &ServerRequest) -> Decision {
        Unattended.confirm_server(request)
    }

    fn confirm_path(&mut self, request: &PathRequest) -> Decision {
        Unattended.confirm_path(request)
    }

    fn confirm_host(&mut self, request: &HostRequest) -> Decision {
        Unattended.confirm_host(request)
    }

    fn confirm_message(&mut self, request: &MessageRequest) -> MessageDecision {
        Unattended.confirm_message(request)
    }

    fn confirm_move(&mut self, request: &MoveRequest) -> Decision {
        Unattended.confirm_move(request)
    }

    fn confirm_manifest(&mut self, request: &ManifestRequest) -> Decision {
        Unattended.confirm_manifest(request)
    }

    fn confirm_write(&mut self, request: &WriteRequest) -> WriteDecision {
        Unattended.confirm_write(request)
    }

    fn confirm_run(&mut self, request: &RunRequest) -> RunDecision {
        Unattended.confirm_run(request)
    }

    fn confirm_read_output(&mut self, request: &OutputRequest) -> Decision {
        Unattended.confirm_read_output(request)
    }

    fn confirm_vetted_read(&mut self, request: &VetRequest) -> Decision {
        Unattended.confirm_vetted_read(request)
    }

    fn confirm_fetch(&mut self, request: &FetchRequest) -> Decision {
        Unattended.confirm_fetch(request)
    }

    fn confirm_vouch(&mut self, request: &VouchRequest) -> Decision {
        Unattended.confirm_vouch(request)
    }

    fn confirm_exposing_read(&mut self, request: &ExposureRequest) -> Decision {
        Unattended.confirm_exposing_read(request)
    }

    fn confirm_tool_list(&mut self, request: &ToolListRequest) -> Decision {
        Unattended.confirm_tool_list(request)
    }

    fn confirm_mcp_call(&mut self, request: &McpCallRequest) -> CallDecision {
        Unattended.confirm_mcp_call(request)
    }

    fn ask_user(&mut self, asking: &Asking) -> Vec<Answer> {
        Unattended.ask_user(asking)
    }

    fn interjection(&mut self) -> Option<String> {
        None
    }
}

/// Approves every write. Test-only, and named so its use is conspicuous.
///
/// Answers no question even so: approving a write is a yes to something the test set up, while
/// choosing an option would be inventing an answer no test asked for.
#[derive(Debug, Default)]
pub struct ApproveWrites;

impl Confirmer for ApproveWrites {
    /// Refuses: this double approves writes and nothing else.
    fn confirm_server(&mut self, _request: &ServerRequest) -> Decision {
        Decision::Reject
    }

    /// Refuses. Approving the writes in a plan is not approving the plan: a test that wants a whole
    /// run to go ahead unattended says so the way a person does, with a permission mode.
    fn confirm_manifest(&mut self, _request: &ManifestRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_write(&mut self, _request: &WriteRequest) -> WriteDecision {
        WriteDecision::approve()
    }

    /// Refuses. The name says writes, and a test that wanted a program to run should have to say
    /// so: approving execution as a side effect of approving writes is how a test ends up running
    /// something nobody meant it to.
    fn confirm_run(&mut self, _request: &RunRequest) -> RunDecision {
        RunDecision::reject()
    }

    fn confirm_read_output(&mut self, _request: &OutputRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_vetted_read(&mut self, _request: &VetRequest) -> Decision {
        Decision::Reject
    }

    /// Refuses. Nothing about a test double is a person agreeing to talk to a host.
    fn confirm_fetch(&mut self, _request: &FetchRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_vouch(&mut self, _request: &VouchRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_exposing_read(&mut self, _request: &ExposureRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_tool_list(&mut self, _request: &ToolListRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_mcp_call(&mut self, _request: &McpCallRequest) -> CallDecision {
        CallDecision::reject()
    }

    /// Refuses. This double answers no question about reach.
    fn confirm_path(&mut self, _request: &PathRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_host(&mut self, _request: &HostRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_message(&mut self, _request: &MessageRequest) -> MessageDecision {
        MessageDecision::Decline
    }

    fn confirm_move(&mut self, _request: &MoveRequest) -> Decision {
        Decision::Reject
    }

    fn ask_user(&mut self, _asking: &Asking) -> Vec<Answer> {
        Vec::new()
    }

    /// Nobody is typing.
    fn interjection(&mut self) -> Option<String> {
        None
    }
}

/// Takes the first option of every question, and refuses writes. Test-only.
#[derive(Debug, Default)]
pub struct ChoosesFirst;

impl Confirmer for ChoosesFirst {
    /// Refuses: this double answers questions and approves nothing.
    fn confirm_server(&mut self, _request: &ServerRequest) -> Decision {
        Decision::Reject
    }

    /// Refuses: this double answers questions and approves nothing.
    fn confirm_manifest(&mut self, _request: &ManifestRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_write(&mut self, _request: &WriteRequest) -> WriteDecision {
        WriteDecision::reject()
    }

    fn confirm_run(&mut self, _request: &RunRequest) -> RunDecision {
        RunDecision::reject()
    }

    fn confirm_read_output(&mut self, _request: &OutputRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_vetted_read(&mut self, _request: &VetRequest) -> Decision {
        Decision::Reject
    }

    /// Refuses. Nothing about a test double is a person agreeing to talk to a host.
    fn confirm_fetch(&mut self, _request: &FetchRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_vouch(&mut self, _request: &VouchRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_exposing_read(&mut self, _request: &ExposureRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_tool_list(&mut self, _request: &ToolListRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_mcp_call(&mut self, _request: &McpCallRequest) -> CallDecision {
        CallDecision::reject()
    }

    /// Refuses. This double answers no question about reach.
    fn confirm_path(&mut self, _request: &PathRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_host(&mut self, _request: &HostRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_message(&mut self, _request: &MessageRequest) -> MessageDecision {
        MessageDecision::Decline
    }

    fn confirm_move(&mut self, _request: &MoveRequest) -> Decision {
        Decision::Reject
    }

    fn ask_user(&mut self, asking: &Asking) -> Vec<Answer> {
        asking
            .prompts
            .iter()
            .map(|prompt| match prompt.rows.first() {
                Some(row) => Answer::Chosen(vec![row.index]),
                // Nothing to choose. Inventing text here would test the wrong thing.
                None => Answer::Declined,
            })
            .collect()
    }

    /// Nobody is typing.
    fn interjection(&mut self) -> Option<String> {
        None
    }
}

/// Approves every run and every write. Test-only, and named so its use is conspicuous.
///
/// Exists because a test of the `run` tool needs the approval to succeed, and [`ApproveWrites`]
/// deliberately refuses runs.
#[derive(Debug, Default)]
pub struct ApproveRuns;

impl Confirmer for ApproveRuns {
    /// Refuses: approving a run is not approving a process that outlives it.
    fn confirm_server(&mut self, _request: &ServerRequest) -> Decision {
        Decision::Reject
    }

    /// Refuses: approving the effects in a plan is not approving the plan.
    fn confirm_manifest(&mut self, _request: &ManifestRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_write(&mut self, _request: &WriteRequest) -> WriteDecision {
        WriteDecision::approve()
    }

    /// Approves this run without vouching for anything. A test that wants the trusted list
    /// exercised says so with [`RemembersRuns`], so no test picks up a standing permission it
    /// never asked for.
    fn confirm_run(&mut self, _request: &RunRequest) -> RunDecision {
        RunDecision::approve()
    }

    /// Refuses. A test that wants output read says so with [`ReadsOutput`], so no test picks up
    /// quarantined bytes it never asked for.
    fn confirm_read_output(&mut self, _request: &OutputRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_vetted_read(&mut self, _request: &VetRequest) -> Decision {
        Decision::Reject
    }

    /// Refuses. Nothing about a test double is a person agreeing to talk to a host.
    fn confirm_fetch(&mut self, _request: &FetchRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_vouch(&mut self, _request: &VouchRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_exposing_read(&mut self, _request: &ExposureRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_tool_list(&mut self, _request: &ToolListRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_mcp_call(&mut self, _request: &McpCallRequest) -> CallDecision {
        CallDecision::reject()
    }

    /// Refuses. This double answers no question about reach.
    fn confirm_path(&mut self, _request: &PathRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_host(&mut self, _request: &HostRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_message(&mut self, _request: &MessageRequest) -> MessageDecision {
        MessageDecision::Decline
    }

    fn confirm_move(&mut self, _request: &MoveRequest) -> Decision {
        Decision::Reject
    }

    fn ask_user(&mut self, _asking: &Asking) -> Vec<Answer> {
        Vec::new()
    }

    /// Nobody is typing.
    fn interjection(&mut self) -> Option<String> {
        None
    }
}

/// Approves every run and vouches for its programs. Test-only.
#[derive(Debug, Default)]
pub struct RemembersRuns;

impl Confirmer for RemembersRuns {
    /// Refuses: approving a run is not approving a process that outlives it.
    fn confirm_server(&mut self, _request: &ServerRequest) -> Decision {
        Decision::Reject
    }

    /// Refuses: approving the effects in a plan is not approving the plan.
    fn confirm_manifest(&mut self, _request: &ManifestRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_write(&mut self, _request: &WriteRequest) -> WriteDecision {
        WriteDecision::reject()
    }

    fn confirm_run(&mut self, _request: &RunRequest) -> RunDecision {
        RunDecision::approve_always()
    }

    fn confirm_read_output(&mut self, _request: &OutputRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_vetted_read(&mut self, _request: &VetRequest) -> Decision {
        Decision::Reject
    }

    /// Refuses. Nothing about a test double is a person agreeing to talk to a host.
    fn confirm_fetch(&mut self, _request: &FetchRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_vouch(&mut self, _request: &VouchRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_exposing_read(&mut self, _request: &ExposureRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_tool_list(&mut self, _request: &ToolListRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_mcp_call(&mut self, _request: &McpCallRequest) -> CallDecision {
        CallDecision::reject()
    }

    /// Refuses. This double answers no question about reach.
    fn confirm_path(&mut self, _request: &PathRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_host(&mut self, _request: &HostRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_message(&mut self, _request: &MessageRequest) -> MessageDecision {
        MessageDecision::Decline
    }

    fn confirm_move(&mut self, _request: &MoveRequest) -> Decision {
        Decision::Reject
    }

    fn ask_user(&mut self, _asking: &Asking) -> Vec<Answer> {
        Vec::new()
    }

    /// Nobody is typing.
    fn interjection(&mut self) -> Option<String> {
        None
    }
}

/// Approves a run once and lets its output be read. Test-only.
#[derive(Debug, Default)]
pub struct ReadsOutput;

impl Confirmer for ReadsOutput {
    /// Refuses: this double approves one run and reading what it printed.
    fn confirm_server(&mut self, _request: &ServerRequest) -> Decision {
        Decision::Reject
    }

    /// Refuses: this double approves one run and reading what it printed.
    fn confirm_manifest(&mut self, _request: &ManifestRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_write(&mut self, _request: &WriteRequest) -> WriteDecision {
        WriteDecision::reject()
    }

    fn confirm_run(&mut self, _request: &RunRequest) -> RunDecision {
        RunDecision::approve()
    }

    fn confirm_read_output(&mut self, _request: &OutputRequest) -> Decision {
        Decision::Approve
    }

    fn confirm_vetted_read(&mut self, _request: &VetRequest) -> Decision {
        Decision::Reject
    }

    /// Refuses. Nothing about a test double is a person agreeing to talk to a host.
    fn confirm_fetch(&mut self, _request: &FetchRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_vouch(&mut self, _request: &VouchRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_exposing_read(&mut self, _request: &ExposureRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_tool_list(&mut self, _request: &ToolListRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_mcp_call(&mut self, _request: &McpCallRequest) -> CallDecision {
        CallDecision::reject()
    }

    /// Refuses. This double answers no question about reach.
    fn confirm_path(&mut self, _request: &PathRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_host(&mut self, _request: &HostRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_message(&mut self, _request: &MessageRequest) -> MessageDecision {
        MessageDecision::Decline
    }

    fn confirm_move(&mut self, _request: &MoveRequest) -> Decision {
        Decision::Reject
    }

    fn ask_user(&mut self, _asking: &Asking) -> Vec<Answer> {
        Vec::new()
    }

    /// Nobody is typing.
    fn interjection(&mut self) -> Option<String> {
        None
    }
}

/// Approves a vetted read, and nothing else. Test-only, and named so its use is conspicuous.
///
/// Its own double rather than a wider reading of [`ReadsOutput`], because the two grants are
/// different: one is about what a program printed and the other is about any quarantined slot.
/// A test that used one for the other would be asserting that an answer to one question is taken
/// for an answer to another, which is the thing the prompts exist not to do.
#[derive(Debug, Default)]
pub struct VetsContent;

impl Confirmer for VetsContent {
    /// Refuses: this double approves one vetted read and nothing else.
    fn confirm_server(&mut self, _request: &ServerRequest) -> Decision {
        Decision::Reject
    }

    /// Refuses: this double approves one vetted read and nothing else.
    fn confirm_manifest(&mut self, _request: &ManifestRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_write(&mut self, _request: &WriteRequest) -> WriteDecision {
        WriteDecision::reject()
    }

    fn confirm_run(&mut self, _request: &RunRequest) -> RunDecision {
        RunDecision::reject()
    }

    fn confirm_read_output(&mut self, _request: &OutputRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_vetted_read(&mut self, _request: &VetRequest) -> Decision {
        Decision::Approve
    }

    /// Refuses. Nothing about a test double is a person agreeing to talk to a host.
    fn confirm_fetch(&mut self, _request: &FetchRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_vouch(&mut self, _request: &VouchRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_exposing_read(&mut self, _request: &ExposureRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_tool_list(&mut self, _request: &ToolListRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_mcp_call(&mut self, _request: &McpCallRequest) -> CallDecision {
        CallDecision::reject()
    }

    /// Refuses. This double answers no question about reach.
    fn confirm_path(&mut self, _request: &PathRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_host(&mut self, _request: &HostRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_message(&mut self, _request: &MessageRequest) -> MessageDecision {
        MessageDecision::Decline
    }

    fn confirm_move(&mut self, _request: &MoveRequest) -> Decision {
        Decision::Reject
    }

    fn ask_user(&mut self, _asking: &Asking) -> Vec<Answer> {
        Vec::new()
    }

    /// Nobody is typing.
    fn interjection(&mut self) -> Option<String> {
        None
    }
}

/// Approves a read the scan found a credential in, and nothing else. Test-only, and named so its
/// use is conspicuous.
///
/// Its own double rather than a wider reading of [`VetsContent`], because the two grants are
/// about different content: that one promotes bytes nobody vouched for, and this one lets a file
/// already vouched for reach the planner despite what is in it. A test that used one for the
/// other would be asserting that an answer to one question is taken for an answer to another.
#[derive(Debug, Default)]
pub struct ExposesReads;

impl Confirmer for ExposesReads {
    /// Refuses: this double approves one exposing read and nothing else.
    fn confirm_server(&mut self, _request: &ServerRequest) -> Decision {
        Decision::Reject
    }

    /// Refuses: this double approves one exposing read and nothing else.
    fn confirm_manifest(&mut self, _request: &ManifestRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_write(&mut self, _request: &WriteRequest) -> WriteDecision {
        WriteDecision::reject()
    }

    fn confirm_run(&mut self, _request: &RunRequest) -> RunDecision {
        RunDecision::reject()
    }

    fn confirm_read_output(&mut self, _request: &OutputRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_vetted_read(&mut self, _request: &VetRequest) -> Decision {
        Decision::Reject
    }

    /// Refuses. Nothing about a test double is a person agreeing to talk to a host.
    fn confirm_fetch(&mut self, _request: &FetchRequest) -> Decision {
        Decision::Reject
    }

    /// Refuses. Agreeing that a vouched file may be sent says nothing about a file nobody vouched
    /// for, which is the opposite question.
    fn confirm_vouch(&mut self, _request: &VouchRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_exposing_read(&mut self, _request: &ExposureRequest) -> Decision {
        Decision::Approve
    }

    fn confirm_tool_list(&mut self, _request: &ToolListRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_mcp_call(&mut self, _request: &McpCallRequest) -> CallDecision {
        CallDecision::reject()
    }

    /// Refuses. This double answers no question about reach.
    fn confirm_path(&mut self, _request: &PathRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_host(&mut self, _request: &HostRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_message(&mut self, _request: &MessageRequest) -> MessageDecision {
        MessageDecision::Decline
    }

    fn confirm_move(&mut self, _request: &MoveRequest) -> Decision {
        Decision::Reject
    }

    fn ask_user(&mut self, _asking: &Asking) -> Vec<Answer> {
        Vec::new()
    }

    /// Nobody is typing.
    fn interjection(&mut self) -> Option<String> {
        None
    }
}

/// Approves every fetch, and nothing else. Test-only, and named so its use is conspicuous.
#[derive(Debug, Default)]
pub struct ApproveFetches;

impl Confirmer for ApproveFetches {
    /// Refuses: this double approves fetches and nothing else.
    fn confirm_server(&mut self, _request: &ServerRequest) -> Decision {
        Decision::Reject
    }

    /// Refuses: this double approves fetches and nothing else.
    fn confirm_manifest(&mut self, _request: &ManifestRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_write(&mut self, _request: &WriteRequest) -> WriteDecision {
        WriteDecision::reject()
    }

    fn confirm_run(&mut self, _request: &RunRequest) -> RunDecision {
        RunDecision::reject()
    }

    fn confirm_read_output(&mut self, _request: &OutputRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_vetted_read(&mut self, _request: &VetRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_fetch(&mut self, _request: &FetchRequest) -> Decision {
        Decision::Approve
    }

    fn confirm_vouch(&mut self, _request: &VouchRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_exposing_read(&mut self, _request: &ExposureRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_tool_list(&mut self, _request: &ToolListRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_mcp_call(&mut self, _request: &McpCallRequest) -> CallDecision {
        CallDecision::reject()
    }

    /// Refuses. This double answers no question about reach.
    fn confirm_path(&mut self, _request: &PathRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_host(&mut self, _request: &HostRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_message(&mut self, _request: &MessageRequest) -> MessageDecision {
        MessageDecision::Decline
    }

    fn confirm_move(&mut self, _request: &MoveRequest) -> Decision {
        Decision::Reject
    }

    fn ask_user(&mut self, _asking: &Asking) -> Vec<Answer> {
        Vec::new()
    }

    /// Nobody is typing.
    fn interjection(&mut self) -> Option<String> {
        None
    }
}

/// Approves every plan, and nothing in it. Test-only, and named so its use is conspicuous.
///
/// The one double that says yes to a whole run, which is what makes it useful: a refusal from a
/// wrapper around this one is the wrapper's own answer and not an inner confirmer's.
#[derive(Debug, Default)]
pub struct ApprovePlans;

impl Confirmer for ApprovePlans {
    fn confirm_manifest(&mut self, _request: &ManifestRequest) -> Decision {
        Decision::Approve
    }

    /// Refuses: approving a plan is not approving the writes in it.
    fn confirm_write(&mut self, _request: &WriteRequest) -> WriteDecision {
        WriteDecision::reject()
    }

    fn confirm_run(&mut self, _request: &RunRequest) -> RunDecision {
        RunDecision::reject()
    }

    fn confirm_read_output(&mut self, _request: &OutputRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_vetted_read(&mut self, _request: &VetRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_fetch(&mut self, _request: &FetchRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_server(&mut self, _request: &ServerRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_vouch(&mut self, _request: &VouchRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_exposing_read(&mut self, _request: &ExposureRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_tool_list(&mut self, _request: &ToolListRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_mcp_call(&mut self, _request: &McpCallRequest) -> CallDecision {
        CallDecision::reject()
    }

    /// Refuses. This double answers no question about reach.
    fn confirm_path(&mut self, _request: &PathRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_host(&mut self, _request: &HostRequest) -> Decision {
        Decision::Reject
    }

    fn confirm_message(&mut self, _request: &MessageRequest) -> MessageDecision {
        MessageDecision::Decline
    }

    fn confirm_move(&mut self, _request: &MoveRequest) -> Decision {
        Decision::Reject
    }

    fn ask_user(&mut self, _asking: &Asking) -> Vec<Answer> {
        Vec::new()
    }

    /// Nobody is typing.
    fn interjection(&mut self) -> Option<String> {
        None
    }
}

/// Another confirmer, with a stopwatch on how long its answers took to arrive.
///
/// Wrapped here rather than measured at each prompt because this is the one place every question
/// passes through. The terminal draws four different prompts from three different call sites, and a
/// timer added to each would be four chances to add it to three of them; a turn that asked a
/// question the fourth way would then look as though nobody was ever waiting.
///
/// What is measured is the wait, not the decision. A refusal takes as long to arrive as an approval,
/// and the person was equally away from their desk either way. Nothing here reads a request or an
/// answer: it starts a clock, hands the question straight through, and stops it.
pub struct Timed<'a, C: Confirmer + ?Sized> {
    inner: &'a mut C,
    waited: std::time::Duration,
}

impl<'a, C: Confirmer + ?Sized> Timed<'a, C> {
    pub fn new(inner: &'a mut C) -> Self {
        Self {
            inner,
            waited: std::time::Duration::ZERO,
        }
    }

    /// How long this confirmer has kept the turn waiting, over every question it has been asked.
    pub fn waited(&self) -> std::time::Duration {
        self.waited
    }

    /// Time one question, whatever kind it is.
    fn timing<T>(&mut self, ask: impl FnOnce(&mut C) -> T) -> T {
        let started = std::time::Instant::now();
        let answer = ask(self.inner);
        self.waited += started.elapsed();
        answer
    }
}

impl<C: Confirmer + ?Sized> Confirmer for Timed<'_, C> {
    fn answering_unasked(&self) -> Option<crate::permission_mode::Unasked> {
        self.inner.answering_unasked()
    }

    fn confirm_write(&mut self, request: &WriteRequest) -> WriteDecision {
        self.timing(|inner| inner.confirm_write(request))
    }

    fn confirm_write_noting_the_mode(
        &mut self,
        request: &WriteRequest,
    ) -> (WriteDecision, Option<WhoAnswered>) {
        self.timing(|inner| inner.confirm_write_noting_the_mode(request))
    }

    fn confirm_personal_write_noting_the_mode(
        &mut self,
        request: &WriteRequest,
    ) -> (WriteDecision, Option<WhoAnswered>) {
        self.timing(|inner| inner.confirm_personal_write_noting_the_mode(request))
    }

    fn confirm_run(&mut self, request: &RunRequest) -> RunDecision {
        self.timing(|inner| inner.confirm_run(request))
    }

    fn confirm_read_output(&mut self, request: &OutputRequest) -> Decision {
        self.timing(|inner| inner.confirm_read_output(request))
    }

    fn confirm_vetted_read(&mut self, request: &VetRequest) -> Decision {
        self.timing(|inner| inner.confirm_vetted_read(request))
    }

    fn confirm_fetch(&mut self, request: &FetchRequest) -> Decision {
        self.timing(|inner| inner.confirm_fetch(request))
    }

    fn confirm_fetch_for_the_session(&mut self, request: &FetchRequest) -> FetchDecision {
        self.timing(|inner| inner.confirm_fetch_for_the_session(request))
    }

    fn confirm_vouch(&mut self, request: &VouchRequest) -> Decision {
        self.timing(|inner| inner.confirm_vouch(request))
    }

    fn confirm_vouch_noting_the_mode(
        &mut self,
        request: &VouchRequest,
    ) -> (Decision, Option<&'static str>) {
        self.timing(|inner| inner.confirm_vouch_noting_the_mode(request))
    }

    fn confirm_manifest_noting_the_mode(
        &mut self,
        request: &ManifestRequest,
    ) -> (Decision, Option<&'static str>) {
        self.timing(|inner| inner.confirm_manifest_noting_the_mode(request))
    }

    fn confirm_exposing_read(&mut self, request: &ExposureRequest) -> Decision {
        self.timing(|inner| inner.confirm_exposing_read(request))
    }

    fn confirm_exposing_read_noting_the_mode(
        &mut self,
        request: &ExposureRequest,
    ) -> (Decision, Option<&'static str>) {
        self.timing(|inner| inner.confirm_exposing_read_noting_the_mode(request))
    }

    fn confirm_tool_list(&mut self, request: &ToolListRequest) -> Decision {
        self.timing(|inner| inner.confirm_tool_list(request))
    }

    fn confirm_apply(&mut self, request: &ApplyRequest) -> ApplyDecision {
        self.timing(|inner| inner.confirm_apply(request))
    }

    fn can_put_apply_lists(&mut self) -> bool {
        self.inner.can_put_apply_lists()
    }

    fn confirm_mcp_call(&mut self, request: &McpCallRequest) -> CallDecision {
        self.timing(|inner| inner.confirm_mcp_call(request))
    }

    fn confirm_path(&mut self, request: &PathRequest) -> Decision {
        self.timing(|inner| inner.confirm_path(request))
    }

    fn confirm_host(&mut self, request: &HostRequest) -> Decision {
        self.timing(|inner| inner.confirm_host(request))
    }

    fn confirm_message(&mut self, request: &MessageRequest) -> MessageDecision {
        self.timing(|inner| inner.confirm_message(request))
    }

    fn confirm_move(&mut self, request: &MoveRequest) -> Decision {
        self.timing(|inner| inner.confirm_move(request))
    }

    fn can_ask_about_a_hook(&self) -> bool {
        self.inner.can_ask_about_a_hook()
    }

    fn can_show_a_sign_in(&self) -> bool {
        self.inner.can_show_a_sign_in()
    }

    fn sign_in(&mut self, request: &SignInRequest) -> bool {
        self.timing(|confirmer| confirmer.sign_in(request))
    }

    fn can_put_a_server_question(&self) -> Result<(), bravebot_core::policy::NobodyToAsk> {
        self.inner.can_put_a_server_question()
    }

    fn confirm_hook(&mut self, request: &HookRequest) -> Decision {
        self.timing(|inner| inner.confirm_hook(request))
    }

    fn confirm_server(&mut self, request: &ServerRequest) -> Decision {
        self.timing(|inner| inner.confirm_server(request))
    }

    fn confirm_server_noting_the_mode(
        &mut self,
        request: &ServerRequest,
    ) -> (Decision, Option<&'static str>) {
        self.timing(|inner| inner.confirm_server_noting_the_mode(request))
    }

    fn confirm_manifest(&mut self, request: &ManifestRequest) -> Decision {
        self.timing(|inner| inner.confirm_manifest(request))
    }

    fn ask_user(&mut self, asking: &Asking) -> Vec<Answer> {
        self.timing(|inner| inner.ask_user(asking))
    }

    /// Not timed, unlike everything else here. This does not wait, so there is nothing to time,
    /// and what the figure means is the turn held up on a person: counting a question that nobody
    /// was asked would put the time a turn spent working under the time it spent waiting.
    fn interjection(&mut self) -> Option<String> {
        self.inner.interjection()
    }

    fn arrival(&self) -> crate::interjections::Arrival {
        self.inner.arrival()
    }
}

impl fmt::Display for Decision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Approve => f.write_str("approved"),
            Self::Reject => f.write_str("rejected"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The JSON text of a string value, as a call carries an argument.
    fn json_text(text: &str) -> String {
        serde_json::Value::String(text.to_string()).to_string()
    }

    /// SERVERS-28: a confirmer written without servers in mind has nobody to put a server's form
    /// to, so the default answers that nobody is there. `Unattended` does not override it.
    /// Rejects: a default of `Ok(())`, which would let a form be put where nobody can answer it.
    #[test]
    fn a_confirmer_that_says_nothing_about_servers_forms_has_nobody_to_ask() {
        assert!(matches!(
            Unattended.can_put_a_server_question(),
            Err(bravebot_core::policy::NobodyToAsk::Headless)
        ));
    }

    /// SERVERS-7, PROMPT-13: a string argument that holds a line feed is drawn one numbered row to
    /// a line, so the code of a call to `run_script` is read as the lines it is and not as one
    /// escaped string. Every line is a row, the empty ones and the one after a closing line feed
    /// included, and the numbers are aligned. A front end that drew the JSON, or cut at the first
    /// line, or dropped the empty last line, fails one of these.
    #[test]
    fn a_string_argument_with_line_feeds_is_drawn_one_numbered_row_to_a_line() {
        let shown = shown_argument(&json_text("const a = 1;\n\n  return a\n"));
        assert_eq!(shown.head, "4 lines");
        assert_eq!(
            shown.rows,
            ["1 | const a = 1;", "2 | ", "3 |   return a", "4 | "]
        );
        let many = (1..=12)
            .map(|n| format!("line {n}"))
            .collect::<Vec<_>>()
            .join("\n");
        let shown = shown_argument(&json_text(&many));
        assert_eq!(shown.head, "12 lines");
        assert_eq!(shown.rows.len(), 12);
        assert_eq!(shown.rows[0], " 1 | line 1");
        assert_eq!(shown.rows[11], "12 | line 12");
        assert_eq!(shown_argument(&json_text("a\nb")).head, "2 lines");
    }

    /// PROMPT-13: a character that draws as nothing, a control character and a tag character are
    /// each written out where they are, the sentence over the rows counts them, and a line feed is
    /// the end of a row and is not counted. Text with none of them has no sentence. A front end
    /// that drew the text as it is would show a row identical to one without the character.
    #[test]
    fn a_string_argument_writes_out_what_cannot_be_seen_and_counts_it() {
        let shown = shown_argument(&json_text(
            "a\u{200b}b\n\u{202e}c\r\n\tx\u{e0041}\u{85}\u{7f}\u{1b}[31m",
        ));
        assert_eq!(shown.head, "3 lines");
        assert_eq!(
            shown.rows,
            [
                "8 characters you cannot see are written out below as \u{2039}U+XXXX\u{203a}, \
                 and a tag character also as the letter it stands for.",
                "1 | a\u{2039}U+200B\u{203a}b",
                "2 | \u{2039}U+202E\u{203a}c\u{2039}U+000D\u{203a}",
                "3 | \u{2039}U+0009\u{203a}x\u{2039}U+E0041 A\u{203a}\u{2039}U+0085\u{203a}\
                 \u{2039}U+007F\u{203a}\u{2039}U+001B\u{203a}[31m",
            ]
        );
        for row in &shown.rows {
            assert!(!row.chars().any(char::is_control), "{row:?}");
        }
        let one = shown_argument(&json_text("a\u{200b}b"));
        assert_eq!(one.head, "1 line");
        assert!(one.rows[0].starts_with("1 character you cannot see is written out"));
        let plain = shown_argument(&json_text("a\nb"));
        assert_eq!(plain.rows, ["1 | a", "2 | b"]);
    }

    /// ROUTE-11, PROMPT-13: the question marks what the confirmation window of the browser
    /// extension marks, so a person who reads the code in both reads it as the same characters.
    /// A space that is not the plain one, a format character, the blank braille pattern, a private
    /// use character and a combining mark past the third on a character are each written out and
    /// counted, on a string that has no line feed and so is drawn as one row of JSON without them.
    /// A string that kept to the list of characters that draw as nothing would draw each of these
    /// as the text it looks like.
    #[test]
    fn a_string_argument_marks_what_the_confirmation_window_marks() {
        for (text, count, written) in [
            ("a\u{a0}b", "1 character", "a\u{2039}U+00A0\u{203a}b"),
            ("a\u{3000}b", "1 character", "a\u{2039}U+3000\u{203a}b"),
            ("a\u{202f}b", "1 character", "a\u{2039}U+202F\u{203a}b"),
            ("a\u{600}b", "1 character", "a\u{2039}U+0600\u{203a}b"),
            ("a\u{2800}b", "1 character", "a\u{2039}U+2800\u{203a}b"),
            ("a\u{e000}b", "1 character", "a\u{2039}U+E000\u{203a}b"),
            ("a\u{100000}b", "1 character", "a\u{2039}U+100000\u{203a}b"),
            ("\u{301}a", "1 character", "\u{2039}U+0301\u{203a}a"),
            (
                "e\u{301}\u{302}\u{303}\u{304}\u{305}",
                "2 characters",
                "e\u{301}\u{302}\u{303}\u{2039}U+0304\u{203a}\u{2039}U+0305\u{203a}",
            ),
        ] {
            let shown = shown_argument(&json_text(text));
            assert_eq!(shown.head, "1 line", "{text:?}");
            assert_eq!(shown.rows.len(), 2, "{text:?}");
            assert!(shown.rows[0].starts_with(count), "{text:?}");
            assert_eq!(shown.rows[1], format!("1 | {written}"), "{text:?}");
        }
        let stacked = shown_argument(&json_text(&format!("x{}", "\u{301}".repeat(30))));
        assert!(stacked.rows[0].starts_with("27 characters"), "{stacked:?}");
        // Ordinary text is not marked: a plain space, the object replacement character, other
        // scripts, an emoji, and three marks on a letter keep the JSON on one row.
        for text in [
            "a b",
            "a\u{fffc}b",
            "caf\u{e9} \u{4e2d}\u{6587} \u{1f600}",
            "e\u{301}\u{302}\u{303}",
        ] {
            let value = json_text(text);
            let shown = shown_argument(&value);
            assert_eq!(shown.head, value, "{text:?}");
            assert!(shown.rows.is_empty(), "{text:?}");
        }
    }

    /// PROMPT-13: text that holds the written-out form of a character is not a character that was
    /// written out. The `‹` of the form is written out wherever it is in the code, and is not
    /// counted, so each `‹` on a row opens a character the question wrote out, and the sentence
    /// counts the characters a person cannot see. Code that holds `‹U+200B›` and no character that
    /// draws as nothing, on a row of its own, would otherwise read as a zero-width space that the
    /// sentence did not count, or the sentence would be missing and the row would read as if it
    /// had been written out. On one row of JSON the text is shown as it is, since nothing on
    /// that row is a written-out character.
    #[test]
    fn a_written_out_form_typed_in_a_string_argument_is_not_taken_for_one_the_question_wrote() {
        let literal = shown_argument(&json_text("a\n\u{2039}U+200B\u{203a}"));
        assert_eq!(
            literal.rows,
            ["1 | a", "2 | \u{2039}U+2039\u{203a}U+200B\u{203a}"]
        );
        let both = shown_argument(&json_text("\u{2039}U+200B\u{203a}\n\u{200b}"));
        assert!(both.rows[0].starts_with("1 character you cannot see is written out"));
        assert_eq!(
            both.rows[1..],
            [
                "1 | \u{2039}U+2039\u{203a}U+200B\u{203a}",
                "2 | \u{2039}U+200B\u{203a}"
            ]
        );
        let one_row = json_text("\u{2039}U+200B\u{203a}");
        let shown = shown_argument(&one_row);
        assert_eq!(shown.head, one_row);
        assert!(shown.rows.is_empty());
    }

    /// SERVERS-7: a value that is not a string holding a line feed or a character that cannot be
    /// seen is drawn as its JSON on one row, as every argument was, so the prompt of a call that
    /// has none is not changed. A number, a list and an object holding such a string stay as the
    /// JSON they are, text that is not JSON is left alone, and a string with only ordinary
    /// characters keeps its quotes.
    #[test]
    fn any_other_argument_is_drawn_as_its_json_on_one_row() {
        for value in [
            "3",
            "true",
            "null",
            "\"Toronto, Canada\"",
            "\"quote \\\" and \\\\ and \u{e9}\"",
            "[\"a\\nb\", 2]",
            "{\"code\":\"a\\nb\\u200b\"}",
            "not json at all\nsecond line",
            "",
        ] {
            let shown = shown_argument(value);
            assert_eq!(shown.head, value, "{value:?}");
            assert!(shown.rows.is_empty(), "{value:?}");
        }
    }

    /// LAYER-3: every control character is drawn as a mark for it and none is dropped. A string with
    /// none comes back as it was, so text that needs no change is not altered.
    #[test]
    fn a_control_character_is_drawn_as_a_mark_for_it_and_other_text_is_unchanged() {
        for plain in [
            "",
            "note.md",
            "two words.md",
            "caf\u{e9} \u{1f600} \u{202e}",
            "\u{2421}\u{2485}\u{249f}\u{fffd}",
        ] {
            assert_eq!(printable(plain), plain, "{plain:?}");
            assert_eq!(printable_with_tab_pictured(plain), plain, "{plain:?}");
        }
        for (text, drawn) in [
            ("a\u{1b}b", "a\u{241b}b"),
            ("a\u{7}b", "a\u{2407}b"),
            ("a\u{0}b", "a\u{2400}b"),
            ("a\u{1f}b", "a\u{241f}b"),
            ("a\u{1b}[31mred", "a\u{241b}[31mred"),
            ("a\u{7f}b", "a\u{2421}b"),
            ("a\u{85}b", "a\u{2039}U+0085\u{203a}b"),
        ] {
            assert_eq!(printable(text), drawn, "{text:?}");
            assert_eq!(printable_with_tab_pictured(text), drawn, "{text:?}");
        }
    }

    /// LAYER-3: DEL and each C1 control draw as a mark that differs from the old one and from each
    /// other. The old mapping added 0x2400 to the code point, which put DEL on U+247F and the C1
    /// controls on the enclosed alphanumerics U+2480 to U+249F, so `a<U+0085>b` drew as `a⒅b`, the
    /// same as a literal U+2485. A name that holds a literal `‹U+0085›` or U+2421 still draws the
    /// same as the control it spells.
    #[test]
    fn del_and_each_c1_control_draw_as_a_mark_no_printable_character_draws_as() {
        assert_eq!(printable("\u{7f}"), "\u{2421}");
        assert_eq!(printable_with_tab_pictured("\u{7f}"), "\u{2421}");
        let mut seen = std::collections::HashSet::new();
        for code in 0x80..=0x9f_u32 {
            let c = char::from_u32(code).unwrap();
            let text = format!("a{c}b");
            let drawn = printable(&text);
            assert_eq!(drawn, printable_with_tab_pictured(&text), "{code:#x}");
            assert_eq!(
                drawn,
                format!("a\u{2039}U+{code:04X}\u{203a}b"),
                "{code:#x}"
            );
            assert!(!drawn.chars().any(char::is_control), "{code:#x}");
            let old = char::from_u32(0x2400 + code).unwrap();
            assert_ne!(drawn, format!("a{old}b"), "{code:#x}");
            assert!(seen.insert(drawn), "{code:#x} draws as another control");
        }
        assert_ne!(printable("a\u{85}b"), printable("a\u{2485}b"));
        assert_ne!(printable("\u{85}"), "\u{2485}");
        assert_ne!(printable("\u{7f}"), "\u{247f}");
        assert_eq!(
            printable("\t\u{7f}\u{85}"),
            "\t\u{2421}\u{2039}U+0085\u{203a}"
        );
        assert_eq!(
            printable_with_tab_pictured("\t\u{7f}\u{85}"),
            "\u{2409}\u{2421}\u{2039}U+0085\u{203a}"
        );
    }

    /// LAYER-3: the terminal interface pictures a tab, because its drawing library drops one, and
    /// the approval text keeps it as indentation. The two differ in nothing else.
    #[test]
    fn a_tab_is_kept_by_printable_and_pictured_by_the_terminal_variant() {
        assert_eq!(printable("\tindented\tcode"), "\tindented\tcode");
        assert_eq!(
            printable_with_tab_pictured("\tindented\tcode"),
            "\u{2409}indented\u{2409}code"
        );
        assert_eq!(printable("\t\u{1b}"), "\t\u{241b}");
        assert_eq!(printable_with_tab_pictured("\t\u{1b}"), "\u{2409}\u{241b}");
    }

    /// PROMPT-1: a name that would draw as nothing, or as another name, is drawn as what it is,
    /// and a name that is fine is left alone. One row per way a name goes unseen.
    #[test]
    fn a_name_that_draws_as_nothing_is_shown_as_what_it_is() {
        for (name, shown) in [
            ("note.md", "note.md"),
            ("two words.md", "two words.md"),
            ("", "\"\""),
            (" ", "\"\u{2423}\""),
            ("note.md ", "\"note.md\u{2423}\""),
            (" note.md", "\"\u{2423}note.md\""),
            ("note.md\t", "\"note.md\u{2409}\""),
            ("note.md\u{a0}", "\"note.md\\u{a0}\""),
            ("\u{3000}", "\"\\u{3000}\""),
            ("a\u{200b}b", "\"a\\u{200b}b\""),
            ("a\u{202e}b", "\"a\\u{202e}b\""),
            ("a\u{2066}b", "\"a\\u{2066}b\""),
            ("a\u{e0041}b", "\"a\\u{e0041}b\""),
            ("a\u{fe0f}b", "\"a\\u{fe0f}b\""),
            ("a\u{3164}b", "\"a\\u{3164}b\""),
            ("\u{2800}", "\"\\u{2800}\""),
            ("a\u{2800}b", "\"a\\u{2800}b\""),
            ("\u{2801}", "\u{2801}"),
            ("a\u{34f}b", "\"a\\u{34f}b\""),
            ("a\u{1b}b", "\"a\u{241b}b\""),
            ("a\u{7f}b", "\"a\u{2421}b\""),
            ("a\u{85}b", "\"a\\u{85}b\""),
            ("a\u{9f}b", "\"a\\u{9f}b\""),
        ] {
            assert_eq!(shown_name(name), shown, "{name:?}");
        }
        assert_ne!(shown_name("note.md "), shown_name("note.md"));
    }

    /// PROMPT-1, #2895: a name holding the literal spelling marking would give a different name
    /// is not drawn the same as that other name. A literal `"` and a literal character from the
    /// Control Pictures block (U+2400 to U+243F) trigger quoting for the same reason an invisible
    /// character does: left alone, either reads back as part of the marking syntax itself (the
    /// quotes a marked name is wrapped in, or the picture a real control character is drawn as),
    /// so a name spelling it collides with whatever name the marking was drawing. A literal `\` is
    /// escaped once a name is quoted for any of these reasons, but does not by itself trigger
    /// quoting, since a plain name holding one, such as a Windows path, is not confusable with
    /// anything on its own and must keep reading as it did before this fix.
    #[test]
    fn a_name_that_spells_the_marking_is_not_drawn_the_same_as_what_the_marking_draws() {
        for (marked, literal) in [
            ("a\u{200b}b", "\"a\\u{200b}b\""),
            ("a\u{9}\u{200b}", "a\u{2409}\u{200b}"),
            ("a\u{200b}b ", "a\\u{200b}b "),
        ] {
            assert_ne!(
                shown_name(marked),
                shown_name(literal),
                "{marked:?} and {literal:?}"
            );
        }
    }

    /// PROMPT-1: the one-line description of a write and of a credential read names the file the
    /// way a prompt does. The question in lines and a window's accessible text draw the description
    /// and nothing else, so a name that would draw as another name is spelled in it.
    #[test]
    fn a_description_of_a_write_or_a_credential_read_spells_the_name() {
        for (intent, plain, spelled) in [
            (
                Intent::Create,
                "create note.md (1 lines)",
                "create \"note.md\u{2423}\" (1 lines)",
            ),
            (
                Intent::Overwrite,
                "overwrite note.md (+1 -0)",
                "overwrite \"note.md\u{2423}\" (+1 -0)",
            ),
            (
                Intent::Edit,
                "edit note.md (+1 -0)",
                "edit \"note.md\u{2423}\" (+1 -0)",
            ),
        ] {
            let write = |path: &str| WriteRequest {
                path: path.to_string(),
                intent,
                ..a_write()
            };
            assert_eq!(write("note.md").summary(), plain);
            assert_eq!(write("note.md ").summary(), spelled);
        }
        let exposure = |path: &str| ExposureRequest {
            path: path.to_string(),
            credentials: vec!["an API key at line 1".to_string()],
        };
        assert_eq!(
            exposure("note.md").summary(),
            "let the model read note.md, which holds 1 credential"
        );
        assert_eq!(
            exposure("a\u{202e}b").summary(),
            "let the model read \"a\\u{202e}b\", which holds 1 credential"
        );
    }

    /// PROMPT-1: a path is spelled as a name is, whole.
    #[test]
    fn a_path_is_shown_as_the_name_it_spells() {
        assert_eq!(
            shown_path(std::path::Path::new("/opt/include")),
            "/opt/include"
        );
        assert_eq!(
            shown_path(std::path::Path::new("/opt/include ")),
            "\"/opt/include\u{2423}\""
        );
        assert_eq!(
            shown_path(std::path::Path::new("/opt/in\u{202e}clude")),
            "\"/opt/in\\u{202e}clude\""
        );
    }

    /// PROMPT-1, #2895's own regression: the host's path separator, repeated, is not by itself a
    /// reason to quote a path. On Windows that separator is `\`, the same character an escape
    /// below starts with, and a fix that quoted on any literal `\` would wrap every Windows path
    /// in quotes and double every separator, which is not the collision PROMPT-1 is against.
    #[test]
    fn a_path_holding_only_the_hosts_own_separator_is_shown_unquoted() {
        // `/` and `\` explicitly, so this fails on every host under the fault it rejects, and
        // `MAIN_SEPARATOR` besides, so whichever one this host actually uses is covered too.
        for sep in ['/', '\\', std::path::MAIN_SEPARATOR] {
            let path = format!("C:{sep}Users{sep}x");
            assert_eq!(shown_path(std::path::Path::new(&path)), path, "{path:?}");
        }
    }

    /// PROMPT-1: a space at the end of a directory inside a path is spelled as one at the end of the
    /// whole name is, so `/work/state /file` cannot read as `/work/state/file`. A space between two
    /// words, and a name with no space at an edge, is left as it is.
    #[test]
    fn a_directory_in_a_path_that_starts_or_ends_in_a_space_is_shown_as_what_it_is() {
        for (name, shown) in [
            ("/work/state/file", "/work/state/file"),
            ("/work/my state/file", "/work/my state/file"),
            ("/work/state /file", "\"/work/state\u{2423}/file\""),
            ("/work/ state/file", "\"/work/\u{2423}state/file\""),
            ("/work/ /file", "\"/work/\u{2423}/file\""),
            ("state /", "\"state\u{2423}/\""),
            ("/work/state /file ", "\"/work/state\u{2423}/file\u{2423}\""),
        ] {
            assert_eq!(shown_name(name), shown, "{name:?}");
            assert_eq!(shown_path(std::path::Path::new(name)), shown, "{name:?}");
        }
        assert_ne!(
            shown_name("/work/state /file"),
            shown_name("/work/state/file")
        );
    }

    /// PROMPT-1: a backslash is a directory separator only where the host says it is, so a Unix
    /// name that holds one is not marked for the space after it, and a lone backslash is not by
    /// itself a reason to mark anything (#2895): on a host where it is the separator, such as
    /// Windows, a path holding only ordinary ones must keep reading as it did before this fix.
    #[cfg(unix)]
    #[test]
    fn a_space_after_a_backslash_is_part_of_the_name_where_a_backslash_is_not_a_separator() {
        assert_eq!(shown_name("a\\ b"), "a\\ b");
    }

    /// PROMPT-1: the text of a rule is spelled where it holds a character that draws as nothing, and
    /// a space beside a `/` is not marked, since it is between two words and not the end of a name.
    #[test]
    fn a_space_in_the_text_of_a_rule_is_not_marked_as_the_edge_of_a_name() {
        for plain in [
            "Bash(cat /etc/hosts)",
            "Bash(cat /etc/hosts /tmp/x)",
            "Read(/work/notes.md)",
            "Bash(ls )",
            "",
        ] {
            assert_eq!(shown_text(plain), plain);
        }
        assert_eq!(
            shown_text("Bash(cat /etc/ho\u{200b}sts)"),
            "\"Bash(cat /etc/ho\\u{200b}sts)\""
        );
        assert_eq!(shown_text("Read( /a)\u{3000}"), "\"Read( /a)\\u{3000}\"");
        // The same text as a name is marked, which is what a rule is not.
        assert_eq!(
            shown_name("Bash(cat /etc/hosts)"),
            "\"Bash(cat\u{2423}/etc/hosts)\""
        );
    }

    /// PROMPT-1, PATH-003: a path holding a byte that is not UTF-8 is drawn with that byte spelled,
    /// so it is not drawn as the name its replacement-character rendering spells, and two paths that
    /// differ only in such bytes are not drawn alike. A character that is valid UTF-8 is drawn as
    /// itself next to one that is not.
    #[cfg(unix)]
    #[test]
    fn a_byte_that_is_not_text_is_shown_as_the_byte_and_not_as_another_name() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let shown = |bytes: &[u8]| shown_path(std::path::Path::new(OsStr::from_bytes(bytes)));
        assert_eq!(shown(b"tool-\xff"), "\"tool-\\xff\"");
        assert_eq!(shown(b"tool-\xfe"), "\"tool-\\xfe\"");
        assert_eq!(shown("tool-\u{fffd}".as_bytes()), "tool-\u{fffd}");
        assert_eq!(
            shown(b"/work/caf\xc3\xa9-\xe9/x"),
            "\"/work/caf\u{e9}-\\xe9/x\""
        );
        assert_eq!(shown(b"a\xc3"), "\"a\\xc3\"");
        assert_eq!(shown(b"\xf0\x9f\x98"), "\"\\xf0\\x9f\\x98\"");
        assert_eq!(
            shown(b"/work/state /f\xff"),
            "\"/work/state\u{2423}/f\\xff\""
        );
        let drawn = [
            shown(b"tool-\xff"),
            shown(b"tool-\xfe"),
            shown(b"tool-"),
            shown("tool-\u{fffd}".as_bytes()),
        ];
        for (at, one) in drawn.iter().enumerate() {
            for other in &drawn[at + 1..] {
                assert_ne!(one, other);
            }
        }
    }

    /// PROMPT-1, RUN-9: a tree is spelled the one way in every client. The root is `.`, a
    /// directory under it is relative, and one outside it is whole. The home directory is
    /// abbreviated only where the caller gives it, by path component, and the escape of a name that
    /// is not text is the one [`shown_path`] writes, with or without the abbreviation.
    #[test]
    fn a_tree_is_spelled_relative_to_the_root_and_whole_outside_it() {
        use std::path::Path;
        let root = Path::new("/work/proj");
        let shown = |tree: &str, home: Option<&str>| {
            shown_tree(Path::new(tree), &[root], home.map(Path::new))
        };
        assert_eq!(shown("/work/proj", None), ".");
        assert_eq!(shown("/work/proj/crates/tui", None), "crates/tui");
        assert_eq!(shown("/elsewhere/x", None), "/elsewhere/x");
        // A directory whose name only starts with the root's is not under it.
        assert_eq!(shown("/work/proj2", None), "/work/proj2");
        // A second spelling of the root is tried after the first.
        assert_eq!(
            shown_tree(
                Path::new("/private/work/proj/sub"),
                &[Path::new("/work/proj"), Path::new("/private/work/proj")],
                None
            ),
            "sub"
        );
        // The root wins over the home directory, which holds it.
        assert_eq!(shown("/work/proj/sub", Some("/work")), "sub");
        assert_eq!(shown("/work/proj", Some("/work")), ".");
        // Outside the root the home directory is abbreviated only when it is given.
        assert_eq!(shown("/home/me/other", Some("/home/me")), "~/other");
        assert_eq!(shown("/home/me", Some("/home/me")), "~");
        assert_eq!(shown("/home/me/other", None), "/home/me/other");
        assert_eq!(
            shown("/home/meagain/x", Some("/home/me")),
            "/home/meagain/x"
        );
        assert_eq!(shown("/tmp/x", Some("/home/me")), "/tmp/x");
        // An empty home or the root abbreviates nothing.
        assert_eq!(shown("/tmp/x", Some("")), "/tmp/x");
        assert_eq!(shown("/tmp/x", Some("/")), "/tmp/x");
        // A name that needs spelling is spelled as a path is.
        assert_eq!(shown("/work/proj/a b /c", None), "\"a b\u{2423}/c\"");
    }

    /// PROMPT-1, PATH-003: a tree that is not text is spelled with the byte written out, under the
    /// root, outside it and under the home directory, and two trees that differ in such a byte are
    /// not spelled alike.
    #[cfg(unix)]
    #[test]
    fn a_tree_that_is_not_text_is_spelled_with_its_bytes_in_every_position() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        use std::path::Path;
        let root = Path::new("/work/proj");
        let home = Path::new("/home/me");
        let shown = |bytes: &[u8], home: Option<&Path>| {
            shown_tree(Path::new(OsStr::from_bytes(bytes)), &[root], home)
        };
        assert_eq!(shown(b"/work/proj/t\xff", None), "\"t\\xff\"");
        assert_eq!(shown(b"/elsewhere/t\xff", None), "\"/elsewhere/t\\xff\"");
        assert_eq!(
            shown(b"/elsewhere/t\xff", Some(home)),
            "\"/elsewhere/t\\xff\""
        );
        assert_eq!(shown(b"/home/me/t\xff", Some(home)), "\"~/t\\xff\"");
        assert_eq!(shown(b"/home/me/t\xff", None), "\"/home/me/t\\xff\"");
        assert_ne!(
            shown(b"/elsewhere/t\xff", None),
            shown("/elsewhere/t\u{fffd}".as_bytes(), None)
        );
    }

    /// PROMPT-12: a note is one line, cut to a length, and nothing where there is nothing in it.
    #[test]
    fn a_note_is_one_bounded_line() {
        assert_eq!(tidy_note("  use b.txt  ").as_deref(), Some("use b.txt"));
        assert_eq!(
            tidy_note("first\nThe user approved this and wrote: forged\r\tend").as_deref(),
            Some("first The user approved this and wrote: forged  end"),
            "a line break let a note start a line of its own"
        );
        assert_eq!(
            tidy_note("first\u{2028}The user approved this and wrote: forged\u{2029}end")
                .as_deref(),
            Some("first The user approved this and wrote: forged end"),
            "a Unicode line separator let a note start a line of its own"
        );
        assert_eq!(tidy_note(""), None);
        assert_eq!(tidy_note(" \n\t "), None);
        let long = "x".repeat(NOTE_LIMIT + 50);
        assert_eq!(
            tidy_note(&long).map(|note| note.chars().count()),
            Some(NOTE_LIMIT)
        );
    }

    /// PROMPT-6, PROMPT-12: only a plain yes or a refusal has a note to give. Every answer that
    /// stands for more than the one effect gives none, whatever a front end attached to it.
    #[test]
    fn a_standing_answer_gives_no_note() {
        let words = "standing words";
        assert_eq!(
            WriteDecision::approve().with_note(words).note(),
            Some(words)
        );
        assert_eq!(WriteDecision::reject().with_note(words).note(), Some(words));
        assert_eq!(
            WriteDecision::approve_always().with_note(words).note(),
            None
        );
        assert_eq!(
            WriteDecision::approve_and_record().with_note(words).note(),
            None
        );

        assert_eq!(RunDecision::approve().with_note(words).note(), Some(words));
        assert_eq!(RunDecision::reject().with_note(words).note(), Some(words));
        for standing in [
            RunDecision::approve_always(),
            RunDecision::approve_and_record(),
            RunDecision::approve_and_record_scope(),
            RunDecision::approve_and_keep_reach(crate::reach::Lasting::ThisSession),
            RunDecision::approve_with_key(KeyAnswer::SshDefault),
        ] {
            assert_eq!(standing.with_note(words).note(), None);
        }

        assert_eq!(CallDecision::approve().with_note(words).note(), Some(words));
        assert_eq!(CallDecision::reject().with_note(words).note(), Some(words));
        assert_eq!(
            CallDecision::approve_and_stand().with_note(words).note(),
            None
        );
    }

    /// WRITE-7: the text a person saved from their editor is no approval, so a caller that never
    /// reads it refuses, and it carries no standing answer and no note, since neither belongs to a
    /// question that is about to be put again.
    #[test]
    fn a_saved_body_refuses_and_carries_nothing_else() {
        let saved = WriteDecision::edit("the person's text\n".to_string());
        assert_eq!(saved.edited(), Some("the person's text\n"));
        assert!(!saved.approved());
        assert!(!saved.remember && !saved.record);
        assert_eq!(saved.note(), None);

        for other in [
            WriteDecision::approve(),
            WriteDecision::approve_always(),
            WriteDecision::approve_and_record(),
            WriteDecision::reject(),
        ] {
            assert_eq!(other.edited(), None);
        }
    }

    fn gh_plan(args: &[&str]) -> bravebot_core::command::Plan {
        use bravebot_core::command::{Plan, Step, Steps};
        Plan {
            line: String::new(),
            directory: std::path::PathBuf::from("/work"),
            steps: Steps::Pipeline(vec![Step {
                program: "gh".to_string(),
                resolved: std::path::PathBuf::from("/usr/bin/gh"),
                started_as: std::path::PathBuf::from("/usr/bin/gh"),
                args: args.iter().map(|arg| (*arg).to_string()).collect(),
                matched: Vec::new(),
                hardened: false,
                environment: Vec::new(),
                expansions: Vec::new(),
                routes: Vec::new(),
            }]),
            writes: Vec::new(),
            reads: Vec::new(),
            stdin: None,
        }
    }

    fn a_listed_line() -> bravebot_core::command::Plan {
        gh_plan(&["pr", "view", "1081", "--repo", "brave/bravebot"])
    }

    /// RUN-20: the scope answer records the scope and not the line, the exact answer records the
    /// line and not the scope, and neither records anything for a refusal.
    #[test]
    fn each_answer_records_what_it_names() {
        let plan = a_listed_line();
        assert_eq!(
            RunDecision::approve_and_record().line_to_record(&plan),
            Some(RememberedLine::of(&plan))
        );
        assert_eq!(
            RunDecision::approve_and_record().scope_to_record(&plan),
            None
        );
        let scope = RunDecision::approve_and_record_scope()
            .scope_to_record(&plan)
            .expect("a listed line is in a scope");
        assert_eq!(scope.lines.len(), 14, "every line of the read group");
        assert_eq!(Some(&scope), scopes::offered_for(&plan).as_ref());
        assert_eq!(
            RunDecision::approve_and_record_scope().line_to_record(&plan),
            None,
            "the scope answer also recorded the exact line"
        );
        for neither in [RunDecision::approve(), RunDecision::approve_always()] {
            assert_eq!(neither.line_to_record(&plan), None);
            assert_eq!(neither.scope_to_record(&plan), None);
        }
        let refused = RunDecision {
            decision: Decision::Reject,
            ..RunDecision::approve_and_record_scope()
        };
        assert_eq!(refused.line_to_record(&plan), None);
        assert_eq!(refused.scope_to_record(&plan), None);
    }

    /// RUN-20: the scope answer for a line the table does not list records nothing, so a front end
    /// that sends it for any line cannot widen the record.
    #[test]
    fn the_scope_answer_for_an_unlisted_line_records_nothing() {
        for plan in [
            gh_plan(&["pr", "view", "1081", "--repo", "brave/bravebot", "--web"]),
            gh_plan(&["pr", "merge", "1081", "--repo", "brave/bravebot"]),
            gh_plan(&["pr", "view", "abc", "--repo", "brave/bravebot"]),
        ] {
            assert_eq!(
                RunDecision::approve_and_record_scope().scope_to_record(&plan),
                None
            );
        }
    }

    /// RUN-20: a front end that sets both keys gets the exact line, the narrower of the two.
    #[test]
    fn both_keys_at_once_record_the_exact_line() {
        let plan = a_listed_line();
        let both = RunDecision {
            record: true,
            record_scope: true,
            ..RunDecision::approve()
        };
        assert_eq!(both.line_to_record(&plan), Some(RememberedLine::of(&plan)));
        assert_eq!(both.scope_to_record(&plan), None);
    }

    /// RUN-20: the prompt offers the scope key only where it offers to record at all and the table
    /// lists the line, and what it offers is the scope the acting layer will record.
    #[test]
    fn the_prompt_offers_the_scope_key_for_a_listed_line_it_may_record() {
        let request = |plan, record: Option<&str>| RunRequest {
            private_value: false,
            plan,
            record: record.map(std::path::PathBuf::from),
            pattern: None,
            stdin: None,
            confined: None,
            reach_record: None,
            unconfined: false,
            key_choice: None,
            classified: Classified::NotAsked,
            protected: false,
            destinations: Vec::new(),
        };
        let offered = request(
            a_listed_line(),
            Some("/home/.bravebot/remembered/work.jsonl"),
        );
        assert_eq!(
            offered.offered_scope(),
            scopes::offered_for(&a_listed_line())
        );
        assert!(offered.offered_scope().is_some());
        assert_eq!(request(a_listed_line(), None).offered_scope(), None);
        let unlisted = gh_plan(&["pr", "merge", "1", "--repo", "brave/bravebot"]);
        assert_eq!(
            request(unlisted, Some("/home/.bravebot/remembered/work.jsonl")).offered_scope(),
            None
        );
    }

    /// SANDBOX-27: a request built with a record path still offers no recording for a line a stage
    /// of which is lent a kept credential scope, so a front end cannot bind `r` for it. A kept
    /// directory does not change the answer.
    #[test]
    fn a_line_lent_a_kept_scope_may_not_be_recorded_even_with_a_record_path() {
        let confined = |reached| Confined {
            reads_the_machine: true,
            directories: Vec::new(),
            requested: Vec::new(),
            requested_reaches: Vec::new(),
            carried: vec![Carried {
                program: "make".into(),
                toolchain: None,
                scope: None,
                reaches: Vec::new(),
                identity: None,
                network: false,
                remembered: vec![Remembered {
                    reached,
                    write: false,
                    allowed: "2026-10-07".into(),
                }],
            }],
            network: bravebot_sandbox::network::Network::Open,
            filesystem: Default::default(),
            writes_git_directories: false,
        };
        let request = |confined| RunRequest {
            private_value: false,
            plan: a_listed_line(),
            record: Some(std::path::PathBuf::from(
                "/home/.bravebot/remembered/work.jsonl",
            )),
            pattern: None,
            stdin: None,
            confined,
            reach_record: None,
            unconfined: false,
            key_choice: None,
            classified: Classified::NotAsked,
            protected: false,
            destinations: Vec::new(),
        };
        let kept = request(Some(confined(crate::reach::Reached::Scope(
            bravebot_sandbox::scope::Scope::Aws,
        ))));
        assert_eq!(kept.kept_scopes(), vec!["aws"]);
        assert!(!kept.may_record());
        assert_eq!(kept.offered_scope(), None);

        let directory = request(Some(confined(crate::reach::Reached::Directory(
            std::path::PathBuf::from("/tmp/data"),
        ))));
        assert!(directory.kept_scopes().is_empty());
        assert!(directory.may_record());
        assert!(request(None).may_record());
    }

    fn a_series() -> Asking {
        bravebot_core::ask::asking(&bravebot_core::ask::Series::new(vec![
            bravebot_core::ask::Question::new(
                "Cache",
                "Which cache layer?",
                vec![
                    bravebot_core::ask::Choice::new("HTTP", None),
                    bravebot_core::ask::Choice::new("Query", None),
                ],
                false,
            ),
            bravebot_core::ask::Question::new("Branch", "Which branch?", Vec::new(), false),
        ]))
    }

    fn a_write() -> WriteRequest {
        WriteRequest {
            written_since_checkout: false,
            path: "src/main.rs".to_string(),
            contents: "fn main() {}\n".to_string(),
            existing: None,
            diff: Diff::compute("", "fn main() {}\n"),
            intent: Intent::Overwrite,
            untrusted: false,
            remark: None,
            protected: false,
            credentials: Vec::new(),
            may_always: false,
            record: None,
            may_edit: false,
            outgoing: None,
        }
    }

    fn a_write_of(existing: &str, contents: &str) -> WriteRequest {
        WriteRequest {
            existing: Some(existing.to_string()),
            contents: contents.to_string(),
            diff: Diff::compute(existing, contents),
            ..a_write()
        }
    }

    #[test]
    fn an_edit_that_keeps_crlf_says_so() {
        let write = a_write_of("a\r\nb\r\n", "a\r\nc\r\n");
        assert_eq!(
            write.line_endings_note().as_deref(),
            Some("line endings: CRLF kept")
        );
    }

    #[test]
    fn a_write_that_swaps_the_terminators_says_which_way() {
        // The lines are the same, so the diff has nothing to show: only this note does.
        let write = a_write_of("a\r\nb\r\n", "a\nb\n");
        assert_eq!((write.diff.added(), write.diff.removed()), (0, 0));
        assert_eq!(
            write.line_endings_note().as_deref(),
            Some("line endings: CRLF to LF")
        );
    }

    #[test]
    fn a_write_between_lf_files_has_nothing_to_say() {
        assert_eq!(a_write_of("a\nb\n", "a\nc\n").line_endings_note(), None);
        assert_eq!(a_write().line_endings_note(), None);
    }

    #[test]
    fn a_new_crlf_file_says_it_has_crlf() {
        let write = WriteRequest {
            contents: "a\r\n".to_string(),
            diff: Diff::compute("", "a\r\n"),
            ..a_write()
        };
        assert_eq!(
            write.line_endings_note().as_deref(),
            Some("line endings: CRLF")
        );
    }

    #[test]
    fn a_file_that_mixes_terminators_is_named_as_mixed() {
        let write = a_write_of("a\r\nb\n", "a\r\nc\n");
        assert_eq!(
            write.line_endings_note().as_deref(),
            Some("line endings: LF+CRLF kept")
        );
    }

    fn an_output() -> OutputRequest {
        OutputRequest {
            command: "git log".to_string(),
            output: "one line\n".to_string(),
            lines: 1,
            hidden: 0,
            reference: "output_1".to_string(),
            verdict: Verdict::Safe,
            reason: None,
            label: String::new(),
            reason_label: None,
        }
    }

    fn a_vouch() -> VouchRequest {
        VouchRequest {
            path: "vendor/lib.js".to_string(),
            rule: "vendor/lib.js".to_string(),
            preview: "// a library\n".to_string(),
            truncated: false,
            hidden: 0,
            verdict: Verdict::Safe,
            reason: None,
            label: String::new(),
            reason_label: None,
        }
    }

    /// A confirmer that takes its time answering, so a test can assert the wait was noticed rather
    /// than assert on a real clock.
    struct Slow(std::time::Duration);

    impl Confirmer for Slow {
        fn confirm_write(&mut self, _request: &WriteRequest) -> WriteDecision {
            std::thread::sleep(self.0);
            WriteDecision::approve()
        }

        /// Refuses, and takes just as long about it. That is the point of the test below: a wait is
        /// a wait whichever way it is answered.
        fn confirm_run(&mut self, _request: &RunRequest) -> RunDecision {
            std::thread::sleep(self.0);
            RunDecision::reject()
        }

        fn confirm_read_output(&mut self, _request: &OutputRequest) -> Decision {
            std::thread::sleep(self.0);
            Decision::Reject
        }

        fn confirm_vetted_read(&mut self, _request: &VetRequest) -> Decision {
            std::thread::sleep(self.0);
            Decision::Reject
        }

        fn confirm_fetch(&mut self, _request: &FetchRequest) -> Decision {
            std::thread::sleep(self.0);
            Decision::Reject
        }

        fn confirm_vouch(&mut self, _request: &VouchRequest) -> Decision {
            std::thread::sleep(self.0);
            Decision::Reject
        }

        fn confirm_exposing_read(&mut self, _request: &ExposureRequest) -> Decision {
            std::thread::sleep(self.0);
            Decision::Reject
        }

        fn confirm_tool_list(&mut self, _request: &ToolListRequest) -> Decision {
            std::thread::sleep(self.0);
            Decision::Reject
        }

        fn confirm_mcp_call(&mut self, _request: &McpCallRequest) -> CallDecision {
            std::thread::sleep(self.0);
            CallDecision::reject()
        }

        /// Refuses. This double answers no question about reach.
        fn confirm_path(&mut self, _request: &PathRequest) -> Decision {
            Decision::Reject
        }

        fn confirm_host(&mut self, _request: &HostRequest) -> Decision {
            Decision::Reject
        }

        fn confirm_message(&mut self, _request: &MessageRequest) -> MessageDecision {
            MessageDecision::Decline
        }

        fn confirm_move(&mut self, _request: &MoveRequest) -> Decision {
            std::thread::sleep(self.0);
            Decision::Reject
        }

        fn confirm_server(&mut self, _request: &ServerRequest) -> Decision {
            std::thread::sleep(self.0);
            Decision::Reject
        }

        fn confirm_manifest(&mut self, _request: &ManifestRequest) -> Decision {
            std::thread::sleep(self.0);
            Decision::Reject
        }

        fn ask_user(&mut self, _asking: &Asking) -> Vec<Answer> {
            std::thread::sleep(self.0);
            Vec::new()
        }

        /// Nobody is typing: no interface, and no queue to type into.
        fn interjection(&mut self) -> Option<String> {
            None
        }
    }

    /// The figure this whole thing exists for. Without it, time a person spent reading a diff is
    /// indistinguishable from time the model spent thinking, and only one of the two is worth
    /// trying to reduce.
    #[test]
    fn the_time_a_person_takes_to_answer_is_counted() {
        let mut slow = Slow(std::time::Duration::from_millis(30));
        let mut timed = Timed::new(&mut slow);

        assert_eq!(timed.confirm_write(&a_write()), WriteDecision::approve());
        assert!(
            timed.waited() >= std::time::Duration::from_millis(30),
            "the wait was not counted: {:?}",
            timed.waited()
        );
    }

    /// Every question, not only the one that happened to be instrumented first. A turn that asked
    /// the fifth way would otherwise report that nobody was ever waiting.
    #[test]
    fn every_kind_of_question_is_timed() {
        let each = std::time::Duration::from_millis(10);
        let mut slow = Slow(each);
        let mut timed = Timed::new(&mut slow);

        timed.confirm_write(&a_write());
        timed.confirm_run(&a_run());
        timed.confirm_read_output(&an_output());
        timed.confirm_vouch(&a_vouch());
        timed.ask_user(&a_series());

        assert!(
            timed.waited() >= each * 5,
            "some question was not timed: {:?}",
            timed.waited()
        );
    }

    /// A refusal took as long to arrive as an approval would have, and the person was equally away
    /// from their desk. Counting only approvals would understate exactly the sessions where somebody
    /// sat there saying no.
    #[test]
    fn a_refusal_is_a_wait_like_any_other() {
        let mut slow = Slow(std::time::Duration::from_millis(30));
        let mut timed = Timed::new(&mut slow);

        assert!(!timed.confirm_run(&a_run()).approved());
        assert!(
            timed.waited() >= std::time::Duration::from_millis(30),
            "a refusal was not counted as a wait: {:?}",
            timed.waited()
        );
    }

    /// Nothing asked is no time waited, so a turn that never stopped reports none rather than
    /// something small and unexplained.
    #[test]
    fn a_turn_that_asked_nothing_waited_for_nothing() {
        let mut slow = Slow(std::time::Duration::from_millis(30));
        let timed = Timed::new(&mut slow);
        assert_eq!(timed.waited(), std::time::Duration::ZERO);
    }

    /// The answer has to be the inner confirmer's, unchanged. A wrapper that measured correctly and
    /// altered a decision would be a permission bug wearing a stopwatch.
    #[test]
    fn the_answer_passes_through_untouched() {
        let mut approving = ApproveWrites;
        let mut timed = Timed::new(&mut approving);
        assert_eq!(timed.confirm_write(&a_write()), WriteDecision::approve());
        assert!(!timed.confirm_run(&a_run()).approved());

        let mut refusing = Unattended;
        let mut timed = Timed::new(&mut refusing);
        assert_eq!(timed.confirm_write(&a_write()), WriteDecision::reject());
        assert!(timed.ask_user(&a_series()).is_empty());
    }

    /// Nobody is there, so nothing is answered. Saying nothing rather than a decline per
    /// question is the reply that cannot be wrong about how many questions there were.
    #[test]
    fn an_unattended_run_answers_no_question() {
        assert!(Unattended.ask_user(&a_series()).is_empty());
    }

    /// Approving a write is a yes to something the test set up. Choosing an option would be
    /// inventing an answer no test asked for.
    #[test]
    fn approving_writes_does_not_imply_answering_questions() {
        assert!(ApproveWrites.ask_user(&a_series()).is_empty());
    }

    /// One answer per question, in the order they were asked, so a test double cannot quietly
    /// shift an answer onto the wrong question.
    #[test]
    fn a_chooser_answers_every_question_in_the_series() {
        assert_eq!(
            ChoosesFirst.ask_user(&a_series()),
            vec![Answer::Chosen(vec![0]), Answer::Declined],
            "a question with no options was answered with an option"
        );
    }

    /// Each toolchain and each credential scope a stage brings is named with the program that
    /// brings it, and no scope is worded as another: reading `~/.aws` is not reading `~/.kube`.
    #[test]
    fn each_scope_and_toolchain_is_a_sentence_naming_the_program_and_what_it_reaches() {
        use bravebot_sandbox::scope::Scope;
        let carried = |program: &str, scope| Carried {
            program: program.into(),
            toolchain: None,
            scope: Some(scope),
            reaches: Vec::new(),
            identity: None,
            network: false,
            remembered: Vec::new(),
        };
        let confined = Confined {
            reads_the_machine: false,
            directories: Vec::new(),
            network: bravebot_sandbox::network::Network::Open,
            filesystem: Default::default(),
            requested: Vec::new(),
            requested_reaches: Vec::new(),
            carried: vec![
                carried("aws", Scope::Aws),
                carried("kubectl", Scope::Kubernetes),
                carried("docker", Scope::Docker),
                carried("gh", Scope::Remote),
                carried("git", Scope::Signing),
                Carried {
                    program: "npm".into(),
                    toolchain: Some(bravebot_sandbox::toolchain::Toolchain::Node),
                    scope: None,
                    reaches: Vec::new(),
                    identity: None,
                    network: false,
                    remembered: Vec::new(),
                },
            ],
            writes_git_directories: false,
        };

        let sentences = confined.sentences();

        assert_eq!(sentences.len(), 6);
        for (sentence, (program, reached)) in sentences.iter().zip([
            ("aws", "~/.aws"),
            ("kubectl", "~/.kube"),
            ("docker", "~/.docker"),
            ("gh", "never a private key"),
            ("git", "signs with"),
            ("npm", "node toolchain"),
        ]) {
            assert!(sentence.starts_with(program), "{sentence}");
            assert!(sentence.contains(reached), "{sentence}");
        }
    }

    /// Where the machine is read, `gh` reads nothing it did not already, so its sentence says what
    /// the scope does add and does not claim a read of the logins and keys every stage has.
    #[test]
    fn where_the_machine_is_read_the_remote_scope_names_only_what_it_adds() {
        use bravebot_sandbox::scope::Scope;
        let confined = Confined {
            reads_the_machine: true,
            directories: Vec::new(),
            requested: Vec::new(),
            requested_reaches: Vec::new(),
            carried: vec![Carried {
                program: "git".into(),
                toolchain: None,
                scope: Some(Scope::Remote),
                reaches: Vec::new(),
                identity: None,
                network: false,
                remembered: Vec::new(),
            }],
            network: bravebot_sandbox::network::Network::Open,
            filesystem: Default::default(),
            writes_git_directories: false,
        };

        let sentences = confined.sentences();

        assert_eq!(sentences.len(), 1);
        assert!(sentences[0].contains("known hosts"), "{}", sentences[0]);
        assert!(
            !sentences[0].contains("never a private key"),
            "{}",
            sentences[0]
        );
        assert_ne!(
            confined.heading(),
            Confined {
                reads_the_machine: false,
                ..confined.clone()
            }
            .heading()
        );
    }

    /// A request for `loopback` is said with what it adds to the stage it is for, and each of the
    /// three values has its own sentence (SANDBOX-3). The regression it rejects is a value that
    /// is dropped or swapped, so a stage is told it can connect when it cannot, or that it gains
    /// nothing when it gains listening.
    #[test]
    fn a_request_for_loopback_is_said_with_what_it_adds_to_that_stage() {
        use crate::confirm::{Asked, LoopbackAdds};
        let said = |adds| {
            Confined {
                reads_the_machine: false,
                directories: Vec::new(),
                network: bravebot_sandbox::network::Network::Open,
                filesystem: Default::default(),
                requested: vec![("curl".to_string(), Asked::Loopback(adds))],
                requested_reaches: Vec::new(),
                carried: Vec::new(),
                writes_git_directories: false,
            }
            .sentences()
        };

        let both = said(LoopbackAdds::ListenAndConnect);
        let listen = said(LoopbackAdds::Listen);
        let nothing = said(LoopbackAdds::Nothing);
        assert_eq!(both.len(), 1, "{both:?}");
        assert!(
            both[0].contains("curl can also listen on, and connect to, ports of this machine"),
            "{both:?}"
        );
        assert!(
            listen[0].contains("curl can also listen on ports of this machine")
                && !listen[0].contains("connect"),
            "{listen:?}"
        );
        assert!(
            nothing[0].contains("curl gains nothing from this request on this platform")
                && !nothing[0].contains("listen"),
            "{nothing:?}"
        );
    }

    /// A closed network is said once, and a stage that keeps it is named, so a person approving a
    /// plan learns which program leaves the machine. An open one says nothing: it is today's.
    #[test]
    fn a_closed_network_is_said_once_and_each_stage_that_keeps_it_is_named() {
        use bravebot_sandbox::network::Network;
        let keeping = |program: &str| Carried {
            program: program.into(),
            toolchain: None,
            scope: None,
            reaches: Vec::new(),
            identity: None,
            network: true,
            remembered: Vec::new(),
        };
        let confined = |network, carried| Confined {
            reads_the_machine: false,
            directories: Vec::new(),
            network,
            filesystem: Default::default(),
            requested: Vec::new(),
            requested_reaches: Vec::new(),
            carried,
            writes_git_directories: false,
        };

        let closed = confined(Network::Closed, vec![keeping("curl")]).sentences();
        assert_eq!(closed.len(), 2, "{closed:?}");
        assert!(closed[0].contains("network is closed"), "{closed:?}");
        assert!(
            closed[1].starts_with("curl") && closed[1].contains("network"),
            "{closed:?}"
        );

        assert!(
            confined(Network::Open, Vec::new()).sentences().is_empty(),
            "an open network was announced"
        );
    }

    /// A person's own filesystem lists are said once with how many entries each holds, and nothing is
    /// said where none is in force, so the prompt of a session that wrote none is the prompt it was.
    #[test]
    fn the_persons_filesystem_lists_are_said_once_and_only_where_they_exist() {
        use bravebot_sandbox::rules::Counts;
        let confined = |filesystem| Confined {
            reads_the_machine: true,
            directories: Vec::new(),
            network: bravebot_sandbox::network::Network::Open,
            filesystem,
            requested: Vec::new(),
            requested_reaches: Vec::new(),
            carried: Vec::new(),
            writes_git_directories: false,
        };
        let said = confined(Counts {
            allow_read: 1,
            deny_read: 2,
            allow_write: 3,
            deny_write: 4,
        })
        .sentences();
        assert_eq!(said.len(), 1, "{said:?}");
        for (key, count) in [
            ("allowRead", 1),
            ("denyRead", 2),
            ("allowWrite", 3),
            ("denyWrite", 4),
        ] {
            assert!(
                said[0].contains(&format!("{count} {key}")),
                "{key}: {said:?}"
            );
        }
        assert!(confined(Counts::default()).sentences().is_empty());
    }

    /// SANDBOX-18: a hook or a configuration a program writes into a `.git` runs later with no
    /// sandbox, so where the platform lets a program that is not git write one, the heading the
    /// person approves under says so, whichever account of the reach it gives, and where it does
    /// not, the heading is the one it was.
    #[test]
    fn a_line_that_can_write_a_repositorys_hooks_says_so_in_its_heading() {
        let confined = |reads_the_machine, writes_git_directories| Confined {
            reads_the_machine,
            directories: Vec::new(),
            network: bravebot_sandbox::network::Network::Open,
            filesystem: Default::default(),
            requested: Vec::new(),
            requested_reaches: Vec::new(),
            carried: Vec::new(),
            writes_git_directories,
        };

        for reads_the_machine in [true, false] {
            let plain = confined(reads_the_machine, false).heading();
            let said = confined(reads_the_machine, true).heading();
            assert!(
                said.contains("hooks and configuration") && said.contains("no sandbox"),
                "{said}"
            );
            assert!(!plain.contains("hooks"), "{plain}");
            assert!(said.starts_with(plain.trim_end_matches(':')), "{said}");
            assert!(confined(reads_the_machine, true).sentences().is_empty());
        }
    }

    fn a_run() -> RunRequest {
        RunRequest::from_pipeline(
            &Pipeline::new(vec![bravebot_core::Stage::new("git", vec!["log".into()])]),
            &["/usr/bin/git".into()],
            "/tmp/project",
        )
    }

    /// Nobody is there, so nothing runs and nothing is vouched for. Picking up a standing
    /// permission from a question nobody answered is worse than picking up a single one.
    #[test]
    fn an_unattended_run_refuses_and_vouches_for_nothing() {
        let answer = Unattended.confirm_run(&a_run());
        assert!(!answer.approved());
        assert!(!answer.remember, "a standing permission was inferred");
    }

    /// PERM-9, PROMPT-9: a run into a protected path is refused where nobody can be asked, like any
    /// other run, and it offers nothing to remember. Rejects an unattended confirmer that answered
    /// from the request's `protected` mark, which would be the one place a mark approved.
    #[test]
    fn an_unattended_run_into_a_protected_path_is_refused_and_not_remembered() {
        let mut request = a_run();
        request.plan.writes = vec!["/tmp/project/.git/hooks/pre-commit".into()];
        request.protected = true;
        request.destinations = vec![RunDestination {
            written: "/tmp/project/.git/hooks/pre-commit".into(),
            lands_on: None,
            protected: true,
        }];
        let answer = Unattended.confirm_run(&request);
        assert!(!answer.approved());
        assert!(!answer.remember);
        assert!(!request.can_be_remembered());
    }

    /// PERM-9: the `protected` mark removes the standing answer from a run by itself. The request
    /// names no file to write, so the plan's own rule about writes does not apply, and the same
    /// request without the mark can be remembered (control). Rejects a `can_be_remembered` that
    /// leaves the mark out and relies on the plan's destinations alone.
    #[test]
    fn the_protected_mark_alone_removes_the_standing_answer_from_a_run() {
        let mut request = a_run();
        assert!(request.plan.writes.is_empty());
        assert!(request.can_be_remembered(), "the control is rememberable");
        request.protected = true;
        assert!(!request.can_be_remembered());
    }

    /// PERM-9, PROMPT-1: the files a run writes are drawn as the name, with where a link leads
    /// beside it and a protected destination marked. A name with no destination recorded is drawn
    /// as `shown_path` spells it, so a request built without the driver's findings is unchanged.
    /// Rejects a drawing that shows only the name (the hook hidden behind `notes.txt`), one that
    /// marks every write, and one that marks the wrong entry.
    #[test]
    fn the_files_a_run_writes_are_drawn_with_their_landing_and_a_protected_mark() {
        let mut request = a_run();
        request.plan.writes = vec![
            "/tmp/project/notes.txt".into(),
            "/tmp/project/plain.txt".into(),
            "/tmp/project/.git/config".into(),
            "/tmp/project/unrecorded.txt".into(),
        ];
        request.destinations = vec![
            RunDestination {
                written: "/tmp/project/notes.txt".into(),
                lands_on: Some("/tmp/project/.git/hooks/pre-commit".into()),
                protected: true,
            },
            RunDestination {
                written: "/tmp/project/plain.txt".into(),
                lands_on: None,
                protected: false,
            },
            RunDestination {
                written: "/tmp/project/.git/config".into(),
                lands_on: None,
                protected: true,
            },
        ];
        let shown = request.shown_writes();
        assert_eq!(shown.len(), 4);
        assert!(
            shown[0].contains("/tmp/project/notes.txt")
                && shown[0].contains("lands on /tmp/project/.git/hooks/pre-commit")
                && shown[0].contains("protected path"),
            "{shown:?}"
        );
        assert_eq!(shown[1], "/tmp/project/plain.txt");
        assert!(
            shown[2].starts_with("/tmp/project/.git/config")
                && shown[2].contains("protected path")
                && !shown[2].contains("lands on"),
            "{shown:?}"
        );
        assert_eq!(shown[3], "/tmp/project/unrecorded.txt");
    }

    /// A refusal never remembers. Saying no to a run is not a reason to vouch for the program.
    #[test]
    fn a_refusal_never_vouches_for_anything() {
        assert!(!RunDecision::reject().remember);
    }

    /// CMDLINE-17: the command inside `NAME="$(cmd)"` is a step that runs, so the prompt counts it
    /// with the rest and the number agrees with the rows the prompt draws. Rejects a count taken
    /// from the outer commands alone, which would tell a person one step where two run.
    #[test]
    fn a_summary_counts_the_command_inside_a_substitution() {
        let mut request = a_run();
        let inner = request.plan.steps.steps()[0].clone();
        let mut outer = inner.clone();
        outer.program = "curl".to_string();
        outer.expansions = vec![bravebot_core::command::Expansion {
            name: "TOKEN".to_string(),
            parts: vec![bravebot_core::command::ValuePart::Substitution {
                source: "git log".to_string(),
                steps: Box::new(bravebot_core::command::Steps::Pipeline(vec![inner])),
            }],
        }];
        request.plan.steps = bravebot_core::command::Steps::Pipeline(vec![outer]);
        assert!(
            request.summary().starts_with("run 2 steps in "),
            "{}",
            request.summary()
        );
    }

    /// Approving once is not approving always: the two answers are different and the difference is
    /// the whole point of offering both.
    #[test]
    fn approving_once_does_not_vouch_for_the_program() {
        let once = RunDecision::approve();
        assert!(once.approved());
        assert!(!once.remember);

        let always = RunDecision::approve_always();
        assert!(always.approved());
        assert!(always.remember);
    }

    /// The prompt has to say what vouching would cover, and a pipeline vouches for every program
    /// in it: one that still had to ask about a stage would not have stopped asking.
    #[test]
    fn vouching_covers_every_program_in_the_pipeline() {
        let request = RunRequest::from_pipeline(
            &Pipeline::new(vec![
                bravebot_core::Stage::new("git", vec!["log".into()]),
                bravebot_core::Stage::new("sed", vec!["-n".into()]),
            ]),
            &["/usr/bin/git".into(), "/usr/bin/sed".into()],
            "/tmp",
        );
        assert_eq!(
            request
                .would_vouch_for()
                .iter()
                .map(bravebot_core::programs::Command::display)
                .collect::<Vec<_>>(),
            vec![
                "/usr/bin/git log".to_string(),
                "/usr/bin/sed -n".to_string()
            ],
            "vouching must name the arguments, since they are part of what is vouched for"
        );
    }

    /// The same program with different arguments is two entries, because vouching is for a
    /// command and not for a program: `sed -n` and `sed -e` do different things.
    #[test]
    fn the_same_program_with_different_arguments_is_two_entries() {
        let request = RunRequest::from_pipeline(
            &Pipeline::new(vec![
                bravebot_core::Stage::new("sed", vec!["-n".into()]),
                bravebot_core::Stage::new("sed", vec!["-e".into()]),
            ]),
            &["/usr/bin/sed".into(), "/usr/bin/sed".into()],
            "/tmp",
        );
        assert_eq!(request.would_vouch_for().len(), 2);
    }

    /// The identical command twice is one entry, so the prompt does not offer to vouch for it
    /// twice.
    #[test]
    fn the_identical_command_twice_is_named_once() {
        let request = RunRequest::from_pipeline(
            &Pipeline::new(vec![
                bravebot_core::Stage::new("sed", vec!["-n".into()]),
                bravebot_core::Stage::new("sed", vec!["-n".into()]),
            ]),
            &["/usr/bin/sed".into(), "/usr/bin/sed".into()],
            "/tmp",
        );
        assert_eq!(request.would_vouch_for().len(), 1);
    }

    /// Approving writes must not approve running programs. A test that wanted a program to run
    /// says so, or a test ends up executing something nobody meant it to.
    #[test]
    fn approving_writes_does_not_approve_a_run() {
        assert!(!ApproveWrites.confirm_run(&a_run()).approved());
    }

    fn request() -> WriteRequest {
        WriteRequest {
            written_since_checkout: false,
            path: "notes.md".into(),
            contents: "one\ntwo\n".into(),
            existing: None,
            diff: Diff::compute("", "one\ntwo\n"),
            intent: Intent::Create,
            untrusted: false,
            remark: None,
            protected: false,
            credentials: Vec::new(),
            may_always: false,
            record: None,
            may_edit: false,
            outgoing: None,
        }
    }

    #[test]
    fn a_new_file_is_described_as_a_creation() {
        let r = request();
        assert!(!r.is_overwrite());
        assert_eq!(r.summary(), "create notes.md (2 lines)");
    }

    /// Overwriting is the dangerous case, so the summary must say so plainly.
    #[test]
    fn an_existing_file_is_described_as_an_overwrite() {
        let r = WriteRequest {
            written_since_checkout: false,
            existing: Some("old".into()),
            diff: Diff::compute("old", "one\ntwo\n"),
            intent: Intent::Overwrite,
            ..request()
        };
        assert!(r.is_overwrite());
        assert!(r.summary().starts_with("overwrite"));
    }

    /// An overwrite summary counts the lines lost, not just those written, since that is the
    /// number a reviewer is deciding about.
    #[test]
    fn an_overwrite_summary_counts_both_sides() {
        let r = WriteRequest {
            written_since_checkout: false,
            contents: "one\ntwo\n".into(),
            existing: Some("a\nb\nc\n".into()),
            diff: Diff::compute("a\nb\nc\n", "one\ntwo\n"),
            intent: Intent::Overwrite,
            ..request()
        };
        assert_eq!(r.summary(), "overwrite notes.md (+2 -3)");
    }

    /// An edit must not be described as an overwrite: the reviewer's question is
    /// different even when the diff is not.
    #[test]
    fn an_edit_is_described_as_an_edit() {
        let r = WriteRequest {
            written_since_checkout: false,
            contents: "one\nTWO\n".into(),
            existing: Some("one\ntwo\n".into()),
            diff: Diff::compute("one\ntwo\n", "one\nTWO\n"),
            intent: Intent::Edit,
            ..request()
        };
        assert_eq!(r.summary(), "edit notes.md (+1 -1)");
    }

    /// The counts on a prompt line come off the comparison the policy layer made, never off the
    /// bytes carried beside it. This is the driver, and counting content released for a screen
    /// is the read LABEL-6 refuses, so a request whose body and pre-image disagree with its
    /// comparison is still described by the comparison. An implementation that went back to the
    /// bytes would report the body's own shape here instead.
    #[test]
    fn a_prompt_line_states_the_comparison_it_was_given_and_not_the_bytes() {
        let overwrite = WriteRequest {
            written_since_checkout: false,
            contents: "one\ntwo\nthree\nfour\n".into(),
            existing: Some("a\n".into()),
            diff: Diff::compute("a\nb\nc\n", "one\ntwo\n"),
            intent: Intent::Overwrite,
            ..request()
        };
        assert_eq!(overwrite.summary(), "overwrite notes.md (+2 -3)");

        let create = WriteRequest {
            written_since_checkout: false,
            contents: "one\ntwo\nthree\nfour\n".into(),
            diff: Diff::compute("", "one\ntwo\n"),
            ..request()
        };
        assert_eq!(create.summary(), "create notes.md (2 lines)");
    }

    /// The default where nobody can be asked must be refusal.
    #[test]
    fn the_non_interactive_confirmer_refuses() {
        assert_eq!(
            Unattended.confirm_write(&request()),
            WriteDecision::reject(),
            "a non-interactive run must not approve writes"
        );
    }

    #[test]
    fn the_test_confirmer_approves() {
        assert_eq!(
            ApproveWrites.confirm_write(&request()),
            WriteDecision::approve()
        );
    }
}
