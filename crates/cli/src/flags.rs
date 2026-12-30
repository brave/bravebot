//! Scanning the command line for the flags `main` takes out before it dispatches.
//!
//! Everything here reads the person's own arguments, never content.

use bravebot_agent::turn::SystemPrompts;
use bravebot_config::Managed;
use bravebot_i18n::t;
use bravebot_sandbox::SandboxMode;
use std::path::PathBuf;

/// `--incognito`, which engages the mode before anything that could write is reached.
pub(crate) const INCOGNITO: &str = "--incognito";
/// `--safe`, which leaves out what a session loads from the directory it opens in.
pub(crate) const SAFE: &str = "--safe";
/// `--vet`, which turns auto-vetting on for this run.
pub(crate) const VET: &str = "--vet";
/// `--dangerously-disable-quarantine`, which starts one new session with quarantine off (QUARANTINE-7).
pub(crate) const DISABLE_QUARANTINE: &str = "--dangerously-disable-quarantine";
/// `--dangerously-skip-permissions`, which answers every question the permission modes ask.
pub(crate) const SKIP_PERMISSIONS: &str = "--dangerously-skip-permissions";
/// `--dangerously-bypass-approvals-and-sandbox`, which is `--dangerously-skip-permissions` with
/// `--sandbox off`.
pub(crate) const BYPASS_APPROVALS_AND_SANDBOX: &str = "--dangerously-bypass-approvals-and-sandbox";
/// `--accept-edits`, which answers the write prompt of a one-shot run and no other (CLI-1).
pub(crate) const ACCEPT_EDITS: &str = "--accept-edits";

/// Opens a one-shot run, or a session that opens in the terminal, in the auto mode, in which a
/// classifier answers a run the sandbox confines and a first fetch of a URL (AUTO-1, AUTO-3).
pub(crate) const AUTO: &str = "--auto";

/// The flags that begin a one-shot run when one leads the line, so that `main` dispatches on this
/// list and [`is_a_one_shot`] reads the same one.
pub(crate) const TASK_FLAGS: [&str; 27] = [
    "-p",
    "--print",
    "--mode",
    "--recipe",
    "--model",
    "--advisor",
    "--processor-model",
    "--effort",
    "--file",
    "--session-ref",
    "--add-dir",
    "--trust-workspace",
    "--trace",
    "--json",
    "--json-stream",
    "--input-format",
    "--trust-input-lines",
    "--approve-input-lines",
    "--output-schema",
    "--output-repair",
    "--answer-shape",
    "--organization",
    "--goal",
    "--max-rounds",
    "--max-tokens",
    "--max-seconds",
    "--idempotency-key",
];

/// The commands that start neither a session nor a task, so a flag that shapes one is refused
/// beside them rather than taken and ignored, for the reason CLI-13 gives about a settings file.
const NON_SESSION_COMMANDS: [&str; 19] = [
    "acp",
    "doctor",
    "update",
    "bug-report",
    "auth",
    "mcp",
    "permissions",
    "sessions",
    "stats",
    "schedule",
    "skill",
    "trigger",
    "attach",
    "reply",
    "logs",
    "import-leo-creds",
    "import-providers",
    "completion",
    "shell-init",
];

/// The command in [`NON_SESSION_COMMANDS`] that `first` names, or `None` where it names another.
pub(crate) fn starts_neither_a_session_nor_a_task(first: &str) -> Option<&'static str> {
    NON_SESSION_COMMANDS
        .iter()
        .copied()
        .find(|command| *command == first)
}

pub(crate) const LAYOUT: &str = "--layout";

pub(crate) const OTHER_STARTS: [&str; 11] = [
    "--resume",
    "-r",
    "--continue",
    "-c",
    "--fork",
    "-f",
    "--from-pr",
    "-i",
    "--interactive",
    "--handle-uri",
    "--plain",
];

#[expect(
    clippy::struct_excessive_bools,
    reason = "each field is one flag's presence, and naming them is what replaces positional booleans: incognito, agent, agents, issue, pull request, and an optional system prompt"
)]
pub(crate) struct TakenOut<'a> {
    pub incognito: bool,
    pub agent: bool,
    pub agents: bool,
    pub issue: bool,
    pub pull_request: bool,
    pub system_prompt: Option<&'a str>,
}

impl TakenOut<'_> {
    fn first_named(&self) -> Option<&str> {
        [
            (self.incognito, INCOGNITO),
            (self.agent, "--agent"),
            (self.agents, "--agents"),
            (self.issue, "--issue"),
            (self.pull_request, "--pr"),
        ]
        .into_iter()
        .find_map(|(given, flag)| given.then_some(flag))
        .or(self.system_prompt)
    }
}

pub(crate) fn what_layout_does_not_go_with(
    first: Option<&str>,
    taken: &TakenOut<'_>,
) -> Option<String> {
    if let Some(flag) = taken.first_named() {
        return Some(flag.to_string());
    }
    let first = first?;
    if OTHER_STARTS.contains(&first)
        || first == "--bg"
        || TASK_FLAGS.contains(&first)
        || starts_neither_a_session_nor_a_task(first).is_some()
    {
        return Some(first.to_string());
    }
    (!first.starts_with('-')).then(|| "a task".to_string())
}

/// Whether the arguments left after the flags are taken start a one-shot run, which is what
/// [`ACCEPT_EDITS`] and [`AUTO`] are for: a session has a mode key to say the same thing with, and the commands
/// that start no run have no write to answer.
///
/// `continues_with_a_task` is whether a leading `--resume` or `--continue` carries a task.
pub(crate) fn is_a_one_shot(args: &[String], continues_with_a_task: bool) -> bool {
    match args.first().map(String::as_str) {
        None => false,
        Some(first) if TASK_FLAGS.contains(&first) => true,
        Some("--resume" | "-r" | "--continue" | "-c") => continues_with_a_task,
        Some(first) if first.starts_with('-') => false,
        Some(first) => {
            starts_neither_a_session_nor_a_task(first).is_none()
                && !matches!(first, "__bg-host" | "__bg-supervisor")
        }
    }
}

/// Take the flag `name` out of the arguments, reporting whether it was there.
///
/// Repeats are one flag rather than an error: a flag that is already on cannot be asked for again,
/// and refusing the second would be a rule about typing.
pub(crate) fn take_flag(args: &mut Vec<String>, name: &str) -> bool {
    let asked = args.len();
    args.retain(|arg| arg != name);
    args.len() != asked
}

/// Take each of `flags` out of the arguments with the word after it, answering with what `each`
/// made of every one, in the order they were typed.
///
/// `each` is given the flag and the next word, which is `None` where the flag ends the line, and
/// either answers or refuses. A refusal is returned at once and leaves `args` as it was typed: the
/// arguments are rewritten only after the whole scan has succeeded. The word after a listed flag is
/// its value whatever it looks like and is not scanned again, so a flag that is another flag's
/// value is not taken. A caller that lets the last repeat win takes the last answer.
pub(crate) fn take_valued<T>(
    args: &mut Vec<String>,
    flags: &[&str],
    mut each: impl FnMut(&str, Option<&str>) -> Result<T, String>,
) -> Result<Vec<T>, String> {
    let mut taken = Vec::new();
    let mut kept = Vec::with_capacity(args.len());
    let mut index = 0;
    while index < args.len() {
        let flag = args[index].as_str();
        if !flags.contains(&flag) {
            kept.push(args[index].clone());
            index += 1;
            continue;
        }
        let word = args.get(index + 1).map(String::as_str);
        taken.push(each(flag, word)?);
        index += 1 + usize::from(word.is_some());
    }
    *args = kept;
    Ok(taken)
}

/// Whether the words after a flag that takes text are that text, rather than nothing or the next
/// flag.
///
/// Blank is nothing: a script whose variable expanded to nothing asked for words. Opening with `-`
/// and holding no whitespace is the next flag, and taken as the text it would be removed from the
/// arguments. A sentence opening with `-` holds a space and is text.
pub(crate) fn is_a_value(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty() && !(text.starts_with('-') && !text.contains(char::is_whitespace))
}

/// How many words at the start of the line are `--model` and `--effort` with their values, which
/// `-i` takes before it as well as after its prompt (CLI-31). A `-i` standing where a value belongs
/// is left as the flag, since a script whose variable expanded to nothing writes that line.
fn after_the_model_and_level(args: &[String]) -> usize {
    let mut at = 0;
    while let Some("--model" | "--effort") = args.get(at).map(String::as_str) {
        at += match args.get(at + 1).map(String::as_str) {
            None | Some("-i" | "--interactive") => 1,
            Some(_) => 2,
        };
    }
    at
}

/// Move the `--model` and `--effort` that lead the line to just after the prompt of the `-i` they
/// come before (CLI-31), so that they are checked and applied as the ones typed there are, a repeat
/// after the prompt wins, and every later check finds `-i` first. Any other line is left as typed.
pub(crate) fn put_interactive_first(args: &mut Vec<String>) {
    let at = after_the_model_and_level(args);
    if !matches!(
        args.get(at).map(String::as_str),
        Some("-i" | "--interactive")
    ) {
        return;
    }
    let mut leading: Vec<String> = args.drain(..at).collect();
    // A flag that `-i` directly follows was given no value. It is given a blank one, which is
    // refused, rather than left to take the next word.
    if leading.len() % 2 == 1 {
        leading.push(String::new());
    }
    let behind_the_prompt = args.len().min(2);
    args.splice(behind_the_prompt..behind_the_prompt, leading);
}

/// Why `-i` cannot go where the line put it, or `None` where it can.
///
/// It opens a new session, so it cannot go with another way of starting one. After `--fork` or
/// `--from-pr` the session would open and the prompt be dropped, after `--resume` or `--continue`
/// the same or a one-shot run, and after `--bg` the words would start a session nobody watches on a
/// prompt opening `-i`. Only those decide: a command's own words, as in `permissions check Bash grep
/// -i`, may hold one.
pub(crate) fn interactive_out_of_place(args: &[String]) -> Option<String> {
    let at = after_the_model_and_level(args);
    let first = args.get(at)?;
    let another_start = matches!(
        first.as_str(),
        "--resume" | "-r" | "--continue" | "-c" | "--fork" | "-f" | "--from-pr" | "--bg"
    );
    let after_it = args[at + 1..]
        .iter()
        .any(|arg| arg == "-i" || arg == "--interactive");
    if !(another_start && after_it) {
        return None;
    }
    Some(t!(
        cli_interactive_not_with_another_start,
        flag = first.as_str()
    ))
}

/// Why [`DISABLE_QUARANTINE`] cannot go with this line, or `None` where it can (QUARANTINE-7).
///
/// `args` are what is left once every flag is taken, so the first is the command. The flag is for a
/// session that is new, so it is refused rather than ignored beside a command that starts none, for
/// the reason CLI-13 gives about a settings file, and beside every way of carrying on a session that
/// exists, which keeps the value it started with (QUARANTINE-2). A task flag that leads may carry
/// `--resume` or `--continue` after it, and that is a resume too. The managed file pinning
/// quarantine on is the last, and names the file.
pub(crate) fn disable_quarantine_refusal(args: &[String], managed: &Managed) -> Option<String> {
    let first = args.first().map(String::as_str);
    if let Some(command) = first.and_then(starts_neither_a_session_nor_a_task) {
        return Some(t!(
            cli_disable_quarantine_not_for_a_command,
            flag = DISABLE_QUARANTINE,
            command = command
        ));
    }
    let resumes = |arg: &str| matches!(arg, "--resume" | "-r" | "--continue" | "-c");
    let carries_on = match first {
        Some("--fork" | "-f" | "--from-pr") => first,
        Some(lead) if resumes(lead) => first,
        Some(lead) if TASK_FLAGS.contains(&lead) => {
            args.iter().map(String::as_str).find(|arg| resumes(arg))
        }
        _ => None,
    };
    if let Some(way) = carries_on {
        return Some(t!(
            cli_disable_quarantine_not_with_resume,
            flag = DISABLE_QUARANTINE,
            way = way
        ));
    }
    if managed.quarantine_on() {
        return Some(t!(
            cli_disable_quarantine_pinned,
            flag = DISABLE_QUARANTINE,
            path = managed
                .path()
                .map_or_else(String::new, crate::progress::printable_path)
        ));
    }
    None
}

/// Take `--agent <name>` out of the arguments, answering with the definition it named.
///
/// Removed before dispatch, like `--settings`. If it is given twice the last name is used, as with
/// `--settings`, because every turn can work under only one definition. A blank name is refused, as
/// `--model` refuses one, because a script whose variable expanded to nothing asked for a
/// definition and would otherwise run under the planner. A name opening with `-` is refused too. It
/// is the next flag, taken as a name, and no definition's name may open with one.
///
/// Only the name is read here. The way of starting that follows matches it, because the set depends
/// on the directory's trust, which has not been asked about yet.
pub(crate) fn take_agent(args: &mut Vec<String>) -> Result<Option<String>, String> {
    let named = take_valued(args, &["--agent"], |_, word| match word.map(str::trim) {
        Some(name) if !name.is_empty() && !name.starts_with('-') => Ok(name.to_string()),
        _ => Err(t!(cli_agent_needs_a_name).to_string()),
    })?;
    Ok(named.into_iter().last())
}

/// Take `--issue <url>` and `--pr <url>` out of the arguments, answering with the links they gave.
///
/// Removed before dispatch, like `--agent`, and the last of two of a kind is used. A value that is
/// not one `http` or `https` address with a host in printable ASCII is refused with a sentence that
/// does not repeat it, as `/issue` and `/pr` refuse one (PANEL-12): it may hold the escape that
/// made it not one. A missing value is refused too, so a script whose variable expanded to nothing
/// is not run with no link, untold.
pub(crate) fn take_links(args: &mut Vec<String>) -> Result<bravebot_tui::app::Links, String> {
    use bravebot_session::sessions::{Link, Url};
    let taken = take_valued(args, &["--issue", "--pr"], |flag, word| {
        let kind = match flag {
            "--issue" => Link::Issue,
            _ => Link::PullRequest,
        };
        match word.and_then(Url::read) {
            Some(url) => Ok((kind, url)),
            None => Err(match kind {
                Link::Issue => t!(cli_issue_needs_a_link).to_string(),
                Link::PullRequest => t!(cli_pr_needs_a_link).to_string(),
            }),
        }
    })?;
    let mut links = bravebot_tui::app::Links::default();
    for (kind, url) in taken {
        match kind {
            Link::Issue => links.issue = Some(url),
            Link::PullRequest => links.pull_request = Some(url),
        }
    }
    Ok(links)
}

/// Whether the arguments left after the flags are taken open an interactive session, which is the
/// only thing a link from `--issue` or `--pr` can be given to: a one-shot run, a session in lines
/// and a background one would drop it, and so do the commands that start no session.
pub(crate) fn opens_a_session(args: &[String]) -> bool {
    match args.first().map(String::as_str) {
        None | Some("-i" | "--interactive" | "--fork" | "-f" | "--from-pr") => true,
        Some("--resume" | "-r" | "--continue" | "-c") => !continues_with_a_task(args),
        Some(_) => false,
    }
}

/// Whether a leading `--resume` or `--continue` carries a task, which makes it a one-shot run
/// carrying on an earlier session (CLI-25) rather than a request to open one.
///
/// A task is `-p` or `--print`, or a word that is not a flag. A flag alone, which opened the
/// session before and still does, is not one. `--resume` followed by a flag names no session, and
/// the task run refuses it by name rather than looking for a session called `-p`.
pub(crate) fn continues_with_a_task(args: &[String]) -> bool {
    let carries = |rest: &[String]| {
        rest.iter()
            .any(|arg| matches!(arg.as_str(), "-p" | "--print") || !arg.starts_with('-'))
    };
    match args.first().map(String::as_str) {
        Some("--resume" | "-r") => match args.get(1) {
            Some(id) => id.starts_with('-') || carries(&args[2..]),
            None => false,
        },
        Some("--continue" | "-c") => carries(&args[1..]),
        _ => false,
    }
}

/// Why `--agent` cannot go with the command line's first argument, or `None` where it can.
///
/// The commands other than a session or a task start neither, so a name they would not use is
/// refused instead of ignored, for the reason CLI-13 gives about a settings file.
pub(crate) fn without_a_definition(first: Option<&str>) -> Option<String> {
    starts_neither_a_session_nor_a_task(first?)
        .map(|command| t!(cli_agent_not_for_a_command, command = command))
}

/// Take `--system-prompt <prompt>` and `--append-system-prompt <prompt>` out of the arguments.
///
/// Removed before dispatch, like `--agent`, and the last of two is used (CLI-19). A blank value is
/// refused, as `--model` refuses one, because a script whose variable expanded to nothing asked for
/// words and would otherwise run without them. A value that opens with `-` and holds no whitespace
/// is refused too: it is the next flag, and taken as the text it would be removed from the
/// arguments and the run would answer in another format. A sentence opening with `-` holds a space
/// and is text.
pub(crate) fn take_system_prompts(args: &mut Vec<String>) -> Result<SystemPrompts, String> {
    let given = take_valued(
        args,
        &["--system-prompt", "--append-system-prompt"],
        |flag, word| match word.map(str::trim) {
            Some(text) if is_a_value(text) => Ok((flag == "--system-prompt", text.to_string())),
            _ => Err(t!(cli_system_prompt_needs_text, flag = flag)),
        },
    )?;
    let mut prompts = SystemPrompts::default();
    for (replacing, text) in given {
        if replacing {
            prompts.replacing = Some(text);
        } else {
            prompts.appending = Some(text);
        }
    }
    Ok(prompts)
}

/// The flag a run was given, where it was given either, for the message that refuses it.
pub(crate) fn flag_named(prompts: &SystemPrompts) -> Option<&'static str> {
    match (&prompts.replacing, &prompts.appending) {
        (Some(_), _) => Some("--system-prompt"),
        (None, Some(_)) => Some("--append-system-prompt"),
        (None, None) => None,
    }
}

/// Why the words a flag gave cannot go with the command line's first argument, or `None` where
/// they can.
///
/// A resumed session takes them: the record stores no system prompt (INSTR-5), so the words apply to
/// the turns this process sends. The commands that start neither a session nor a task are refused
/// rather than ignored, for the reason CLI-13 gives about a settings file.
pub(crate) fn without_a_prompt_to_give(flag: &str, first: Option<&str>) -> Option<String> {
    starts_neither_a_session_nor_a_task(first?).map(|command| {
        t!(
            cli_system_prompt_not_for_a_command,
            flag = flag,
            command = command
        )
    })
}

/// The file that made the bypass mode unreachable, where a layer in force asked for it (PERM-17).
///
/// The strictest thing any layer said, the managed file among them: both keys only refuse, so there
/// is nothing for the strongest layer to lift and no ordering to resolve (PERM-18). The file is what
/// comes back rather than a boolean, because a flag refused without naming where the refusal was
/// written is a person reading the help for a flag that is documented and does not work.
pub(crate) fn bypass_made_unreachable(
    settings: &bravebot_config::Settings,
    managed: &Managed,
) -> Option<PathBuf> {
    // The lookup the desktop's refusal makes too, so both name the same file (SHARE-001).
    settings.bypass_made_unreachable_by(managed)
}

/// Take `--settings <path>` out of the arguments, answering with the file it named.
///
/// Removed before dispatch for the reason `--incognito` and `--dangerously-skip-permissions` are:
/// the settings a run reads are a property of the run rather than of a task, so a session, a
/// resumed session and a one-shot all mean the same thing by it, and a flag read per subcommand
/// would be a flag silently ignored by whichever of them forgot it.
///
/// Given twice the last one is the file, which is how `--mode` and `--model` already resolve a
/// repeat. Refusing instead would be a rule about typing, and there is nothing to add: a second
/// file cannot be a fifth layer, since the flag names the layer above every other and two of those
/// is not an order anybody could read off the command line.
///
/// The arguments are rewritten only once the whole scan has succeeded, so a refusal leaves the list
/// that was typed rather than one this had half consumed.
pub(crate) fn take_settings(args: &mut Vec<String>) -> Result<Option<PathBuf>, String> {
    // A blank path is refused rather than read as no flag, on `--model`'s argument: a script
    // whose variable expanded to nothing asked for a settings file and would otherwise be run
    // under whatever the directory happened to carry, without being told.
    let named = take_valued(args, &["--settings"], |_, word| match word.map(str::trim) {
        Some(path) if !path.is_empty() => Ok(PathBuf::from(path)),
        _ => Err(t!(cli_settings_needs_a_path).to_string()),
    })?;
    Ok(named.into_iter().last())
}

/// Take `--run-network <open|closed>` out of the arguments, answering with the setting it named.
///
/// Removed before dispatch for the reason `--settings` is. A word that is neither is refused with
/// the two that are named, since a typo read as `open` would leave the network a person meant to
/// close open and say nothing. Given twice the last one wins, as `--settings` does. The arguments
/// are rewritten only once the whole scan has succeeded.
pub(crate) fn take_run_network(
    args: &mut Vec<String>,
) -> Result<Option<bravebot_sandbox::network::Network>, String> {
    let named = take_valued(args, &["--run-network"], |_, word| {
        let Some(word) = word else {
            return Err(t!(cli_run_network_needs_a_word).to_string());
        };
        bravebot_sandbox::network::Network::parse(word)
            .ok_or_else(|| t!(cli_run_network_unknown, word = word))
    })?;
    Ok(named.into_iter().last())
}

/// Take `--log-level <error|info|debug>` out of the arguments, answering with the level it named.
///
/// Removed before dispatch for the reason `--run-network` is, and refused on a missing or unknown
/// word for the same one: a typo read as the default would leave a person without the log they
/// asked for, discovered only when the failure they wanted it for had already happened.
pub(crate) fn take_log_level(
    args: &mut Vec<String>,
) -> Result<Option<bravebot_diag::Level>, String> {
    let named = take_valued(args, &["--log-level"], |_, word| {
        let Some(word) = word else {
            return Err(t!(cli_log_level_needs_a_word).to_string());
        };
        bravebot_diag::Level::parse(word).ok_or_else(|| t!(cli_log_level_unknown, word = word))
    })?;
    Ok(named.into_iter().last())
}

/// Take `--sandbox <mode>` out of the arguments, answering with the mode it named.
///
/// Removed before dispatch for the reason `--settings` is: how far a program may reach is a
/// property of the run, and a flag read per subcommand would be one silently ignored by whichever
/// forgot it. Given twice the last one wins, as `--settings` does. A blank or unknown word is
/// refused rather than read as the default, because the modes differ in what a program may reach
/// and a script whose variable expanded to nothing asked for one of them.
pub(crate) fn take_sandbox(args: &mut Vec<String>) -> Result<Option<SandboxMode>, String> {
    let named = take_valued(args, &["--sandbox"], |_, word| {
        word.and_then(SandboxMode::parse).ok_or_else(|| {
            t!(
                cli_sandbox_needs_a_mode,
                names = SandboxMode::ALL.map(SandboxMode::name).join(", ")
            )
        })
    })?;
    Ok(named.into_iter().last())
}

/// Whether the command line's first argument names a command that starts no program `run` would
/// confine, so that a refused mode does not stop it.
pub(crate) fn starts_no_program(first: Option<&str>) -> bool {
    matches!(
        first,
        Some(
            "doctor"
                | "bug-report"
                | "update"
                | "--help"
                | "-h"
                | "--version"
                | "-V"
                | "auth"
                | "permissions"
                | "sessions"
                | "stats"
                | "attach"
                | "logs"
                | "completion"
                | "import-leo-creds"
                | "import-providers"
        )
    )
}

/// What a refused mode says: the file that asked, when it was a file, and the file that holds the
/// floor.
pub(crate) fn sandbox_refusal(refused: &bravebot_config::sandbox::Refused) -> String {
    use bravebot_config::sandbox::Floor;
    let pinned_in = crate::progress::printable_path(&refused.pinned_in);
    match (&refused.asked_in, refused.because) {
        (Some(file), Floor::Mode) => t!(
            cli_sandbox_refused_file,
            asked = refused.asked.name(),
            asked_in = crate::progress::printable_path(file),
            pinned = refused.pinned.name(),
            pinned_in = pinned_in,
            looser = bravebot_agent::sandbox_reason::looser(refused)
        ),
        (None, Floor::Mode) => t!(
            cli_sandbox_refused_flag,
            asked = refused.asked.name(),
            pinned = refused.pinned.name(),
            pinned_in = pinned_in,
            looser = bravebot_agent::sandbox_reason::looser(refused)
        ),
        (Some(file), Floor::Network) => t!(
            cli_sandbox_refused_network_file,
            asked = refused.asked.name(),
            asked_in = crate::progress::printable_path(file),
            pinned_in = pinned_in
        ),
        (None, Floor::Network) => t!(
            cli_sandbox_refused_network_flag,
            asked = refused.asked.name(),
            pinned_in = pinned_in
        ),
    }
}

/// Take `--sandbox-allow-read`, `--sandbox-deny-read`, `--sandbox-allow-write` and
/// `--sandbox-deny-write` out of the arguments, each with the path that follows it, answering with
/// the lists they came to. Each may be given any number of times.
///
/// Removed before dispatch for the reason `--settings` is. A flag with nothing after it is refused,
/// since a path read as the next flag would be an entry nobody wrote. The arguments are rewritten
/// only once the whole scan has succeeded.
pub(crate) fn take_sandbox_filesystem(
    args: &mut Vec<String>,
) -> Result<bravebot_sandbox::rules::Lists, String> {
    use bravebot_sandbox::rules::{Entry, List};
    const FLAGS: [(&str, List); 4] = [
        ("--sandbox-allow-read", List::AllowRead),
        ("--sandbox-deny-read", List::DenyRead),
        ("--sandbox-allow-write", List::AllowWrite),
        ("--sandbox-deny-write", List::DenyWrite),
    ];
    let names = FLAGS.map(|(flag, _)| flag);
    let taken = take_valued(args, &names, |flag, word| {
        let Some(path) = word.filter(|path| !path.trim().is_empty()) else {
            return Err(t!(cli_sandbox_flag_needs_a_path, flag = flag));
        };
        let list = FLAGS
            .iter()
            .find(|(name, _)| *name == flag)
            .map(|(_, list)| *list);
        let entry = Entry {
            path: path.to_string(),
            by: None,
            pinned: false,
            from_a_checkout: false,
        };
        Ok((list, entry))
    })?;
    let mut lists = bravebot_sandbox::rules::Lists::default();
    for (list, entry) in taken {
        match list {
            Some(List::AllowRead) => lists.allow_read.push(entry),
            Some(List::DenyRead) => lists.deny_read.push(entry),
            Some(List::AllowWrite) => lists.allow_write.push(entry),
            Some(List::DenyWrite) => lists.deny_write.push(entry),
            None => {}
        }
    }
    Ok(lists)
}

/// Every tool name `--tools` may name: the ones a turn is offered, wherever a surface offers them,
/// and the `advisor`, `message_session` and `propose_plan` a session may add.
pub(crate) fn nameable_tools() -> Vec<String> {
    use bravebot_agent::tools::{Running, Scheduling, available};
    let mut names: Vec<String> = [Scheduling::ArrangingALook, Scheduling::PacingALoop]
        .into_iter()
        .flat_map(|scheduling| {
            available(
                scheduling,
                bravebot_agent::watch::Arming::Allowed { free: 1 },
                bravebot_agent::exec::Deadlines::BUILT_IN,
                Running::Offered,
            )
        })
        .map(|tool| tool.function.name)
        .collect();
    names.push("advisor".to_string());
    names.push("message_session".to_string());
    names.push("work_items".to_string());
    names.push("wait_for_message".to_string());
    names.push("need_input".to_string());
    names.push("propose_plan".to_string());
    names.push("remember".to_string());
    names.push("remember_ctr".to_string());
    names.push("propose_rule".to_string());
    names.push("set_link".to_string());
    names.push("recall".to_string());
    names.sort();
    names.dedup();
    names
}

/// Take `--tools <a,b,c>` and `--no-shell` out of the arguments, answering with what they limit.
///
/// Removed before dispatch for the reason `--incognito` is: every way of starting builds the same
/// list of tools. A name that is no tool is refused with the ones that are, since a typo read as
/// "offer nothing of that" would leave a run holding a smaller set than its author thought and say
/// nothing, and a list that names nothing is refused for the reason a blank `--model` is. Given
/// twice, `--tools` takes the last list. The arguments are rewritten only once the scan has
/// succeeded.
pub(crate) fn take_tool_limit(
    args: &mut Vec<String>,
) -> Result<bravebot_core::tool_set::Limit, String> {
    let lists = take_valued(args, &["--tools"], |_, word| {
        let Some(list) = word.filter(|list| !list.trim().is_empty()) else {
            return Err(t!(cli_tools_needs_a_list).to_string());
        };
        let known = nameable_tools();
        let mut named = Vec::new();
        for name in list.split(',').map(str::trim) {
            if !known.iter().any(|tool| tool == name) {
                return Err(t!(cli_tools_unknown, name = name, known = known.join(", ")));
            }
            named.push(name.to_string());
        }
        Ok(named)
    })?;
    // After the list, so that `--tools --no-shell` still names `--no-shell` as the unknown tool it
    // was taken for, and not as a list that is missing.
    let no_shell = take_flag(args, "--no-shell");
    Ok(bravebot_core::tool_set::Limit {
        no_shell,
        only: lists.into_iter().last(),
    })
}

/// Why the tool limit cannot go with the command line's first argument, or `None` where it can.
///
/// The commands that start no session and no task offer no tools, so the flags would be taken and do
/// nothing. Refused rather than ignored, for the reason CLI-13 gives about a settings file.
pub(crate) fn without_a_tool_set_to_limit(first: &str) -> Option<String> {
    // CLI-26 lists the commands without `bug-report`, where CLI-19 names it, so it is left out here.
    starts_neither_a_session_nor_a_task(first)
        .filter(|command| *command != "bug-report")
        .map(|command| t!(cli_tools_not_for_a_command, command = command))
}

/// Whether a result object was asked for, read straight off the command line.
///
/// Only for the case where the parse failed, which is the one moment the parsed invocation cannot
/// answer. `--input-format lines` is a `--json-stream` run (CLI-36), so it asks for one too.
pub(crate) fn wants_json(args: &[String]) -> bool {
    args.iter()
        .any(|arg| arg == "--json" || arg == "--json-stream")
        || args
            .windows(2)
            .any(|pair| pair[0] == "--input-format" && pair[1] == "lines")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(typed: &[&str]) -> Vec<String> {
        typed.iter().map(|word| word.to_string()).collect()
    }

    /// DELEGATE-72: `--tools` may name `need_input`, so a run limited to a list may keep it for
    /// its delegates. The regression it rejects: the name refused as no tool.
    #[test]
    fn tools_may_name_need_input() {
        let mut args = words(&["--tools", "spawn_agent,job_output,need_input", "-p", "x"]);
        let limit = take_tool_limit(&mut args).unwrap_or_default();
        assert!(
            limit
                .only
                .is_some_and(|only| only.iter().any(|name| name == "need_input")),
            "--tools refused need_input"
        );
    }

    /// LAYER-3: the file a refused mode was asked in can be a checkout's, so the refusal draws it,
    /// and the managed file's path with it. The regression it rejects: either printed as it is.
    #[test]
    fn the_files_a_refused_sandbox_mode_names_are_drawn() {
        use bravebot_config::sandbox::{Floor, Refused};
        let hostile = "/x\u{1b}[2J\u{202e}/settings.json";
        for (asked_in, because) in [
            (Some(PathBuf::from(hostile)), Floor::Mode),
            (Some(PathBuf::from(hostile)), Floor::Network),
            (None, Floor::Mode),
            (None, Floor::Network),
        ] {
            let said = sandbox_refusal(&Refused {
                asked: SandboxMode::Off,
                asked_in,
                pinned: SandboxMode::WorkspaceWrite,
                pinned_in: PathBuf::from(hostile),
                because,
            });

            assert!(!said.contains('\u{1b}'), "{said:?}");
            assert!(!said.contains('\u{202e}'), "{said:?}");
            assert!(said.contains("\u{2039}U+202E\u{203A}"), "{said:?}");
        }
    }

    #[test]
    fn a_refused_value_leaves_the_arguments_as_they_were_typed() {
        let mut args = words(&["-p", "--a", "one", "task", "--a", "", "--b", "two"]);
        let typed = args.clone();
        let refused = take_valued(&mut args, &["--a", "--b"], |_, word| match word {
            Some("") => Err("blank".to_string()),
            Some(word) => Ok(word.to_string()),
            None => Err("none".to_string()),
        });
        assert_eq!(refused, Err("blank".to_string()));
        assert_eq!(args, typed);
    }

    #[test]
    fn every_listed_flag_is_taken_with_its_value_in_the_order_typed() {
        let mut args = words(&["x", "--a", "1", "y", "--b", "2", "--a", "3", "z"]);
        let taken = take_valued(&mut args, &["--a", "--b"], |flag, word| {
            Ok((flag.to_string(), word.map(str::to_string)))
        })
        .unwrap();
        let pair = |flag: &str, value: &str| (flag.to_string(), Some(value.to_string()));
        assert_eq!(
            taken,
            [pair("--a", "1"), pair("--b", "2"), pair("--a", "3")]
        );
        assert_eq!(args, words(&["x", "y", "z"]));
    }

    #[test]
    fn a_listed_flag_given_as_anothers_value_is_a_value_and_not_taken() {
        let mut args = words(&["--a", "--b", "--b", "two"]);
        let taken = take_valued(&mut args, &["--a", "--b"], |flag, word| {
            Ok(format!("{flag}={}", word.unwrap_or("")))
        })
        .unwrap();
        assert_eq!(taken, ["--a=--b", "--b=two"]);
        assert!(args.is_empty());
    }

    #[test]
    fn a_flag_ending_the_line_reaches_the_closure_with_no_word() {
        let mut args = words(&["go", "--a"]);
        let taken = take_valued(&mut args, &["--a"], |_, word| Ok(word.is_none())).unwrap();
        assert_eq!(taken, [true]);
        assert_eq!(args, words(&["go"]));
    }

    #[test]
    fn the_flag_is_taken_by_its_whole_spelling_and_repeats_are_one_flag() {
        let mut args = words(&["--safe-mode", "--safe", "--safe", "x"]);
        assert!(take_flag(&mut args, SAFE));
        assert_eq!(args, words(&["--safe-mode", "x"]));
        assert!(!take_flag(&mut args, SAFE));
    }

    #[test]
    fn the_destination_word_is_an_add_word_and_not_a_flag_main_takes_or_a_run_starts_with() {
        // `--deliver-to` is read by `schedule add` from the words after `add`. It is not
        // a flag that opens a one-shot run, so a line that leads with it starts nothing, and
        // `main` does not take it out of the arguments ahead of the command. The wrong
        // implementation lists it among TASK_FLAGS, which would make it a flag a run is started with.
        let word = bravebot_schedule::DELIVER_TO_WORD;
        assert!(!TASK_FLAGS.contains(&word));
        assert!(!is_a_one_shot(&words(&[word, "/bin/cat"]), false));
        assert!(starts_neither_a_session_nor_a_task(word).is_none());
        for taken in [ACCEPT_EDITS, SKIP_PERMISSIONS, AUTO] {
            assert_ne!(taken, word);
        }
    }

    /// QUARANTINE-7: the flag is refused beside every way of carrying on a session that exists, so
    /// a resume never reads it (QUARANTINE-2), and beside a command that starts no session. Rejects:
    /// a flag taken and ignored beside them, and a refusal that leaves out the flag or the way.
    #[test]
    fn the_disable_quarantine_flag_is_refused_beside_a_resume_and_a_command_that_starts_no_session()
    {
        let open = Managed::default();
        for (typed, named) in [
            (&["--resume", "abc"][..], "--resume"),
            (&["-r", "abc"][..], "-r"),
            (&["--continue"][..], "--continue"),
            (&["-c", "more"][..], "-c"),
            (&["--fork"][..], "--fork"),
            (&["--from-pr", "1"][..], "--from-pr"),
            (&["-p", "task", "--continue"][..], "--continue"),
            (&["--model", "m", "-r", "abc"][..], "-r"),
            (&["acp"][..], "acp"),
            (&["doctor"][..], "doctor"),
            (&["sessions", "ls"][..], "sessions"),
        ] {
            let said = disable_quarantine_refusal(&words(typed), &open);
            assert!(said.is_some(), "{typed:?} was not refused");
            let said = said.unwrap_or_default();
            assert!(said.contains(DISABLE_QUARANTINE), "{said:?}");
            assert!(said.contains(named), "{said:?} does not name {named}");
        }
        for typed in [
            &[][..],
            &["-p", "task"][..],
            &["--plain"][..],
            &["-i"][..],
            &["fix the bug"][..],
            &["--model", "m", "-p", "resume the work"][..],
        ] {
            assert_eq!(
                disable_quarantine_refusal(&words(typed), &open),
                None,
                "{typed:?}"
            );
        }
    }

    /// QUARANTINE-7: where the managed file pins quarantine on the flag is refused, naming the flag
    /// and the file, and a managed file that does not pin it, or says `false`, refuses nothing.
    /// Rejects: a flag silently ignored under the pin, and one refused under a file that pins nothing.
    #[test]
    fn the_disable_quarantine_flag_is_refused_under_a_managed_pin_naming_the_file() {
        let pinned =
            crate::test_support::pin_file("quarantine-pin", r#"{"quarantine": {"enabled": true}}"#);
        let said = disable_quarantine_refusal(&words(&["-p", "task"]), &pinned);
        assert!(said.is_some(), "the pin did not refuse the flag");
        let said = said.unwrap_or_default();
        assert!(said.contains(DISABLE_QUARANTINE), "{said:?}");
        let file = pinned.path().map(|path| path.display().to_string());
        assert!(
            file.is_some_and(|file| said.contains(&file)),
            "{said:?} does not name the managed file"
        );
        for text in [
            r#"{"quarantine": {"enabled": false}}"#,
            r#"{"sandbox": {"mode": "strict"}}"#,
        ] {
            let other = crate::test_support::pin_file("quarantine-no-pin", text);
            assert_eq!(
                disable_quarantine_refusal(&words(&["-p", "task"]), &other),
                None,
                "{text}"
            );
        }
    }

    #[test]
    fn exactly_the_nineteen_commands_that_start_no_session_are_named() {
        for command in NON_SESSION_COMMANDS {
            assert_eq!(starts_neither_a_session_nor_a_task(command), Some(command));
        }
        assert_eq!(NON_SESSION_COMMANDS.len(), 19);
        for other in ["", "-p", "--resume", "resume", "Doctor", "doctor "] {
            assert_eq!(
                starts_neither_a_session_nor_a_task(other),
                None,
                "{other:?}"
            );
        }
    }
}

#[cfg(test)]
mod layout_tests;
