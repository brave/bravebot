//! `bravebot mcp`: declaring an MCP server, approving a declaration (SERVERS-3), requesting one in a
//! settings file (SERVERS-2), and forgetting the standing answers given in a project.
//!
//! What this writes is the files [`bravebot_config::mcp`] reads and the `mcp.request` list of the
//! settings file `-s` names, and the one question it asks is whether the person approves a
//! declaration they were just shown. Nothing here starts a server or offers one to a session.
//!
//! Typing `add` is not the approval. The line a person typed says what to run; the answer to the
//! question says they read what it resolved to, and only that answer is recorded. Where nobody can
//! be asked, the declaration is written and left unapproved, which is LAYER-1's rule for this crate:
//! an effect nobody could be asked about is refused rather than applied unseen.

use crate::exit::{Ending, fail};
use crate::progress::{printable, printable_path};
pub(crate) use bravebot_agent::mcp::{shown, unreadable};
use bravebot_agent::plugin_servers::{self, Listed, PluginServers};
use bravebot_agent::servers::{Foreseen, OwnHome, plugin_problem, stopped_note};
pub(crate) use bravebot_agent::servers::{
    Home, Person, applies_line, choices_line, covered_line, drawn, event_senders_line, indent,
    no_state_directory, problem, say,
};
use bravebot_config::Managed;
use bravebot_config::import::{Destination, Unwritable};
use bravebot_config::mcp::{
    self, ApplyArguments, Approvals, ChoiceArguments, CoveredTools, Declaration, Declarations,
    Entry, Field, Problem, Projects, Standing, Timeouts, Unreadable,
};
use bravebot_i18n::t;
use std::collections::BTreeMap;
use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// How a command ended, where it did not end done.
pub(crate) type Stopped = (Ending, String);

/// A session started in the directory this runs in: what SERVERS-14's request, grant and standing
/// answers are read against.
pub(crate) struct Here {
    /// The project such a session takes, with its links followed as its workspace follows them.
    pub(crate) project: PathBuf,
    /// Each alias its settings request, with the file that requested it.
    pub(crate) requested: Vec<(PathBuf, String)>,
}

impl Here {
    /// A session started here, requesting what `settings` request.
    pub(crate) fn current(settings: &bravebot_config::Settings) -> Result<Self, Stopped> {
        Ok(Self {
            project: project(None)?,
            requested: settings
                .mcp_requested()
                .map(|(file, alias)| (file.to_path_buf(), alias.to_string()))
                .collect(),
        })
    }
}

/// The directory this runs in, which is the checkout a `local` or `project` request is written
/// into, or why it could not be read.
type Cwd<'a> = Result<&'a Path, &'a str>;

/// Run `bravebot mcp <command>`.
pub fn command(args: &[String]) -> ExitCode {
    let home = Home {
        directory: bravebot_agent::home::directory(),
        writable: bravebot_agent::home::writable().is_some(),
    };
    // Both ends, for the reason a one-shot run's plan asks for both: a question written into a
    // redirected stdout is one nobody read, and a pipe on stdin would be answering for them.
    let present = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    let mut person = Person {
        answers: std::io::stdin().lock(),
        screen: std::io::stdout().lock(),
        present,
    };
    // The directory the settings reader takes a checkout's layers from, and for the same reason
    // not an ancestor of it: a request written anywhere else is one no session here reads.
    let cwd = std::env::current_dir().map_err(|error| error.to_string());
    let cwd = cwd.as_deref().map_err(String::as_str);
    let here = || Here::current(&bravebot_config::Settings::load());
    match run(args, cwd, &home, &Managed::load(), &here, &mut person) {
        Ok(()) => ExitCode::SUCCESS,
        Err((ending, message)) => fail(ending, message),
    }
}

/// `managed` is the machine's layer, read only to say which servers it keeps from starting
/// (SERVERS-12). `here` is read only by `list`, which is the one command reporting on a session.
fn run<R: BufRead, W: Write>(
    args: &[String],
    cwd: Cwd<'_>,
    home: &Home,
    managed: &Managed,
    here: &dyn Fn() -> Result<Here, Stopped>,
    person: &mut Person<R, W>,
) -> Result<(), Stopped> {
    let Some((command, rest)) = args.split_first() else {
        return Err(refused_with_the_forms(t!(mcp_needs_a_command).to_string()));
    };
    match command.as_str() {
        "add" => add(rest, cwd, home, managed, person),
        "enable" => enable(rest, cwd, home, managed, person),
        "disable" => disable(rest, cwd, home, person),
        "get" => get(one_alias(command, rest)?, home, managed, person),
        "list" => match rest.first() {
            None => list(home, managed, here, person),
            Some(extra) => Err(unexpected(command, extra)),
        },
        "approve" => approve(one_alias(command, rest)?, home, person),
        "auth" => crate::mcp_auth::auth(
            one_alias(command, rest)?,
            home,
            &crate::mcp_auth::Terminal,
            person,
        ),
        "remove" => remove(one_alias(command, rest)?, home, person),
        "forget" => match rest {
            [] => forget(None, home, person),
            [path] => forget(Some(path), home, person),
            [_, extra, ..] => Err(unexpected(command, extra)),
        },
        other => Err(refused_with_the_forms(t!(
            mcp_unknown_command,
            command = shown(other)
        ))),
    }
}

/// A host or an address a server published, as a person is shown it: each control character and
/// character that draws as nothing written out, and the whole put in quotes where it is not plain,
/// as [`shown`] draws a word. The server wrote it, so it is drawn and never trusted to be one line.
pub(crate) fn drawn_host(address: &str) -> String {
    shown(&printable(address))
}

/// A refusal of the command itself, with every form it could have taken under it.
fn refused_with_the_forms(message: String) -> Stopped {
    let mut said = message;
    said.push('\n');
    said.push_str(t!(mcp_forms_heading));
    for form in [
        "bravebot mcp add <alias> [-s <scope>] [-e|--env <name>[=<value>]...]... [--dir <path>] [--allowed-hosts <list>] [--tools <list>] [--exclude-tools <list>] [--ask-every-call] [--choice <tool>:<argument>]... [--apply <tool>:<argument>=<kind>]... [--plan-covers <tool>]... [--event-sender <name>]... [--openshell <image>] [--provider <name>=<host>[,<host>...]]... [--stdio] -- <program> [args...]",
        "bravebot mcp add <alias> [-s <scope>] [--tools <list>] [--exclude-tools <list>] [--ask-every-call] --http <url> [--bearer-env <name>] [--header-env <header>=<name>...] [--oauth-scope <scope>...]",
        "bravebot mcp enable <alias> [-s <scope>]",
        "bravebot mcp disable <alias> [-s <scope>]",
        "bravebot mcp get <alias>",
        "bravebot mcp list",
        "bravebot mcp approve <alias>",
        "bravebot mcp auth <alias>",
        "bravebot mcp remove <alias>",
        "bravebot mcp forget [path]",
    ] {
        said.push_str("\n  ");
        said.push_str(form);
    }
    (Ending::Argument, said)
}

fn unexpected(command: &str, argument: &str) -> Stopped {
    (
        Ending::Argument,
        t!(
            mcp_unexpected_argument,
            command = command,
            argument = shown(argument)
        ),
    )
}

/// The one alias `get`, `approve` and `remove` take.
///
/// Not checked against [`mcp::is_alias`]: an entry in the file under an alias that is not one is
/// still an entry somebody has to be able to read and remove, and it is found by what it is spelled.
fn one_alias<'a>(command: &str, rest: &'a [String]) -> Result<&'a str, Stopped> {
    match rest {
        [alias] => Ok(alias),
        [] => Err((Ending::Argument, t!(mcp_needs_an_alias, command = command))),
        [_, extra, ..] => Err(unexpected(command, extra)),
    }
}

/// Declare a server, ask whether it is approved, and on a yes request it in the settings file `-s`
/// names, so the declaration a person just typed is one the next session in that scope starts.
fn add<R: BufRead, W: Write>(
    rest: &[String],
    cwd: Cwd<'_>,
    home: &Home,
    managed: &Managed,
    person: &mut Person<R, W>,
) -> Result<(), Stopped> {
    let mut scope = None;
    let (start, alias, flags) = alias_and_flags(rest, &mut scope)?;
    let not_added = |found: Problem| {
        (
            Ending::Argument,
            t!(
                mcp_not_added,
                alias = shown(alias),
                problem = problem(&found)
            ),
        )
    };
    let declaration = declared(flags, start + 1, &mut scope).map_err(|refusal| match refusal {
        Refusal::Said(stopped) => stopped,
        Refusal::Problem(found) => not_added(found),
    })?;
    let scope = scope.unwrap_or(Scope::Local);
    let declaration = pinning(declaration, person)?;

    let directory = writable(home, "add")?;
    let declaration =
        bravebot_agent::servers::with_reads(declaration, directory, &|name| std::env::var_os(name))
            .map_err(not_added)?;
    // The files its arguments name are granted only now, so a server in a sandbox, which is given
    // none, is checked again.
    shares_nothing(&declaration).map_err(argument)?;
    let mut declarations = read(directory)?;
    // Read before anything is written, so a settings file the request cannot go in stops the
    // declaration too rather than leaving half of what was typed done.
    let mut settings = settings(scope, cwd, directory)?;
    let requested = requested(&mut settings, alias)?;
    let before = declarations
        .get(alias)
        .and_then(|entry| entry.declaration.ok());
    let mut approvals = Approvals::read(directory);
    // A digest written with no alias beside it takes the alias it resolves to now, before the
    // declaration it approved is replaced and nothing would say this alias changed.
    approvals.keep_only(&declarations);
    declarations.insert(alias, &declaration);
    save(directory, &declarations, &mut approvals)?;
    let path = mcp::declarations_file(directory);
    say(
        person,
        t!(
            mcp_declared,
            alias = shown(alias),
            path = printable_path(&path)
        ),
    );

    let changed = before
        .map(|before| before.changes(&declaration))
        .unwrap_or_default();
    match ask(alias, &declaration, &changed, &approvals, person) {
        Asked::Already => say(person, already(alias, &declaration)),
        Asked::Yes => {
            record(
                directory,
                &declarations,
                &mut approvals,
                alias,
                &declaration,
            )?;
            say(person, recorded(alias, &declaration));
        }
        Asked::No | Asked::Nobody if requested => {
            say(person, still_requested(&settings, alias));
            return Ok(());
        }
        Asked::No => {
            let command = enable_command(alias, scope);
            say(
                person,
                t!(
                    mcp_declared_not_enabled,
                    alias = shown(alias),
                    command = command
                ),
            );
            return Ok(());
        }
        Asked::Nobody => {
            let command = enable_command(alias, scope);
            say(
                person,
                t!(mcp_nobody_asked, alias = shown(alias), command = command),
            );
            return Ok(());
        }
    }
    enabled(&settings, directory, alias, requested, "add", person)?;
    kept_from_starting(managed, alias, &declaration, person);
    Ok(())
}

/// The words `add` takes before its flags: the `-s` options that precede the alias, which are read
/// into `scope`, then the alias, checked as a name, and the flags after it. Also how many words
/// precede the alias, so a stray word is named by its place in what was typed.
fn alias_and_flags<'a>(
    rest: &'a [String],
    scope: &mut Option<Scope>,
) -> Result<(usize, &'a String, &'a [String]), Stopped> {
    // Before the alias as well as among the flags after it, since Claude Code's own examples put
    // its options first.
    let mut start = 0;
    while matches!(rest.get(start).map(String::as_str), Some("-s" | "--scope")) {
        take_scope(rest.get(start + 1), scope)?;
        start += 2;
    }
    let Some((alias, flags)) = rest[start..].split_first() else {
        return Err((Ending::Argument, t!(mcp_needs_an_alias, command = "add")));
    };
    // Refused as Claude Code refuses it, and without repeating the word, which may hold a value.
    if alias.starts_with("-e") || alias.starts_with("--env") {
        return Err(argument(t!(mcp_env_after_the_alias)));
    }
    if !mcp::is_alias(alias) {
        let said = match may_be_a_value(alias) {
            true => t!(mcp_not_an_alias_unshown, position = (start + 1) as i64),
            false => t!(mcp_not_an_alias, alias = shown(alias)),
        };
        return Err((Ending::Argument, said));
    }
    Ok((start, alias, flags))
}

/// `declaration` with the image it runs in pinned to the digest its registry gives it now, where it
/// runs in OpenShell and the image was named by a tag; refused, before anything is written, where
/// the registry cannot say.
fn pinning<R, W: Write>(
    declaration: Declaration,
    person: &mut Person<R, W>,
) -> Result<Declaration, Stopped> {
    let mcp::Backend::OpenShell { image } = declaration.backend() else {
        return Ok(declaration);
    };
    let image = image.clone();
    if bravebot_agent::images::Reference::parse(&image)
        .is_some_and(|reference| reference.digest.is_some())
    {
        return Ok(declaration);
    }
    say(person, t!(mcp_image_pinning, image = &image));
    let refused = |reason: String| {
        (
            Ending::Argument,
            t!(mcp_image_unpinned, image = &image, reason = reason),
        )
    };
    let pinned = match bravebot_agent::images::pinned(&image) {
        Ok(pinned) => pinned,
        Err(bravebot_agent::images::Unpinned::NotAReference) => {
            return Err(refused(t!(mcp_image_not_a_reference).to_string()));
        }
        Err(bravebot_agent::images::Unpinned::Refused(status)) => {
            return Err(refused(t!(mcp_image_refused, status = status).to_string()));
        }
        Err(bravebot_agent::images::Unpinned::Unreachable(reason)) => {
            return Err(refused(printable(&reason)));
        }
    };
    say(person, t!(mcp_image_pinned, image = &pinned));
    declaration
        .running_in(mcp::Backend::OpenShell { image: pinned })
        .map_err(|found| refused(problem(&found)))
}

/// Why a command line did not make a declaration.
enum Refusal {
    /// The flags themselves were wrong, and this is what to say.
    Said(Stopped),
    /// The flags were read, and what they spelled is not a declaration.
    Problem(Problem),
}

impl From<Stopped> for Refusal {
    fn from(stopped: Stopped) -> Self {
        Self::Said(stopped)
    }
}

/// The declaration `add`'s flags spell, checked exactly as an entry in the file is.
///
/// Everything after a bare `--`, or after `--stdio --`, is the program and its arguments, as words
/// and never as a line, so a flag of this command written after it is an argument of the server's.
/// A `-s` before it is read into `scope`. `before` is how many words after `add` precede `flags`,
/// so a stray word is named by its place in what was typed.
///
/// `-e` and `--env` take every word up to the next flag, as Claude Code's do, and `--env=` or `-e`
/// joined to its word takes that word alone.
fn declared(
    flags: &[String],
    before: usize,
    scope: &mut Option<Scope>,
) -> Result<Declaration, Refusal> {
    let mut typed = Typed::default();
    let mut index = 0;
    while index < flags.len() {
        let flag = flags[index].as_str();
        let value = flags.get(index + 1);
        let position = |at: usize| (before + at + 1) as i64;
        // A flag with a joined form is split at its first `=`. Any other word is left whole, so
        // `--dir=/x` and `--=x` are unknown options and not `--dir` and the program flag.
        let (name, inline) = match flag.split_once('=') {
            Some((name, inline)) if JOINED.contains(&name) => (name, Some(inline)),
            _ => (flag, None),
        };
        let mut taken = if inline.is_some() { 1 } else { 2 };
        match name {
            "-e" | "--env" => match inline {
                Some(word) => {
                    if word.is_empty() {
                        return Err(argument(t!(mcp_env_needs_a_name)).into());
                    }
                    given(
                        word,
                        true,
                        position(index),
                        &mut typed.variables,
                        &mut typed.env,
                    )?;
                }
                None => {
                    let run = run_after(flags, index);
                    if run == 0 {
                        return Err(argument(t!(mcp_env_needs_a_name)).into());
                    }
                    for (at, word) in flags.iter().enumerate().skip(index + 1).take(run) {
                        given(
                            word,
                            run == 1,
                            position(at),
                            &mut typed.variables,
                            &mut typed.env,
                        )?;
                    }
                    taken = 1 + run;
                }
            },
            joined if joined.starts_with("-e") => {
                let word = joined.strip_prefix("-e").unwrap_or_default();
                given(
                    word,
                    true,
                    position(index),
                    &mut typed.variables,
                    &mut typed.env,
                )?;
                taken = 1;
            }
            "--dir" => {
                let path = value.ok_or_else(|| argument(t!(mcp_dir_needs_a_path)))?;
                typed.directory = Some(place(path)?);
            }
            "--tools" => {
                taken = word_list(flags, index, inline, &mut typed.tools, || {
                    argument(t!(mcp_tools_needs_a_list))
                })?;
            }
            "--exclude-tools" => {
                taken = word_list(flags, index, inline, &mut typed.exclude_tools, || {
                    argument(t!(mcp_exclude_tools_needs_a_list))
                })?;
            }
            "--allowed-hosts" => {
                // A spaced word starting with `-` is the next flag, and a joined one is a list.
                let word = inline.or_else(|| {
                    value
                        .map(String::as_str)
                        .filter(|word| !word.starts_with('-'))
                });
                let Some(word) = word else {
                    return Err(argument(t!(mcp_allowed_hosts_needs_a_list)).into());
                };
                typed.allowed_hosts = Some(hosts_in(word)?);
            }
            "--ask-every-call" => {
                typed.ask_every_call = true;
                taken = 1;
            }
            "--openshell" => {
                // A spaced image starting with `-` is the next flag, and an empty one is refused
                // by the declaration. A joined image is refused here where it is empty.
                let image = match inline {
                    Some(image) => Some(image).filter(|image| !image.is_empty()),
                    None => value
                        .map(String::as_str)
                        .filter(|word| !word.starts_with('-')),
                };
                let Some(image) = image else {
                    return Err(argument(t!(mcp_openshell_needs_an_image)).into());
                };
                typed.openshell = Some(image.to_string());
            }
            "--provider" => {
                // A spaced word starting with `-` is the next flag, as for `--allowed-hosts`.
                let pair = inline.or_else(|| {
                    value
                        .map(String::as_str)
                        .filter(|word| !word.starts_with('-'))
                });
                typed.providers.push(provider_in(pair)?);
            }
            "--choice" => {
                let pair = inline
                    .or(value.map(String::as_str))
                    .ok_or_else(|| argument(t!(mcp_choice_needs_a_pair)))?;
                choose(pair, &mut typed.choices)?;
            }
            "--apply" => {
                let named = inline
                    .or(value.map(String::as_str))
                    .ok_or_else(|| argument(t!(mcp_apply_needs_a_kind)))?;
                apply(named, &mut typed.applies)?;
            }
            "--plan-covers" => {
                let tool = inline
                    .or(value.map(String::as_str))
                    .ok_or_else(|| argument(t!(mcp_plan_covers_needs_a_tool)))?;
                typed.covered.insert(tool.to_string());
            }
            "--event-sender" => {
                // Repeatable, one sender a flag. A spaced word starting with `-` is the next flag.
                let sender = inline.or_else(|| {
                    value
                        .map(String::as_str)
                        .filter(|word| !word.starts_with('-'))
                });
                let Some(sender) = sender.filter(|sender| !sender.is_empty()) else {
                    return Err(argument(t!(mcp_event_sender_needs_a_name)).into());
                };
                typed.event_senders.push(sender.to_string());
            }
            "--startup-timeout" => {
                typed.startup = Some(seconds(value, Timeouts::STARTUP_KEY)?);
            }
            "--tool-timeout" => {
                typed.tool = Some(seconds(value, Timeouts::TOOL_KEY)?);
            }
            "--bearer-env" => {
                let name = inline
                    .or(value.map(String::as_str))
                    .ok_or_else(|| argument(t!(mcp_bearer_env_needs_a_name)))?;
                // A joined name is refused where it is empty. A spaced one is refused by the
                // declaration, after the check that there is one only.
                if inline.is_some() && name.is_empty() {
                    return Err(argument(t!(mcp_bearer_env_needs_a_name)).into());
                }
                if typed.bearer_env.is_some() {
                    return Err(Refusal::Problem(Problem::Twice(name.to_string())));
                }
                typed.bearer_env = Some(name.to_string());
            }
            "--header-env" => {
                let pair = inline
                    .or(value.map(String::as_str))
                    .ok_or_else(|| argument(t!(mcp_header_env_needs_a_pair)))?;
                let (header, var) = pair
                    .split_once('=')
                    .ok_or_else(|| argument(t!(mcp_header_env_needs_a_pair)))?;
                if header.is_empty() || var.is_empty() {
                    return Err(argument(t!(mcp_header_env_needs_a_pair)).into());
                }
                if typed.env_http_headers.contains_key(header) {
                    return Err(Refusal::Problem(Problem::Twice(header.to_string())));
                }
                typed
                    .env_http_headers
                    .insert(header.to_string(), var.to_string());
            }
            "--http" => {
                let url = value.ok_or_else(|| argument(t!(mcp_http_needs_a_url)))?;
                if typed.transport.is_some() {
                    return Err(argument(t!(mcp_two_transports)).into());
                }
                typed.transport = Some(Transport::Http(url.clone()));
            }
            "--oauth-scope" => {
                taken = word_list(flags, index, inline, &mut typed.oauth_scopes, || {
                    argument(t!(mcp_oauth_scope_needs_a_scope))
                })?;
            }
            "--stdio" | "--" => {
                if typed.transport.is_some() {
                    return Err(argument(t!(mcp_two_transports)).into());
                }
                let program = match name {
                    "--" => index + 1,
                    _ if value.map(String::as_str) == Some("--") => index + 2,
                    _ => return Err(argument(t!(mcp_stdio_needs_a_program)).into()),
                };
                let argv = flags[program..].to_vec();
                if argv.is_empty() {
                    return Err(argument(t!(mcp_stdio_needs_a_program)).into());
                }
                typed.transport = Some(Transport::Stdio(argv));
                break;
            }
            "-s" | "--scope" => take_scope(value, scope)?,
            other if other.starts_with('-') => return Err(unknown_option(other).into()),
            // Named by its place and not by its text: a stray word here may be a value typed
            // where a flag was meant, as in `--dir /srv sk-live`.
            _ => {
                return Err(
                    argument(t!(mcp_add_stray_argument, position = position(index))).into(),
                );
            }
        }
        index += taken;
    }
    typed.declaration()
}

/// The flags that also take their value joined to them as `--flag=value`.
const JOINED: [&str; 13] = [
    "--env",
    "--tools",
    "--exclude-tools",
    "--allowed-hosts",
    "--openshell",
    "--provider",
    "--choice",
    "--apply",
    "--plan-covers",
    "--event-sender",
    "--bearer-env",
    "--header-env",
    "--oauth-scope",
];

/// What the flags of `add` have said so far, before the transport they name is checked.
#[derive(Default)]
struct Typed {
    variables: Vec<String>,
    env: BTreeMap<String, String>,
    env_http_headers: BTreeMap<String, String>,
    bearer_env: Option<String>,
    oauth_scopes: Vec<String>,
    directory: Option<String>,
    transport: Option<Transport>,
    startup: Option<u64>,
    tool: Option<u64>,
    tools: Vec<String>,
    exclude_tools: Vec<String>,
    allowed_hosts: Option<Vec<String>>,
    ask_every_call: bool,
    openshell: Option<String>,
    providers: Vec<mcp::Provider>,
    choices: ChoiceArguments,
    applies: ApplyArguments,
    covered: CoveredTools,
    event_senders: Vec<String>,
}

impl Typed {
    /// The declaration these flags spell: the transport they name, with only what that transport
    /// takes, and every part checked as an entry in the file is.
    fn declaration(self) -> Result<Declaration, Refusal> {
        let Self {
            mut variables,
            env,
            env_http_headers,
            bearer_env,
            oauth_scopes,
            directory,
            transport,
            startup,
            tool,
            tools,
            exclude_tools,
            allowed_hosts,
            ask_every_call,
            openshell,
            providers,
            choices,
            applies,
            covered,
            event_senders,
        } = self;
        let timeouts = Timeouts::new(startup, tool).map_err(Refusal::Problem)?;
        match transport {
            None => Err(argument(t!(mcp_needs_a_transport)).into()),
            Some(Transport::Stdio(argv)) => {
                if !env_http_headers.is_empty() || bearer_env.is_some() {
                    return Err(Refusal::Problem(Problem::Remote("env_http_headers")));
                }
                if !oauth_scopes.is_empty() {
                    return Err(Refusal::Problem(Problem::Remote("oauth_scopes")));
                }
                // A bare name is looked for only in the PATH a declaration gives it (SERVERS-10),
                // so one typed with neither would be a server that can never start. A program in
                // a sandbox is looked for in its image instead.
                if openshell.is_none()
                    && bravebot_agent::servers::is_a_bare_name(&argv[0])
                    && !env.contains_key("PATH")
                {
                    variables.push("PATH".to_string());
                }
                let backend = match openshell {
                    Some(image) => mcp::Backend::OpenShell { image },
                    None => mcp::Backend::Native,
                };
                let declaration = Declaration::stdio(argv, variables, directory)
                    .and_then(|declaration| declaration.running_in(backend))
                    .and_then(|declaration| declaration.storing(env))
                    .and_then(|declaration| declaration.hosting(allowed_hosts))
                    .and_then(|declaration| declaration.filtering(tools, exclude_tools))
                    .map(|declaration| declaration.asking_every_call(ask_every_call))
                    .and_then(|declaration| declaration.choosing(choices))
                    .and_then(|declaration| declaration.applying(applies))
                    .and_then(|declaration| declaration.marking_covered(covered))
                    .and_then(|declaration| declaration.handing_over_events_from(event_senders))
                    // After the backend and the hosts, which the token hosts are checked against.
                    .and_then(|declaration| declaration.providing(providers))
                    .map(|declaration| declaration.timing(timeouts))
                    .map_err(Refusal::Problem)?;
                shares_nothing(&declaration).map_err(argument)?;
                Ok(declaration)
            }
            Some(Transport::Http(_)) if !variables.is_empty() => {
                Err(Refusal::Problem(Problem::Remote("variables")))
            }
            Some(Transport::Http(_)) if !env.is_empty() => {
                Err(Refusal::Problem(Problem::Remote("env")))
            }
            Some(Transport::Http(_)) if directory.is_some() => {
                Err(Refusal::Problem(Problem::Remote("directory")))
            }
            Some(Transport::Http(_)) if !choices.is_empty() => {
                Err(Refusal::Problem(Problem::Remote("choice_arguments")))
            }
            Some(Transport::Http(_)) if openshell.is_some() => {
                Err(Refusal::Problem(Problem::Remote("backend")))
            }
            Some(Transport::Http(_)) if !applies.is_empty() => {
                Err(Refusal::Problem(Problem::Remote("apply_arguments")))
            }
            Some(Transport::Http(_)) if !covered.is_empty() => {
                Err(Refusal::Problem(Problem::Remote("covered_tools")))
            }
            Some(Transport::Http(_)) if !event_senders.is_empty() => {
                Err(Refusal::Problem(Problem::Remote("event_senders")))
            }
            Some(Transport::Http(_)) if !providers.is_empty() => {
                Err(Refusal::Problem(Problem::Remote("providers")))
            }
            Some(Transport::Http(url)) => Declaration::http(url)
                .and_then(|declaration| declaration.heading(env_http_headers, bearer_env))
                .and_then(|declaration| declaration.signing_in(oauth_scopes))
                .and_then(|declaration| declaration.hosting(allowed_hosts))
                .and_then(|declaration| declaration.filtering(tools, exclude_tools))
                .map(|declaration| declaration.asking_every_call(ask_every_call))
                .map(|declaration| declaration.timing(timeouts))
                .map_err(Refusal::Problem),
        }
    }
}

/// How many words after the flag at `index` come before the next word that starts with `-`.
fn run_after(flags: &[String], index: usize) -> usize {
    flags
        .iter()
        .skip(index + 1)
        .take_while(|word| !word.starts_with('-'))
        .count()
}

/// The names in a `--tools` or `--exclude-tools` flag, added to `into`, and how many words of
/// `flags` the flag took. Spaced, the flag takes every word up to the next flag; joined, it takes
/// the one word it was joined to. Each word is split at `,`, trimmed, and kept where it is not
/// blank. `needs` is the refusal where there is no word or no name in them.
fn word_list(
    flags: &[String],
    index: usize,
    inline: Option<&str>,
    into: &mut Vec<String>,
    needs: impl Fn() -> Stopped,
) -> Result<usize, Refusal> {
    let run = match inline {
        Some(_) => 0,
        None => run_after(flags, index),
    };
    if inline.is_none() && run == 0 {
        return Err(needs().into());
    }
    let before = into.len();
    let spaced = flags.iter().skip(index + 1).take(run).map(String::as_str);
    for word in inline.into_iter().chain(spaced) {
        for item in word.split(',') {
            let trimmed = item.trim();
            if !trimmed.is_empty() {
                into.push(trimmed.to_string());
            }
        }
    }
    if into.len() == before {
        return Err(needs().into());
    }
    Ok(1 + run)
}

/// The entries of a comma-separated list of hosts, where there is at least one. Each is checked as
/// a declaration's is.
fn hosts_in(word: &str) -> Result<Vec<String>, Refusal> {
    let entries: Vec<String> = word
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(str::to_string)
        .collect();
    match entries.is_empty() {
        true => Err(argument(t!(mcp_allowed_hosts_needs_a_list)).into()),
        false => Ok(entries),
    }
}

/// One `--provider` word, `<name>=<host>[,<host>...]`: a provider and its token hosts, where there is
/// a name and at least one host. Whether they are a name and hosts a declaration may hold is the
/// declaration's to check (SERVERS-31).
fn provider_in(pair: Option<&str>) -> Result<mcp::Provider, Refusal> {
    let needs = || Refusal::from(argument(t!(mcp_provider_needs_a_pair)));
    let (name, hosts) = pair
        .and_then(|pair| pair.split_once('='))
        .ok_or_else(needs)?;
    let hosts: Vec<String> = hosts
        .split(',')
        .map(str::trim)
        .filter(|host| !host.is_empty())
        .map(str::to_string)
        .collect();
    if name.is_empty() || hosts.is_empty() {
        return Err(needs());
    }
    Ok(mcp::Provider {
        name: name.to_string(),
        hosts,
    })
}

/// One `--choice` word, `<tool>:<argument>`, kept with the others. Whether the two are words a tool
/// may be offered under is the declaration's to check.
fn choose(pair: &str, choices: &mut ChoiceArguments) -> Result<(), Refusal> {
    let (tool, name) = pair
        .split_once(':')
        .filter(|(tool, name)| !tool.is_empty() && !name.is_empty())
        .ok_or_else(|| argument(t!(mcp_choice_needs_a_pair)))?;
    choices
        .entry(tool.to_string())
        .or_default()
        .insert(name.to_string());
    Ok(())
}

/// One `--apply` word, `<tool>:<argument>=<kind>`, kept with the others. Whether the names are
/// words a tool may be offered under, and the kind one of `entry`, `entries`, `new` or `row`, is the
/// declaration's to check.
fn apply(named: &str, applies: &mut ApplyArguments) -> Result<(), Refusal> {
    let (tool, rest) = named
        .split_once(':')
        .filter(|(tool, _)| !tool.is_empty())
        .ok_or_else(|| argument(t!(mcp_apply_needs_a_kind)))?;
    let (name, kind) = rest
        .split_once('=')
        .filter(|(name, kind)| !name.is_empty() && !kind.is_empty())
        .ok_or_else(|| argument(t!(mcp_apply_needs_a_kind)))?;
    applies
        .entry(tool.to_string())
        .or_default()
        .insert(name.to_string(), kind.to_string());
    Ok(())
}

/// The whole number of seconds a timeout flag was given, which is a problem named by the key the
/// file spells it with where there is none or it is not a number. Its range is the declaration's to
/// check.
fn seconds(word: Option<&String>, key: &'static str) -> Result<u64, Refusal> {
    word.and_then(|word| word.parse().ok())
        .ok_or(Refusal::Problem(Problem::Timeout(key)))
}

/// One word an `-e` took. `NAME=value` is stored, split at its first `=`. A name alone is a
/// variable read from the environment at launch, but only as the one word its `-e` took: in a run
/// of several, `-e TOKEN sk-live` would read as a variable and a stray value.
///
/// Anything else is named by its place and never repeated, since it may be a value.
fn given(
    word: &str,
    alone: bool,
    position: i64,
    variables: &mut Vec<String>,
    env: &mut BTreeMap<String, String>,
) -> Result<(), Refusal> {
    match word.split_once('=') {
        Some((name, value)) if mcp::is_variable_name(name) => {
            match env.insert(name.to_string(), value.to_string()) {
                None => Ok(()),
                Some(_) => Err(Refusal::Problem(Problem::Twice(name.to_string()))),
            }
        }
        None if alone && mcp::is_variable_name(word) => {
            if variables.iter().any(|name| name == word) {
                return Err(Refusal::Problem(Problem::Twice(word.to_string())));
            }
            variables.push(word.to_string());
            Ok(())
        }
        _ => Err(argument(t!(mcp_env_word_refused, position = position)).into()),
    }
}

/// Which transport the flags named, before the rest of the declaration is checked.
enum Transport {
    Stdio(Vec<String>),
    Http(String),
}

fn argument(message: impl std::fmt::Display) -> Stopped {
    (Ending::Argument, message.to_string())
}

/// Why a server declared for OpenShell would be refused by a session for what it shares of this
/// machine, by the session's own check and in its words. Nothing for any other server.
fn shares_nothing(declaration: &Declaration) -> Result<(), String> {
    match declaration.backend() {
        mcp::Backend::OpenShell { .. } => {
            bravebot_agent::servers::shared_with_openshell(declaration)
        }
        mcp::Backend::Native => Ok(()),
    }
}

/// A flag no form takes, shown up to its `=`, since `--env=NAME=value` and
/// `--http=https://user:pass@host` carry the very value SERVERS-10 never repeats.
fn unknown_option(typed: &str) -> Stopped {
    let flag = typed.split('=').next().unwrap_or(typed);
    argument(t!(cli_unknown_option, flag = shown(flag)))
}

/// Which settings file a request is written to, under the names Claude Code's `-s` gives its
/// three.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// `.bravebot/settings.local.json` in the directory this runs in, which is this person's own.
    Local,
    /// `.bravebot/settings.json` there, which whoever clones the checkout reads too.
    Project,
    /// `settings.json` in the state directory, which a session in any directory reads.
    User,
}

impl Scope {
    /// In the order the settings reader lays them over one another.
    const ALL: [Self; 3] = [Self::User, Self::Project, Self::Local];

    /// The file its request is kept in.
    fn file(self, cwd: Cwd<'_>, directory: &Path) -> Result<PathBuf, Stopped> {
        match self {
            Self::User => Ok(bravebot_config::user_settings_file(directory)),
            Self::Project => Ok(bravebot_config::project_settings_file(checkout(cwd)?)),
            Self::Local => Ok(bravebot_config::local_settings_file(checkout(cwd)?)),
        }
    }

    /// What names it on a command line after the alias, which for the default is nothing.
    fn flag(self) -> &'static str {
        match self {
            Self::Local => "",
            Self::Project => " -s project",
            Self::User => " -s user",
        }
    }
}

/// Read the value of a `-s` into `scope`, refusing a second one rather than letting the last win:
/// the two name different files, and writing whichever came last would be a guess at which was
/// meant.
fn take_scope(value: Option<&String>, scope: &mut Option<Scope>) -> Result<(), Stopped> {
    let value = value.ok_or_else(|| argument(t!(mcp_scope_needs_a_value)))?;
    if scope.is_some() {
        return Err(argument(t!(mcp_two_scopes)));
    }
    *scope = Some(match value.as_str() {
        "local" => Scope::Local,
        "project" => Scope::Project,
        "user" => Scope::User,
        other if may_be_a_value(other) => return Err(argument(t!(mcp_not_a_scope_unshown))),
        other => return Err(argument(t!(mcp_not_a_scope, scope = shown(other)))),
    });
    Ok(())
}

/// Whether a word a refusal would repeat may hold a value, as `NAME=value` and `-eNAME=value` do,
/// so that it is not repeated.
fn may_be_a_value(word: &str) -> bool {
    word.contains('=')
}

fn checkout(cwd: Cwd<'_>) -> Result<&Path, Stopped> {
    cwd.map_err(|error| {
        (
            Ending::Failed,
            t!(mcp_no_current_directory, error = printable(error)),
        )
    })
}

/// The directory `--dir` named, as the absolute path of the place it is.
///
/// Resolved here rather than written as typed, so the declaration and its digest name a place and
/// not a spelling that means somewhere else from the next directory a session starts in.
fn place(typed: &str) -> Result<String, Stopped> {
    let resolved = std::fs::canonicalize(typed)
        .ok()
        .filter(|path| path.is_dir())
        .ok_or_else(|| match may_be_a_value(typed) {
            true => argument(t!(mcp_dir_not_a_directory_unshown)),
            false => argument(t!(mcp_dir_not_a_directory, path = shown(typed))),
        })?;
    if let Some(repository) = bravebot_agent::servers::repository_holding(&resolved) {
        return Err(argument(bravebot_agent::servers::in_a_repository(
            &resolved,
            &repository,
        )));
    }
    resolved
        .into_os_string()
        .into_string()
        .map_err(|_| argument(t!(mcp_dir_not_text, path = shown(typed))))
}

fn get<R: BufRead, W: Write>(
    alias: &str,
    home: &Home,
    managed: &Managed,
    person: &mut Person<R, W>,
) -> Result<(), Stopped> {
    let (directory, declarations) = readable(home)?;
    let Some(directory) = directory else {
        return Err(not_declared(alias));
    };
    let Some(entry) = declarations.get(alias) else {
        return get_carried(alias, directory, home, managed, person);
    };
    let declaration = entry.declaration.map_err(|found| unusable(alias, &found))?;
    let path = mcp::declarations_file(directory);
    let digest = declaration.digest();
    say(
        person,
        t!(mcp_list_declared_in, path = printable_path(&path)),
    );
    for line in drawn(alias, &declaration, &digest.to_string()) {
        say(person, line);
    }
    let indent = indent(alias);
    match Approvals::read(directory).approves(&digest) {
        true => say(person, format!("{indent}{}", t!(mcp_approved))),
        false => say(
            person,
            format!(
                "{indent}{}",
                t!(mcp_unapproved_run_approve, alias = shown(alias))
            ),
        ),
    }
    if let Some(refused) = refused(managed, &declaration) {
        say(person, format!("{indent}{refused}"));
    }
    // A declaration in mcp.json under the same joined alias is the one a session uses. The plugin's
    // server of that name is not used, and the line below says so.
    if let Some(Listed::Server(server)) = PluginServers::read(directory).find(alias) {
        say(
            person,
            format!(
                "{indent}{}",
                t!(
                    servers_plugin_shadowed,
                    alias = shown(alias),
                    plugin = server.plugin.as_str()
                )
            ),
        );
    }
    for line in confinement_lines(alias, &declaration, home) {
        say(person, format!("{indent}{line}"));
    }
    Ok(())
}

/// `get` for a name `mcp.json` does not declare: the server of an installed plugin that carries it,
/// as a session would find it, or the plugin that is turned off (PLUGIN-11), or nothing.
///
/// What it says is read from the one decision a session makes about a plugin's server
/// ([`bravebot_agent::servers::held_by_plugin_server`]), for this one server. A person's yes to that
/// server at its first use in a session at a terminal is the only approval, and `bravebot mcp
/// approve` reads `mcp.json` only, so it is not offered. It reads the plugin's installed files, to
/// see that they are as installed, the approvals, and where a local server's program and working
/// directory are on disk. It does not start the server, ask or write.
fn get_carried<R: BufRead, W: Write>(
    alias: &str,
    directory: &Path,
    home: &Home,
    managed: &Managed,
    person: &mut Person<R, W>,
) -> Result<(), Stopped> {
    let carried = PluginServers::read(directory);
    let server = match carried.find(alias) {
        None => return Err(not_declared(alias)),
        Some(Listed::Disabled(plugin)) => {
            say(
                person,
                t!(
                    servers_plugin_disabled,
                    alias = shown(alias),
                    plugin = plugin
                ),
            );
            return Ok(());
        }
        Some(Listed::Server(server)) => server,
    };
    let held = bravebot_agent::servers::held_by_plugin_server(
        server,
        directory,
        bravebot_agent::servers::Asking::Person,
        managed,
    );
    say(
        person,
        t!(servers_carried_by, plugin = server.plugin.as_str()),
    );
    let (Ok(declaration), Some(digest)) = (&server.declaration, server.digest()) else {
        if let Some(stop) = held.stop {
            say(person, stopped_note(stop, &server.alias, &server.plugin));
            return Ok(());
        }
        return Err(match &server.declaration {
            Err(found) => unusable_server(server, found),
            Ok(_) => not_declared(alias),
        });
    };
    for line in drawn(alias, declaration, &digest.to_string()) {
        say(person, line);
    }
    let indent = indent(alias);
    match held.approved {
        true => say(person, format!("{indent}{}", t!(mcp_approved))),
        false => say(person, format!("{indent}{}", t!(mcp_unapproved_plugin))),
    }
    if let Some(stop) = held.stop {
        say(
            person,
            format!(
                "{indent}{}",
                stopped_note(stop, &server.alias, &server.plugin)
            ),
        );
    }
    if let Some(unstarted) = &held.unstarted {
        say(
            person,
            format!(
                "{indent}{}",
                t!(mcp_plugin_withheld, reason = plugin_unstarted(unstarted))
            ),
        );
    }
    for line in confinement_lines(alias, declaration, home) {
        say(person, format!("{indent}{line}"));
    }
    Ok(())
}

/// Why a session would not start a plugin's server that nobody has stopped, as a person reads it.
fn plugin_unstarted(unstarted: &bravebot_agent::servers::Unstarted) -> String {
    use bravebot_agent::servers::Unstarted;
    match unstarted {
        Unstarted::Unplanned(reason) | Unstarted::Refused(reason) => reason.clone(),
        Unstarted::Unconfined => t!(mcp_no_confinement_here).to_string(),
    }
}

/// `unusable` for a plugin's server.
fn unusable_server(server: &plugin_servers::Server, found: &Problem) -> Stopped {
    (
        Ending::Configuration,
        t!(
            mcp_unusable,
            alias = shown(&server.alias),
            problem = plugin_problem(server, found)
        ),
    )
}

/// What a session would confine `declaration` to, as the lines `get` ends with (SERVERS-20): the
/// policy [`bravebot_agent::servers::foreseen`] builds the way a launch does, in the words
/// `/status` uses for one that was started, or the sentence a launch would say for a server it does
/// not start. Nothing for a server reached over HTTP, which no session confines.
fn confinement_lines(alias: &str, declaration: &Declaration, home: &Home) -> Vec<String> {
    let hosts = bravebot_config::sandbox_network::settled().map(|settled| &settled.hosts);
    match bravebot_agent::servers::foreseen(
        alias,
        declaration,
        home,
        bravebot_config::run_network(),
        hosts,
        &|name| std::env::var_os(name),
    ) {
        Foreseen::Remote => Vec::new(),
        Foreseen::Unstarted(sentence) => vec![sentence],
        Foreseen::Confined { policy, home } => {
            let mut described = policy.described();
            if home == OwnHome::Throwaway {
                described.push((
                    t!(mcp_get_policy_home).to_string(),
                    t!(mcp_get_policy_home_throwaway).to_string(),
                ));
            }
            let width = described
                .iter()
                .map(|(label, _)| label.chars().count())
                .max()
                .unwrap_or(0);
            std::iter::once(t!(mcp_get_policy).to_string())
                .chain(
                    described
                        .into_iter()
                        .map(|(label, value)| format!("  {label:<width$}  {value}")),
                )
                .collect()
        }
    }
}

/// What `get` and `list` add for a server the managed layer keeps from starting, which is the line
/// that stops an approved server looking reachable when no session will start it (SERVERS-12,
/// SERVERS-14).
fn refused(managed: &Managed, declaration: &Declaration) -> Option<String> {
    bravebot_agent::servers::refused_declaration(managed, declaration, &|name| {
        std::env::var_os(name)
    })
    .map(|reason| t!(mcp_refused_by_managed, reason = reason))
}

/// SERVERS-14's `list`: [`report`] under the file it read and the directory it was read for.
fn list<R: BufRead, W: Write>(
    home: &Home,
    managed: &Managed,
    here: &dyn Fn() -> Result<Here, Stopped>,
    person: &mut Person<R, W>,
) -> Result<(), Stopped> {
    let (directory, declarations) = readable(home)?;
    let Some(directory) = directory else {
        say(person, no_state_directory());
        return Ok(());
    };
    let here = here()?;
    let path = printable_path(&mcp::declarations_file(directory));
    let (rows, unusable) = report(directory, &declarations, managed, &here);
    let (carried, carried_unusable) = carried(directory, &declarations, managed);
    match declarations.entries().is_empty() {
        true => say(person, t!(mcp_none_declared, path = &path)),
        false => say(person, t!(mcp_list_declared_in, path = &path)),
    }
    if !rows.is_empty() {
        say(
            person,
            t!(
                mcp_list_here,
                path = printable(&here.project.display().to_string())
            ),
        );
    }
    for row in rows.into_iter().chain(carried) {
        say(person, row);
    }
    let mut failures = Vec::new();
    if unusable > 0 {
        failures.push(t!(mcp_list_unusable, count = unusable, path = &path));
    }
    if carried_unusable > 0 {
        failures.push(t!(mcp_list_plugin_unusable, count = carried_unusable));
    }
    match failures.is_empty() {
        true => Ok(()),
        false => Err((Ending::Configuration, failures.join("\n"))),
    }
}

/// SERVERS-14's half in `doctor`: the rows `list` prints, under one heading naming the file and the
/// directory, and whether anything in them is a failure.
///
/// A failure where the declarations cannot be read or one cannot be used, which is where `list`
/// fails too. Not the configuration status: a session here opens and works without that server.
pub(crate) fn examined(
    home: &Home,
    managed: &Managed,
    here: Result<Here, Stopped>,
) -> (Vec<String>, bool) {
    let Some(directory) = &home.directory else {
        return (vec![no_state_directory()], false);
    };
    let here = match here {
        Ok(here) => here,
        Err((_, why)) => return (vec![why], true),
    };
    let declarations = match read(directory) {
        Ok(declarations) => declarations,
        Err((_, why)) => return (vec![why], true),
    };
    let path = printable_path(&mcp::declarations_file(directory));
    let project = printable(&here.project.display().to_string());
    let (rows, unusable) = report(directory, &declarations, managed, &here);
    let (carried, carried_unusable) = carried(directory, &declarations, managed);
    let heading = match declarations.entries().is_empty() {
        true => t!(doctor_mcp_none, path = path, project = project),
        false => t!(doctor_mcp_servers, path = path, project = project),
    };
    let mut lines = vec![heading];
    lines.extend(rows);
    lines.extend(carried);
    (lines, unusable + carried_unusable > 0)
}

/// SERVERS-14's second block: one row for each server an enabled plugin carries, under the heading
/// that says installed plugins carry them, and how many of those entries cannot be used. Nothing
/// when no plugin carries a server, none is turned off and none is shadowed.
///
/// A row is the joined alias, the transport, the approval and the digest, as a declared server's
/// is, and under it the plugin that carries it and what a session at a terminal does about it. What
/// it does is read from [`bravebot_agent::servers::held_by_plugins`], the decision a session makes,
/// so approval here is a person's yes to that server and nothing a project, a home line for the
/// same declaration or a mode adds. An unapproved server is listed as unapproved. A plugin whose
/// directory changed shows its reason and is not a failure, and a plugin turned off is named once
/// with its servers left out (PLUGIN-11). A server that `mcp.json` declares under the same alias is
/// not listed: the declaration is the one a session uses, and a line says the plugin's is not.
fn carried(
    directory: &Path,
    declarations: &Declarations,
    managed: &Managed,
) -> (Vec<String>, usize) {
    use bravebot_agent::servers::{Asking, held_by_plugins};

    let read = PluginServers::read(directory);
    let held = held_by_plugins(&read, directory, Asking::Person, managed);
    let (shadowed, listed): (Vec<_>, Vec<_>) = held
        .into_iter()
        .partition(|(server, _)| declarations.get(&server.alias).is_some());
    if listed.is_empty() && shadowed.is_empty() && read.disabled().is_empty() {
        return (Vec::new(), 0);
    }
    let approved = t!(mcp_approved).to_string();
    let unapproved = t!(mcp_unapproved).to_string();
    let state = approved.chars().count().max(unapproved.chars().count());
    // The column is as wide as the longest alias a session can reach, as the agent decides that
    // (`plugin_servers::is_reachable`). A plugin's servers file may hold an entry whose alias a
    // session cannot reach, such as one of thousands of characters, and that alias is drawn as it
    // is, so it does not widen the column or the indent of every other line.
    let width = listed
        .iter()
        .filter(|(server, _)| plugin_servers::is_reachable(&server.plugin, &server.named))
        .map(|(server, _)| shown(&server.alias).chars().count())
        .max()
        .unwrap_or_default();
    let under = " ".repeat(2 + width + 2);
    let mut lines = vec![t!(mcp_list_plugins).to_string()];
    let mut unusable = 0usize;
    for (server, held) in &listed {
        let row = match plugin_servers::is_reachable(&server.plugin, &server.named) {
            true => pad(&shown(&server.alias), width),
            false => shown(&server.alias),
        };
        match &server.declaration {
            Ok(declaration) => {
                let word = match held.approved {
                    true => &approved,
                    false => &unapproved,
                };
                let digest = held.digest.as_ref().map(|digest| digest.short());
                lines.push(format!(
                    "  {row}  {}  {}  {}",
                    pad(declaration.transport(), 5),
                    pad(word, state),
                    digest.unwrap_or_default()
                ));
                lines.extend(declaration_lines(&under, declaration));
            }
            Err(found) => {
                if held.unusable.is_some() {
                    unusable += 1;
                }
                lines.push(format!(
                    "  {row}  {}",
                    t!(mcp_cannot_be_used, problem = plugin_problem(server, found))
                ));
            }
        }
        lines.push(format!(
            "{under}{}",
            t!(servers_carried_by, plugin = server.plugin.as_str())
        ));
        let said = match (&held.stop, &held.unstarted) {
            (Some(stop), _) => Some(stopped_note(*stop, &server.alias, &server.plugin)),
            (None, Some(unstarted)) => Some(t!(
                mcp_plugin_withheld,
                reason = plugin_unstarted(unstarted)
            )),
            // The row already says why an entry that cannot be used is not started.
            (None, None) if held.unusable.is_some() => None,
            (None, None) if held.approved => Some(t!(mcp_plugin_starts).to_string()),
            (None, None) if held.asks => Some(t!(mcp_plugin_asks).to_string()),
            (None, None) => None,
        };
        lines.extend(said.map(|said| format!("{under}{said}")));
    }
    for (server, _) in &shadowed {
        lines.push(format!(
            "  {}",
            t!(
                servers_plugin_shadowed,
                alias = shown(&server.alias),
                plugin = server.plugin.as_str()
            )
        ));
    }
    for plugin in read.disabled() {
        lines.push(format!(
            "  {}",
            t!(mcp_plugin_turned_off, plugin = plugin.as_str())
        ));
    }
    (lines, unusable)
}

/// What a declaration says about itself under its row, beyond the row's own columns: that every
/// call is asked about, where it runs, and the arguments and tools whose answers it names.
fn declaration_lines(under: &str, declaration: &Declaration) -> Vec<String> {
    let mut lines = Vec::new();
    if declaration.asks_every_call() {
        lines.push(format!("{under}{}", t!(mcp_declaration_asks_every_call)));
    }
    if let mcp::Backend::OpenShell { image } = declaration.backend() {
        lines.push(format!("{under}{}", t!(mcp_openshell, image = image)));
    }
    lines.extend(
        bravebot_agent::servers::provider_lines(declaration)
            .into_iter()
            .map(|line| format!("{under}{line}")),
    );
    lines.extend(choices_line(declaration).map(|line| format!("{under}{line}")));
    lines.extend(applies_line(declaration).map(|line| format!("{under}{line}")));
    lines.extend(covered_line(declaration).map(|line| format!("{under}{line}")));
    lines.extend(event_senders_line(declaration).map(|line| format!("{under}{line}")));
    lines
}

/// SERVERS-14's report: one row for each declared server and for each server requested here and
/// declared nowhere, and how many declarations cannot be used.
///
/// A declaration's row is its transport, its approval, its digest, and where the managed layer
/// refuses it, why. Under it, that every call to it is asked about where its declaration says so
/// (SERVERS-21), which checkout requested it and whether a session started `here`
/// holds the grant to call it, read from the one place a session decides that
/// ([`bravebot_agent::servers::grant`]), and then what was answered about it here. An entry that cannot be
/// used is listed with its problem rather than left out, since a list that dropped it would make a
/// declaration somebody wrote look like one nobody read.
pub(crate) fn report(
    directory: &Path,
    declarations: &Declarations,
    managed: &Managed,
    here: &Here,
) -> (Vec<String>, usize) {
    use bravebot_agent::servers::{Grant, Unstarted, grant, named};

    let entries = declarations.entries();
    // A request that names a server an installed plugin carries, or a plugin turned off, is not one
    // nobody declared: a session reaches it through the plugin, and the plugin's block says so.
    let carried = PluginServers::read(directory);
    let undeclared: Vec<&(PathBuf, String)> = here
        .requested
        .iter()
        .filter(|(_, alias)| declarations.get(alias).is_none() && carried.find(alias).is_none())
        .collect();
    let approvals = Approvals::read(directory);
    let projects = Projects::read(directory);
    let standing = Standing::read(directory).in_project(&here.project);
    let approved = t!(mcp_approved).to_string();
    let unapproved = t!(mcp_unapproved).to_string();
    let state = approved.chars().count().max(unapproved.chars().count());
    let width = entries
        .iter()
        .map(|entry| entry.alias.as_str())
        .chain(undeclared.iter().map(|(_, alias)| alias.as_str()))
        .map(|alias| shown(alias).chars().count())
        .max()
        .unwrap_or_default();
    let under = " ".repeat(2 + width + 2);
    let mut rows = Vec::new();
    let mut unusable = 0usize;
    for Entry { alias, declaration } in &entries {
        let file = here
            .requested
            .iter()
            .find(|(_, requested)| requested == alias)
            .map(|(file, _)| printable(&named(file, &here.project)));
        let row = pad(&shown(alias), width);
        let (request, covered) = match declaration {
            Ok(declaration) => {
                let digest = declaration.digest();
                let covered = file.is_some() && !approvals.changed(alias, &digest);
                let word = match approvals.approves(&digest) {
                    true => &approved,
                    false => &unapproved,
                };
                let line = format!(
                    "  {row}  {}  {}  {}",
                    pad(declaration.transport(), 5),
                    pad(word, state),
                    digest.short()
                );
                rows.push(match refused(managed, declaration) {
                    Some(refusal) => format!("{line}  {refusal}"),
                    None => line,
                });
                rows.extend(declaration_lines(&under, declaration));
                let request = file.map(|file| {
                    match grant(
                        alias,
                        declaration,
                        &here.project,
                        &approvals,
                        &projects,
                        managed,
                    ) {
                        Grant::Held => t!(mcp_requested_held, file = file),
                        Grant::Asked => t!(mcp_requested_asked, file = file),
                        Grant::Withheld(Unstarted::Unplanned(reason)) => {
                            t!(mcp_requested_withheld, file = file, reason = reason)
                        }
                        Grant::Withheld(Unstarted::Unconfined) => t!(
                            mcp_requested_withheld,
                            file = file,
                            reason = t!(mcp_no_confinement_here)
                        ),
                        // Its row already ends on the managed layer's reason.
                        Grant::Withheld(Unstarted::Refused(_)) => {
                            t!(mcp_requested_not_started, file = file)
                        }
                    }
                });
                (request, covered)
            }
            Err(found) => {
                unusable += 1;
                rows.push(format!(
                    "  {row}  {}",
                    t!(mcp_cannot_be_used, problem = problem(found))
                ));
                (
                    file.map(|file| t!(mcp_requested_not_started, file = file)),
                    false,
                )
            }
        };
        let request = request.unwrap_or_else(|| t!(mcp_not_requested_here).to_string());
        rows.push(format!("{under}{request}"));
        let project = covered && projects.contains(&here.project);
        for answer in answered(alias, project, &standing) {
            rows.push(format!("{under}{answer}"));
        }
    }
    for (file, alias) in undeclared {
        rows.push(format!(
            "  {}  {}",
            pad(&shown(alias), width),
            t!(
                mcp_requested_undeclared,
                file = printable(&named(file, &here.project))
            )
        ));
        for answer in answered(alias, false, &standing) {
            rows.push(format!("{under}{answer}"));
        }
    }
    (rows, unusable)
}

/// The standing answers recorded for `alias` in the project `standing` was read for: answer 2 at
/// the question before a server starts, where `project` says it is recorded and covers this one,
/// and answer 2 at a call, one line naming each tool it covers.
///
/// The project answer covers a server the project requests whose declaration nobody saw as
/// something else (SERVERS-5), so it is said under no other.
fn answered(alias: &str, project: bool, standing: &[String]) -> Vec<String> {
    // Each is `alias:tool`, and neither an alias nor a tool word holds a colon.
    let tools: Vec<&str> = standing
        .iter()
        .filter_map(|answer| answer.split_once(':'))
        .filter(|(answered, _)| *answered == alias)
        .map(|(_, tool)| tool)
        .collect();
    let mut lines = Vec::new();
    if project {
        lines.push(t!(mcp_standing_project).to_string());
    }
    if !tools.is_empty() {
        lines.push(t!(mcp_standing_tools, tools = tools.join(", ")));
    }
    if lines.is_empty() {
        lines.push(t!(mcp_standing_none).to_string());
    }
    lines
}

fn approve<R: BufRead, W: Write>(
    alias: &str,
    home: &Home,
    person: &mut Person<R, W>,
) -> Result<(), Stopped> {
    let directory = writable(home, "approve")?;
    let declarations = read(directory)?;
    let entry = declarations.get(alias).ok_or_else(|| not_declared(alias))?;
    let declaration = entry.declaration.map_err(|found| unusable(alias, &found))?;
    let mut approvals = Approvals::read(directory);
    match ask(alias, &declaration, &[], &approvals, person) {
        Asked::Already => say(person, already(alias, &declaration)),
        Asked::Yes => {
            record(
                directory,
                &declarations,
                &mut approvals,
                alias,
                &declaration,
            )?;
            say(person, recorded(alias, &declaration));
        }
        Asked::No => {
            return Err((
                Ending::Refused,
                t!(mcp_left_unapproved, alias = shown(alias)),
            ));
        }
        Asked::Nobody => {
            return Err((Ending::Refused, t!(mcp_nobody_to_ask, alias = shown(alias))));
        }
    }
    Ok(())
}

/// Request a declared server in the settings file `-s` names, which is what makes a session there
/// start it (SERVERS-2), asking SERVERS-3's question first where it is not approved yet.
///
/// Nothing is written unless the answer is yes or was yes before: the question is the approval,
/// and a request for a server nobody approved is one every session would stop to ask about.
fn enable<R: BufRead, W: Write>(
    rest: &[String],
    cwd: Cwd<'_>,
    home: &Home,
    managed: &Managed,
    person: &mut Person<R, W>,
) -> Result<(), Stopped> {
    let (alias, scope) = alias_and_scope("enable", rest)?;
    let scope = scope.unwrap_or(Scope::Local);
    let directory = writable(home, "enable")?;
    let declarations = read(directory)?;
    let entry = declarations.get(alias).ok_or_else(|| not_declared(alias))?;
    let declaration = entry.declaration.map_err(|found| unusable(alias, &found))?;
    let mut settings = settings(scope, cwd, directory)?;
    let requested = requested(&mut settings, alias)?;
    let mut approvals = Approvals::read(directory);
    match ask(alias, &declaration, &[], &approvals, person) {
        Asked::Already => say(person, already(alias, &declaration)),
        Asked::Yes => {
            record(
                directory,
                &declarations,
                &mut approvals,
                alias,
                &declaration,
            )?;
            say(person, recorded(alias, &declaration));
        }
        Asked::No | Asked::Nobody if requested => {
            return Err((Ending::Refused, still_requested(&settings, alias)));
        }
        Asked::No => {
            return Err((Ending::Refused, t!(mcp_not_enabled, alias = shown(alias))));
        }
        Asked::Nobody => {
            let command = enable_command(alias, scope);
            return Err((
                Ending::Refused,
                t!(
                    mcp_nobody_to_enable,
                    alias = shown(alias),
                    command = command
                ),
            ));
        }
    }
    enabled(&settings, directory, alias, requested, "enable", person)?;
    kept_from_starting(managed, alias, &declaration, person);
    Ok(())
}

/// Take a server out of `mcp.request`: in the file `-s` names, or in each of the three that holds
/// it where no `-s` was given, since a person who wants it gone does not have to know which file
/// asked for it.
///
/// The declaration and its approval stay, so `enable` puts the request back without asking again.
fn disable<R: BufRead, W: Write>(
    rest: &[String],
    cwd: Cwd<'_>,
    home: &Home,
    person: &mut Person<R, W>,
) -> Result<(), Stopped> {
    let (alias, scope) = alias_and_scope("disable", rest)?;
    let directory = writable(home, "disable")?;
    let scopes = match scope {
        Some(scope) => vec![scope],
        None => Scope::ALL.to_vec(),
    };
    // Every file is read before any is written, so one that cannot be read leaves all of them as
    // they were rather than the alias gone from some.
    let mut files: Vec<Destination> = Vec::new();
    for scope in scopes {
        let path = scope.file(cwd, directory)?;
        // Run from the directory the state directory is in, a checkout's file is the user's own:
        // the settings reader reads it once, and a second copy would find the first one's write.
        if files.iter().any(|file| file.path() == path) {
            continue;
        }
        files.push(open_settings(&path, directory)?);
    }
    let mut withdrawn = false;
    for file in &mut files {
        if file.withdraw(alias) {
            write_settings(file, directory, "disable")?;
            say(
                person,
                t!(
                    mcp_disabled,
                    alias = shown(alias),
                    path = file_named(file.path())
                ),
            );
            withdrawn = true;
        }
    }
    if !withdrawn {
        let paths: Vec<String> = files.iter().map(|file| file_named(file.path())).collect();
        say(
            person,
            t!(
                mcp_enabled_nowhere,
                alias = shown(alias),
                paths = paths.join(", ")
            ),
        );
    }
    Ok(())
}

/// The alias and the `-s` that `enable` and `disable` take, in either order.
///
/// The alias is not checked against [`mcp::is_alias`], for the reason [`one_alias`] gives.
fn alias_and_scope<'a>(
    command: &str,
    rest: &'a [String],
) -> Result<(&'a str, Option<Scope>), Stopped> {
    let mut alias = None;
    let mut scope = None;
    let mut index = 0;
    while index < rest.len() {
        match rest[index].as_str() {
            "-s" | "--scope" => {
                take_scope(rest.get(index + 1), &mut scope)?;
                index += 1;
            }
            flag if flag.starts_with('-') => return Err(unknown_option(flag)),
            extra if alias.is_some() => return Err(unexpected(command, extra)),
            word => alias = Some(word),
        }
        index += 1;
    }
    let alias =
        alias.ok_or_else(|| (Ending::Argument, t!(mcp_needs_an_alias, command = command)))?;
    Ok((alias, scope))
}

/// The command that asks again about `alias` and requests it in `scope`.
fn enable_command(alias: &str, scope: Scope) -> String {
    format!("bravebot mcp enable {}{}", shown(alias), scope.flag())
}

/// The settings file `scope` names, read to be written back.
fn settings(scope: Scope, cwd: Cwd<'_>, directory: &Path) -> Result<Destination, Stopped> {
    open_settings(&scope.file(cwd, directory)?, directory)
}

fn open_settings(path: &Path, directory: &Path) -> Result<Destination, Stopped> {
    unlinked(path, directory)?;
    Destination::open(path).map_err(|why| settings_unwritable(why, path, ""))
}

/// Refuse a link in a checkout, at `.bravebot` or at the file, rather than follow or replace it,
/// unless it leads to a file inside the same checkout.
///
/// It arrives with a clone, so where it leads is whoever wrote the checkout's choice: following it
/// would put the request in whichever of this person's files they named, and replacing it would
/// copy what that file holds into the checkout. A link that ends at a file inside the checkout
/// names none of the person's other files, and the agent writes the files there as its job, so it
/// is followed (see [`leads_within_the_checkout`]). A file in the state directory itself is
/// followed, as an import follows the user's: that is the user's file, and run from the directory
/// the state directory is in, the other two.
fn unlinked(path: &Path, directory: &Path) -> Result<(), Stopped> {
    let project = path.parent().unwrap_or(path);
    if project == directory {
        return Ok(());
    }
    match [project, path].into_iter().find(|at| is_link(at)) {
        Some(link) if !leads_within_the_checkout(path, project, directory) => Err((
            Ending::Configuration,
            t!(mcp_settings_link, path = file_named(link)),
        )),
        _ => Ok(()),
    }
}

/// Whether the settings file `path`, once every link on the way is resolved, is a file inside the
/// checkout that holds `project` (its `.bravebot`).
///
/// Not where the checkout's `.git` is, which holds files that are not settings, and not where the
/// checkout holds the state directory and the file is in it, since that is the person's own
/// declarations and approvals. A link that leads nowhere does not count, since there is no file to
/// say where it ends.
fn leads_within_the_checkout(path: &Path, project: &Path, directory: &Path) -> bool {
    std::fs::canonicalize(path)
        .is_ok_and(|target| lands_within_the_checkout(&target, project, directory))
}

/// Whether `target`, a path with every link on the way already resolved, is inside the checkout
/// that holds `project`, by the rules [`leads_within_the_checkout`] states.
fn lands_within_the_checkout(target: &Path, project: &Path, directory: &Path) -> bool {
    let Some(root) = project
        .parent()
        .and_then(|root| std::fs::canonicalize(root).ok())
    else {
        return false;
    };
    let Ok(inside) = target.strip_prefix(&root) else {
        return false;
    };
    if inside.components().any(|part| part.as_os_str() == ".git") {
        return false;
    }
    let state = std::fs::canonicalize(directory).unwrap_or_else(|_| directory.to_path_buf());
    !(state.starts_with(&root) && target.starts_with(&state))
}

fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|found| found.file_type().is_symlink())
}

/// Put `alias` in the request `settings` holds, in memory, and say whether it was there already.
///
/// Refused where `mcp` or `mcp.request` is something other than what the settings reader reads,
/// since replacing it would lose what somebody wrote there, and where the file would outgrow what
/// the reader reads: both before the question, so a refusal leaves nothing declared or approved.
fn requested(settings: &mut Destination, alias: &str) -> Result<bool, Stopped> {
    if settings.requests(alias) {
        return Ok(true);
    }
    if !settings.request(alias) {
        return Err((
            Ending::Configuration,
            t!(mcp_settings_not_a_list, path = file_named(settings.path())),
        ));
    }
    settings
        .text()
        .map_err(|why| settings_unwritable(why, settings.path(), ""))?;
    Ok(false)
}

/// Write the request [`requested`] made, where it was not there before, and say where it is.
fn enabled<R, W: Write>(
    settings: &Destination,
    directory: &Path,
    alias: &str,
    already: bool,
    command: &str,
    person: &mut Person<R, W>,
) -> Result<(), Stopped> {
    let path = file_named(settings.path());
    if already {
        say(
            person,
            t!(mcp_already_enabled, alias = shown(alias), path = path),
        );
        return Ok(());
    }
    write_settings(settings, directory, command)?;
    say(person, t!(mcp_enabled, alias = shown(alias), path = path));
    Ok(())
}

/// What a no, or nobody to ask, comes to where the file already requests `alias`: the request
/// stands, and the next session that reads it asks.
fn still_requested(settings: &Destination, alias: &str) -> String {
    t!(
        mcp_requested_not_approved,
        alias = shown(alias),
        path = file_named(settings.path())
    )
}

/// Say so where the managed layer keeps a server just enabled from starting, which is the line
/// [`get`] draws too (SERVERS-12).
fn kept_from_starting<R, W: Write>(
    managed: &Managed,
    alias: &str,
    declaration: &Declaration,
    person: &mut Person<R, W>,
) {
    let environment = |name: &str| std::env::var_os(name);
    if let Some(reason) =
        bravebot_agent::servers::refused_declaration(managed, declaration, &environment)
    {
        say(
            person,
            t!(
                mcp_enabled_not_started,
                alias = shown(alias),
                reason = reason
            ),
        );
    }
}

/// Put a settings file on disk whole, in place of the one it was read from.
///
/// Through a link rather than over it, so a settings file kept among somebody's dotfiles stays
/// where they keep it. A checkout's link is refused again here and not only when the file was
/// read, since one may have been made while the question waited.
fn write_settings(settings: &Destination, directory: &Path, command: &str) -> Result<(), Stopped> {
    write_settings_between(settings, directory, command, &|| {})
}

/// [`write_settings`], calling `between` once the landing is judged and the document serialised,
/// and before anything is written. A test changes the checkout there, as another program could at
/// that moment.
fn write_settings_between(
    settings: &Destination,
    directory: &Path,
    command: &str,
    between: &dyn Fn(),
) -> Result<(), Stopped> {
    let path = settings.path();
    // The question takes as long as the person does, and another program may write the file
    // meanwhile.
    if settings.changed() {
        return Err(settings_unwritable(Unwritable::Changed, path, command));
    }
    unlinked(path, directory)?;
    let text = settings
        .text()
        .map_err(|why| settings_unwritable(why, path, command))?;
    between();
    let parent = path.parent().unwrap_or(Path::new("."));
    let not_written = |error: std::io::Error| {
        (
            Ending::Failed,
            t!(
                mcp_not_written,
                path = printable_path(parent),
                error = error.to_string()
            ),
        )
    };
    bravebot_agent::home::create_directory(parent).map_err(not_written)?;
    // Resolve once, judge that landing, and write in the directory it names. The write opens that
    // directory without following a link, so a link made after this point fails the write and does
    // not send it anywhere else.
    let landing = std::fs::canonicalize(path)
        .or_else(|_| {
            let name = path.file_name().ok_or(std::io::ErrorKind::InvalidInput)?;
            Ok::<_, std::io::Error>(std::fs::canonicalize(parent)?.join(name))
        })
        .map_err(not_written)?;
    if parent != directory && !lands_within_the_checkout(&landing, parent, directory) {
        return Err((
            Ending::Configuration,
            t!(mcp_settings_link, path = file_named(path)),
        ));
    }
    match (landing.parent(), landing.file_name()) {
        (Some(landed), Some(name)) => {
            bravebot_agent::home::replace_in(landed, name, text.expose()).map_err(not_written)
        }
        _ => replace(&landing, text.expose()),
    }
}

fn settings_unwritable(why: Unwritable, path: &Path, command: &str) -> Stopped {
    let path = file_named(path);
    match why {
        Unwritable::NotADocument => (
            Ending::Configuration,
            t!(mcp_settings_not_a_document, path = path),
        ),
        Unwritable::TooLarge => (
            Ending::Configuration,
            t!(mcp_settings_too_large, path = path),
        ),
        Unwritable::Changed => (
            Ending::Failed,
            t!(mcp_settings_changed, path = path, command = command),
        ),
    }
}

fn file_named(path: &Path) -> String {
    shown(&path.display().to_string())
}

fn remove<R: BufRead, W: Write>(
    alias: &str,
    home: &Home,
    person: &mut Person<R, W>,
) -> Result<(), Stopped> {
    let directory = writable(home, "remove")?;
    let mut declarations = read(directory)?;
    if !declarations.remove(alias) {
        return Err(not_declared(alias));
    }
    // Before the declaration is written away, so a sign-in that cannot be removed leaves the
    // declaration for the person to try again with: once it is gone the alias is not declared, and
    // nothing names the tokens (SERVERS-30).
    let signed_in =
        bravebot_skus::mcp_oauth::forget_every(directory, alias).map_err(|failure| {
            (
                Ending::Failed,
                t!(
                    mcp_remove_sign_in_failed,
                    alias = shown(alias),
                    detail = match failure {
                        bravebot_skus::mcp_oauth::AccountError::Nowhere { detail }
                        | bravebot_skus::mcp_oauth::AccountError::Unusable { detail }
                        | bravebot_skus::mcp_oauth::AccountError::Unwritable { detail } =>
                            printable(&detail),
                        bravebot_skus::mcp_oauth::AccountError::Malformed(_) => String::new(),
                    }
                ),
            )
        })?;
    let mut approvals = Approvals::read(directory);
    save(directory, &declarations, &mut approvals)?;
    say(person, t!(mcp_removed, alias = shown(alias)));
    if signed_in > 0 {
        say(person, t!(mcp_removed_sign_in, alias = shown(alias)));
    }
    Ok(())
}

/// Drop the standing answers recorded for a project: answer 2 at a server's question, and each
/// tool answer 2 at a call's question stopped asking about there.
///
/// The project is `path`, or the directory this runs in, as the absolute path it resolves to. A
/// path that no longer resolves is taken as it was typed, made absolute: a checkout that was
/// deleted is the one somebody most wants forgotten, and its answers are recorded under a path
/// nothing exists at any more.
fn forget<R: BufRead, W: Write>(
    path: Option<&str>,
    home: &Home,
    person: &mut Person<R, W>,
) -> Result<(), Stopped> {
    let directory = writable(home, "forget")?;
    let project = project(path)?;
    let unreadable = |file: PathBuf, why: Unreadable| -> Stopped {
        (
            Ending::Failed,
            t!(
                mcp_unreadable,
                path = shown(&file.display().to_string()),
                reason = bravebot_agent::mcp::unreadable_record(&why)
            ),
        )
    };
    let mut projects = Projects::to_change(directory)
        .map_err(|why| unreadable(mcp::projects_file(directory), why))?;
    let mut standing = Standing::to_change(directory)
        .map_err(|why| unreadable(mcp::tools_file(directory), why))?;
    let every_server = projects.remove(&project);
    let tools = standing.in_project(&project);
    standing.forget(&project);

    if every_server {
        replace(&mcp::projects_file(directory), &projects.to_text())?;
    }
    if !tools.is_empty() {
        replace(&mcp::tools_file(directory), &standing.to_text())?;
    }

    let named = shown(&project.display().to_string());
    if !every_server && tools.is_empty() {
        say(person, t!(mcp_forgot_nothing, path = &named));
    }
    if every_server {
        say(person, t!(mcp_forgot_servers, path = &named));
    }
    for tool in &tools {
        say(person, t!(mcp_forgot_tool, tool = tool, path = &named));
    }
    Ok(())
}

/// The project `forget` means: the path given, or the directory this runs in.
fn project(path: Option<&str>) -> Result<PathBuf, Stopped> {
    let here = std::env::current_dir().map_err(|error| {
        (
            Ending::Failed,
            t!(
                mcp_no_current_directory,
                error = printable(&error.to_string())
            ),
        )
    })?;
    let typed = match path {
        Some(path) => here.join(path),
        None => here,
    };
    Ok(typed.canonicalize().unwrap_or(typed))
}

/// What became of the question.
enum Asked {
    /// This digest was approved before, so nothing was asked.
    Already,
    Yes,
    No,
    /// Nobody was there to ask, so nothing was.
    Nobody,
}

/// SERVERS-3's question, put about a declaration that is already written.
///
/// Only a yes approves. Any other line, and the end of the input, is a no.
fn ask<R: BufRead, W: Write>(
    alias: &str,
    declaration: &Declaration,
    changed: &[Field],
    approvals: &Approvals,
    person: &mut Person<R, W>,
) -> Asked {
    let digest = declaration.digest();
    if approvals.approves(&digest) {
        return Asked::Already;
    }
    if !person.present {
        return Asked::Nobody;
    }
    say(person, "");
    let mut lines = drawn(alias, declaration, &digest.short());
    let environment = |name: &str| std::env::var_os(name);
    if let Some(runs) =
        bravebot_agent::servers::resolved_program_line(alias, declaration, &environment)
    {
        lines.insert(1, runs);
    }
    for line in lines {
        say(person, line);
    }
    if !changed.is_empty() {
        let fields: Vec<String> = changed
            .iter()
            .map(|field| match field {
                Field::Env(names) => format!("{} ({})", field.key(), names.join(", ")),
                Field::Headers(names) => format!("{} ({})", field.key(), names.join(", ")),
                other => other.key().to_string(),
            })
            .collect();
        say(
            person,
            format!(
                "{}{}",
                indent(alias),
                t!(mcp_changed, fields = fields.join(", "))
            ),
        );
    }
    for line in bravebot_agent::servers::fetching(alias, declaration) {
        say(person, line);
    }
    say(person, "");
    let _ = write!(person.screen, "  {} {} ", t!(mcp_question), t!(line_answer));
    let _ = person.screen.flush();
    let mut typed = String::new();
    match person.answers.read_line(&mut typed) {
        Ok(0) | Err(_) => Asked::No,
        Ok(_) if typed.trim().to_lowercase() == t!(line_answer_yes) => Asked::Yes,
        Ok(_) => Asked::No,
    }
}

/// Record the approval of `declaration`'s digest, ending failed where the approvals file was not
/// written.
fn record(
    directory: &Path,
    declarations: &Declarations,
    approvals: &mut Approvals,
    alias: &str,
    declaration: &Declaration,
) -> Result<(), Stopped> {
    bravebot_agent::servers::record(directory, declarations, approvals, alias, declaration)
        .map_err(|reason| (Ending::Failed, reason))
}

/// `text` padded to `width` characters, counted as characters for the reason `doctor`'s columns are.
fn pad(text: &str, width: usize) -> String {
    let gap = width.saturating_sub(text.chars().count());
    format!("{text}{}", " ".repeat(gap))
}

fn already(alias: &str, declaration: &Declaration) -> String {
    t!(
        mcp_already_approved,
        alias = shown(alias),
        digest = declaration.digest().short()
    )
}

fn recorded(alias: &str, declaration: &Declaration) -> String {
    t!(
        mcp_recorded,
        alias = shown(alias),
        digest = declaration.digest().short()
    )
}

pub(crate) fn unusable(alias: &str, found: &Problem) -> Stopped {
    (
        Ending::Configuration,
        t!(mcp_unusable, alias = shown(alias), problem = problem(found)),
    )
}

pub(crate) fn not_declared(alias: &str) -> Stopped {
    (Ending::Argument, t!(mcp_not_declared, alias = shown(alias)))
}

/// The state directory, where this run of `command` may write to it.
pub(crate) fn writable<'a>(home: &'a Home, command: &str) -> Result<&'a Path, Stopped> {
    match (&home.directory, home.writable) {
        (Some(directory), true) => Ok(directory),
        (Some(_), false) => Err((
            Ending::Failed,
            t!(mcp_not_while_incognito, command = command),
        )),
        (None, _) => Err((Ending::Configuration, no_state_directory())),
    }
}

/// The state directory and what it declares. A machine with none declares nothing.
/// The aliases of the servers declared to run in OpenShell, in the order they are declared, each
/// with the names of the providers its declaration names (SERVERS-31) in the order written, for
/// `doctor` to say whether OpenShell can start them. None where the file cannot be read, which
/// `list` reports.
pub(crate) fn in_openshell(home: &Home) -> Vec<(String, Vec<String>)> {
    let Ok((_, declarations)) = readable(home) else {
        return Vec::new();
    };
    declarations
        .entries()
        .into_iter()
        .filter_map(|entry| {
            let declaration = entry.declaration.as_ref().ok()?;
            matches!(declaration.backend(), mcp::Backend::OpenShell { .. }).then(|| {
                let providers = declaration
                    .providers()
                    .iter()
                    .map(|provider| provider.name.clone())
                    .collect();
                (entry.alias.clone(), providers)
            })
        })
        .collect()
}

fn readable(home: &Home) -> Result<(Option<&Path>, Declarations), Stopped> {
    match &home.directory {
        Some(directory) => Ok((Some(directory), read(directory)?)),
        None => Ok((None, Declarations::default())),
    }
}

pub(crate) fn read(directory: &Path) -> Result<Declarations, Stopped> {
    Declarations::read(directory).map_err(|why| {
        let path = printable_path(&mcp::declarations_file(directory));
        (
            Ending::Configuration,
            t!(mcp_unreadable, path = path, reason = unreadable(&why)),
        )
    })
}

/// Write the declarations, and then the approvals with every digest no declaration resolves to
/// dropped, so the two files agree about what is approved (SERVERS-5).
fn save(
    directory: &Path,
    declarations: &Declarations,
    approvals: &mut Approvals,
) -> Result<(), Stopped> {
    bravebot_agent::home::create_directory(directory).map_err(|error| {
        (
            Ending::Failed,
            t!(
                mcp_not_written,
                path = printable_path(directory),
                error = error.to_string()
            ),
        )
    })?;
    replace(&mcp::declarations_file(directory), &declarations.to_text())?;
    approvals.keep_only(declarations);
    replace(&mcp::approvals_file(directory), &approvals.to_text())
}

/// Write `text` over `path` through a temporary file beside it, so an interrupted write leaves the
/// file as it was rather than half of it.
pub(crate) fn replace(path: &Path, text: &str) -> Result<(), Stopped> {
    bravebot_agent::home::replace(path, text).map_err(|error| {
        (
            Ending::Failed,
            t!(
                mcp_not_written,
                path = printable_path(path),
                error = error.to_string()
            ),
        )
    })
}

/// A temporary directory in no repository, shared with the agent crate's tests.
#[cfg(test)]
#[path = "../../agent/test-support/no_repository.rs"]
mod no_repository;

#[cfg(test)]
mod tests {
    use super::*;

    /// A new directory under a temporary directory no repository holds, for a test to declare a
    /// server's directory in. The scratch directory under `target/` is inside this checkout. `None`
    /// where no temporary directory of the host's is outside a repository.
    fn outside_any_repository(name: &str) -> Option<PathBuf> {
        no_repository::outside_any_repository(name, bravebot_agent::servers::repository_holding)
    }

    fn approved(directory: &Path, declaration: &Declaration) -> bool {
        Approvals::read(directory).approves(&declaration.digest())
    }

    /// A state directory of its own under the scratch root, emptied first.
    fn scratch(name: &str) -> PathBuf {
        let path = crate::test_support::scratch_root::scratch_dir(name);
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create scratch");
        path
    }

    fn words(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    fn weather() -> Declaration {
        Declaration::stdio(words(&["npx", "-y", "weather-mcp"]), words(&["PATH"]), None).unwrap()
    }

    const ADD: &[&str] = &[
        "add",
        "weather",
        "--stdio",
        "--",
        "npx",
        "-y",
        "weather-mcp",
    ];

    /// The checkout a command run by [`typing`] runs in, made where it is not there yet.
    fn checkout(directory: &Path) -> PathBuf {
        let checkout = directory.join("checkout");
        std::fs::create_dir_all(&checkout).expect("create the checkout");
        checkout
    }

    /// Run a command as a person at a terminal who types `typed`, in [`checkout`]. The machine's
    /// layer is `managed.json` in `directory`, absent unless a test writes it.
    fn typing(directory: &Path, args: &[&str], typed: &str) -> (Result<(), Stopped>, String) {
        let nothing = Here {
            project: checkout(directory),
            requested: Vec::new(),
        };
        typing_in(directory, &nothing, args, typed)
    }

    /// The same, where `here` is the directory the command runs in and what its settings request.
    fn typing_in(
        directory: &Path,
        here: &Here,
        args: &[&str],
        typed: &str,
    ) -> (Result<(), Stopped>, String) {
        let home = Home {
            directory: Some(directory.to_path_buf()),
            writable: true,
        };
        let mut person = Person {
            answers: typed.as_bytes(),
            screen: Vec::new(),
            present: true,
        };
        let managed = Managed::at(&directory.join("managed.json"));
        let cwd = here.project.clone();
        let here = || {
            Ok(Here {
                project: here.project.clone(),
                requested: here.requested.clone(),
            })
        };
        let outcome = run(&words(args), Ok(&cwd), &home, &managed, &here, &mut person);
        (outcome, String::from_utf8(person.screen).unwrap())
    }

    /// SERVERS-30: `remove` deletes the stored sign-ins of the alias it removes, under every digest
    /// the alias was signed in for, and leaves the sign-in of another alias, including one that
    /// starts with the same letters. The declaration is removed too, and the person is told. The
    /// regressions it rejects: a `remove` that leaves the tokens of a server nobody can name any
    /// more, and one that removes the tokens of a neighbouring alias.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn removing_a_server_removes_its_stored_sign_ins_and_no_other() {
        let directory = scratch("remove-sign-ins");
        let (outcome, _) = typing(
            &directory,
            &["add", "mail", "--http", "https://mail.example/mcp"],
            "n\n",
        );
        assert!(outcome.is_ok(), "{outcome:?}");
        let sign_ins = directory.join("mcp-oauth");
        std::fs::create_dir_all(&sign_ins).expect("the directory");
        let digest = "a".repeat(64);
        let earlier = "b".repeat(64);
        for name in [
            format!("mail.{digest}.json"),
            format!("mail.{earlier}.json"),
            format!("mail-2.{digest}.json"),
        ] {
            std::fs::write(sign_ins.join(name), "{}").expect("a sign-in");
        }

        let (outcome, said) = typing(&directory, &["remove", "mail"], "");

        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(
            said.contains(&t!(mcp_removed_sign_in, alias = "mail")),
            "{said}"
        );
        assert!(!sign_ins.join(format!("mail.{digest}.json")).exists());
        assert!(!sign_ins.join(format!("mail.{earlier}.json")).exists());
        assert!(
            sign_ins.join(format!("mail-2.{digest}.json")).exists(),
            "another alias's sign-in went with it"
        );
        let (outcome, _) = typing(&directory, &["get", "mail"], "");
        assert!(outcome.is_err(), "the declaration was left");
    }

    /// SERVERS-30: a `remove` whose stored sign-ins cannot be removed ends as failed, says
    /// `mcp_remove_sign_in_failed` with the alias, and leaves the declaration, so the person can try
    /// again. The sign-in directory is a regular file, which a listing of it refuses with something
    /// other than not-found, with no permissions needed.
    ///
    /// The regressions it rejects: a `remove` that writes the declaration away before it removes the
    /// sign-ins, after which nothing names the tokens, and one that ignores the failure of the
    /// removal and says the server was removed.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn a_remove_whose_sign_ins_cannot_be_removed_leaves_the_declaration() {
        let directory = scratch("remove-sign-ins-fail");
        let (outcome, _) = typing(
            &directory,
            &["add", "mail", "--http", "https://mail.example/mcp"],
            "n\n",
        );
        assert!(outcome.is_ok(), "{outcome:?}");
        std::fs::write(directory.join("mcp-oauth"), "not a directory").expect("a file");

        let (outcome, said) = typing(&directory, &["remove", "mail"], "");

        let (ending, told) = outcome.expect_err("the remove succeeded");
        assert_eq!(ending, Ending::Failed);
        assert!(
            told.starts_with(
                "the stored sign-in of mail could not be removed, so mail was left declared: "
            ),
            "{told}"
        );
        assert!(
            !said.contains(&t!(mcp_removed, alias = "mail")),
            "the server was said to be removed: {said}"
        );
        let (outcome, _) = typing(&directory, &["get", "mail"], "");
        assert!(outcome.is_ok(), "the declaration was removed: {outcome:?}");
    }

    /// SERVERS-20: `get` says what a session would confine a local server to, before one starts it.
    /// The rows are the ones a session lists under `/status` for it, in the same words, and a row is
    /// there for the directory the declaration names, so a person can check a refusal from inside
    /// the server against what it was granted. A server a session would not start has the
    /// sentence the session says, and no policy it would never be started under; one reached over
    /// HTTP has none.
    #[test]
    fn get_lists_the_policy_a_session_would_confine_a_local_server_to() {
        let (Ok(_), Some(_)) = (
            bravebot_sandbox::for_current_platform(),
            bravebot_sandbox::base::Prelude::current(),
        ) else {
            eprintln!("SKIPPED (no confinement here)");
            return;
        };
        let Some(directory) = outside_any_repository("get-policy") else {
            return;
        };
        let Some(work) = outside_any_repository("get-policy-work") else {
            return;
        };
        let work_text = work.display().to_string();
        let (outcome, _) = typing(
            &directory,
            &[
                "add",
                "weather",
                "--dir",
                &work_text,
                "-e",
                "PATH=/usr/bin:/bin",
                "--",
                "/bin/sh",
            ],
            "n\n",
        );
        assert!(outcome.is_ok(), "{outcome:?}");

        let (outcome, got) = typing(&directory, &["get", "weather"], "");

        assert!(outcome.is_ok(), "{outcome:?}");
        let indent = " ".repeat(2 + "weather".len() + 3);
        let lines: Vec<&str> = got.lines().collect();
        let heading = lines
            .iter()
            .position(|line| line.trim() == t!(mcp_get_policy))
            .unwrap_or_else(|| panic!("no policy under the declaration: {got}"));
        let rows = &lines[heading + 1..];
        assert!(rows.iter().all(|line| line.starts_with(&indent)), "{got}");
        let said = |label: &str, value: &str| {
            let spelled = format!("{label} {value}");
            rows.iter()
                .any(|line| line.split_whitespace().collect::<Vec<_>>().join(" ") == spelled)
        };
        assert!(
            said(t!(status_server_policy_starts_in), &work_text),
            "the directory it starts in: {got}"
        );
        assert!(
            said(t!(status_server_policy_read_write), &work_text),
            "the directory it may write: {got}"
        );
        assert!(
            rows.iter().any(|line| line
                .trim_start()
                .starts_with(t!(status_server_policy_egress))),
            "{got}"
        );
        let home = mcp::server_home(&directory, &declaration_of(&directory, "weather").digest());
        assert!(
            !home.exists(),
            "get made the server's home, {}",
            home.display()
        );
        assert!(
            rows.iter()
                .any(|line| line.contains(&home.display().to_string())),
            "the home a launch makes is a row before it is made: {got}"
        );

        let (outcome, _) = typing(
            &directory,
            &[
                "add",
                "nowhere",
                "-e",
                "PATH=/nonexistent",
                "--",
                "no-such-program",
            ],
            "n\n",
        );
        assert!(outcome.is_ok(), "{outcome:?}");
        let (_, missing) = typing(&directory, &["get", "nowhere"], "");
        assert!(
            missing.contains("nowhere was not started"),
            "a program no session finds has no policy to show: {missing}"
        );
        assert!(!missing.contains(t!(mcp_get_policy)), "{missing}");

        let (outcome, _) = typing(
            &directory,
            &["add", "remote", "--http", "https://a.example.com"],
            "n\n",
        );
        assert!(outcome.is_ok(), "{outcome:?}");
        let (_, remote) = typing(&directory, &["get", "remote"], "");
        assert!(!remote.contains(t!(mcp_get_policy)), "{remote}");
        assert!(!remote.contains("not started"), "{remote}");
    }

    /// `alias` as the state directory declares it.
    fn declaration_of(directory: &Path, alias: &str) -> Declaration {
        let (_, declarations) = readable(&Home {
            directory: Some(directory.to_path_buf()),
            writable: true,
        })
        .expect("readable");
        declarations
            .get(alias)
            .expect("declared")
            .declaration
            .expect("usable")
    }

    /// No session starts a server the machine's administrator refused, whatever its approval says,
    /// so `list` and `get` say so beside the approval, and why. Without it an approved server reads
    /// as one the next session starts, which is the report SERVERS-14 exists to keep true.
    #[test]
    fn list_and_get_say_why_the_managed_layer_refuses_a_server_and_no_other() {
        let directory = scratch("cli-mcp-refused");
        for add in [
            &[
                "add",
                "weather",
                "--stdio",
                "--",
                "/opt/weather-mcp",
                "--stdio",
            ][..],
            &["add", "docs", "--stdio", "--", "/opt/docs-mcp"],
            &["add", "maps", "--http", "https://maps.example/mcp"],
        ] {
            let (outcome, _) = typing(&directory, add, "y\n");
            assert!(outcome.is_ok(), "{add:?}: {outcome:?}");
        }
        let managed = directory.join("managed.json");
        std::fs::write(
            &managed,
            r#"{"mcp": {
                "allow": [
                    {"command": ["/opt/weather-mcp", "--stdio"]},
                    {"command": ["/opt/docs-mcp"]}
                ],
                "deny": [{"command": ["/opt/weather-mcp", "--stdio"]}]
            }}"#,
        )
        .expect("managed.json");
        let path = managed.display().to_string();
        let denied = t!(
            mcp_refused_by_managed,
            reason = t!(
                managed_denied,
                path = path.clone(),
                entry = "command /opt/weather-mcp --stdio"
            )
        )
        .to_string();
        let not_allowed = t!(
            mcp_refused_by_managed,
            reason = t!(managed_not_allowed, path = path.clone())
        )
        .to_string();

        let (outcome, listed) = typing(&directory, &["list"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        let row = |alias: &str| {
            listed
                .lines()
                .find(|line| line.split_whitespace().next() == Some(alias))
                .unwrap_or_else(|| panic!("{alias} is not listed: {listed}"))
        };
        assert!(row("weather").ends_with(&denied), "{listed}");
        assert!(row("maps").ends_with(&not_allowed), "{listed}");
        let approved = t!(mcp_approved).to_string();
        assert_eq!(
            row("weather").split_whitespace().nth(2),
            Some(approved.as_str()),
            "the approval is kept beside the refusal: {listed}"
        );
        assert_eq!(row("docs").split_whitespace().count(), 4, "{listed}");

        let (outcome, got) = typing(&directory, &["get", "weather"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(got.lines().any(|line| line.trim() == denied), "{got}");
        let (_, maps) = typing(&directory, &["get", "maps"], "");
        assert!(
            maps.lines().any(|line| line.trim() == not_allowed),
            "{maps}"
        );
        let (_, docs) = typing(&directory, &["get", "docs"], "");
        assert!(!docs.contains(&path), "{docs}");
    }

    /// A checkout under `directory` whose settings file requests `aliases`, as a session there
    /// finds it.
    fn requesting(directory: &Path, aliases: &[&str]) -> Here {
        let checkout = directory.join("checkout");
        std::fs::create_dir_all(checkout.join(".bravebot")).expect("checkout");
        let project = checkout.canonicalize().expect("canonical");
        let file = project.join(".bravebot/settings.json");
        std::fs::write(&file, "{}").expect("settings");
        Here {
            project,
            requested: aliases
                .iter()
                .map(|alias| (file.clone(), alias.to_string()))
                .collect(),
        }
    }

    /// That settings file as a row names it, relative to the checkout.
    fn requested_by() -> String {
        Path::new(".bravebot")
            .join("settings.json")
            .display()
            .to_string()
    }

    /// The lines `list` printed under `alias`'s row, up to the next row.
    fn under<'a>(listed: &'a str, alias: &str) -> Vec<&'a str> {
        listed
            .lines()
            .skip_while(|line| line.split_whitespace().next() != Some(alias))
            .skip(1)
            .take_while(|line| line.starts_with("   "))
            .map(str::trim)
            .collect()
    }

    /// SERVERS-14's other columns: under each server, which checkout here requested it, whether a
    /// session started here holds the grant to call it or asks first, and which of answer 2 at
    /// either question stands for it here. Answers given in another project are not these.
    #[test]
    fn list_says_who_requested_each_server_whether_a_session_here_holds_its_grant_and_what_stands()
    {
        let directory = scratch("cli-mcp-list-here");
        for (add, typed) in [
            (
                &["add", "weather", "--http", "https://weather.example/mcp"][..],
                "y\n",
            ),
            (
                &["add", "docs", "--http", "https://docs.example/mcp"],
                "n\n",
            ),
            (
                &["add", "maps", "--http", "https://maps.example/mcp"],
                "n\n",
            ),
        ] {
            let (outcome, _) = typing(&directory, add, typed);
            assert!(outcome.is_ok(), "{add:?}: {outcome:?}");
        }
        let here = requesting(&directory, &["docs", "weather", "calendar"]);
        let mut standing = Standing::default();
        assert!(standing.add("weather", "get_forecast", &here.project));
        assert!(standing.add("weather", "get_alerts", &directory.join("elsewhere")));
        assert!(standing.add("calendar", "list_events", &here.project));
        std::fs::write(mcp::tools_file(&directory), standing.to_text()).expect("tools");
        let file = &requested_by();

        let (outcome, listed) = typing_in(&directory, &here, &["list"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        let project = here.project.display().to_string();
        assert!(
            listed
                .lines()
                .any(|line| line == t!(mcp_list_here, path = project.clone())),
            "{listed}"
        );
        assert_eq!(
            under(&listed, "weather"),
            [
                t!(mcp_requested_held, file = file),
                t!(mcp_standing_tools, tools = "get_forecast"),
            ],
            "{listed}"
        );
        assert_eq!(
            under(&listed, "docs"),
            [
                t!(mcp_requested_asked, file = file),
                t!(mcp_standing_none).to_string(),
            ],
            "{listed}"
        );
        assert_eq!(
            under(&listed, "maps"),
            [
                t!(mcp_not_requested_here).to_string(),
                t!(mcp_standing_none).to_string(),
            ],
            "{listed}"
        );
        let calendar = listed
            .lines()
            .find(|line| line.split_whitespace().next() == Some("calendar"))
            .unwrap_or_else(|| panic!("a request nothing declares is left out: {listed}"));
        assert!(
            calendar.ends_with(&t!(mcp_requested_undeclared, file = file)),
            "{listed}"
        );
        assert_eq!(
            under(&listed, "calendar"),
            [t!(mcp_standing_tools, tools = "list_events")],
            "{listed}"
        );

        // Answer 2 at the question before a server starts, recorded for this project: every server
        // it requests is started unasked, except one whose declaration changed since it was seen,
        // and the answer is said under those alone.
        let mut projects = Projects::default();
        assert!(projects.add(&here.project));
        std::fs::write(mcp::projects_file(&directory), projects.to_text()).expect("projects");
        let (outcome, _) = typing(
            &directory,
            &["add", "weather", "--http", "https://weather.example/v2"],
            "n\n",
        );
        assert!(outcome.is_ok(), "{outcome:?}");
        let (_, listed) = typing_in(&directory, &here, &["list"], "");
        let project_answer = t!(mcp_standing_project).to_string();
        assert_eq!(
            under(&listed, "docs"),
            [t!(mcp_requested_held, file = file), project_answer],
            "{listed}"
        );
        assert_eq!(
            under(&listed, "weather"),
            [
                t!(mcp_requested_asked, file = file),
                t!(mcp_standing_tools, tools = "get_forecast"),
            ],
            "{listed}"
        );
        assert_eq!(
            under(&listed, "maps"),
            [
                t!(mcp_not_requested_here).to_string(),
                t!(mcp_standing_none).to_string(),
            ],
            "{listed}"
        );
    }

    /// A requested server no session here starts is said to hold no grant, with the reason where
    /// its row does not already give one: a program nothing resolves, a server the managed layer
    /// refuses, and a declaration that cannot be used.
    #[test]
    fn list_says_a_requested_server_no_session_here_starts_holds_no_grant() {
        let directory = scratch("cli-mcp-list-withheld");
        std::fs::write(
            mcp::declarations_file(&directory),
            r#"{"servers": {
                "local": {"transport": "stdio", "argv": ["local-mcp"]},
                "maps": {"transport": "http", "url": "https://maps.example/mcp"},
                "leaky": {"transport": "stdio", "argv": ["x"], "variables": ["TOKEN"],
                    "env": {"TOKEN": "hunter2"}}
            }}"#,
        )
        .expect("mcp.json");
        std::fs::write(
            directory.join("managed.json"),
            r#"{"mcp": {"allow": [{"command": ["/opt/docs-mcp"]}]}}"#,
        )
        .expect("managed.json");
        let here = requesting(&directory, &["local", "maps", "leaky"]);
        let file = &requested_by();

        let (outcome, listed) = typing_in(&directory, &here, &["list"], "");
        assert_eq!(
            outcome.map_err(|(ending, _)| ending),
            Err(Ending::Configuration),
            "{listed}"
        );
        assert_eq!(
            under(&listed, "local").first().copied(),
            Some(
                t!(
                    mcp_requested_withheld,
                    file = file,
                    reason = t!(servers_program_without_path, program = "local-mcp")
                )
                .as_str()
            ),
            "{listed}"
        );
        let not_started = t!(mcp_requested_not_started, file = file);
        assert_eq!(
            under(&listed, "maps").first().copied(),
            Some(not_started.as_str()),
            "{listed}"
        );
        assert_eq!(
            under(&listed, "leaky").first().copied(),
            Some(not_started.as_str()),
            "{listed}"
        );
        assert!(!listed.contains("hunter2"), "{listed}");
    }

    /// A control character in the directory or in a settings file's path is shown as its picture,
    /// so a name cannot write a row of its own in `list` or in `doctor`.
    #[test]
    fn a_control_character_in_a_path_cannot_write_a_row() {
        let directory = scratch("cli-mcp-list-pictured");
        let (outcome, _) = typing(
            &directory,
            &["add", "maps", "--http", "https://maps.example/mcp"],
            "n\n",
        );
        assert!(outcome.is_ok(), "{outcome:?}");
        let project = directory.join("app\nweather  stdio  approved");
        let here = Here {
            project: project.clone(),
            requested: vec![
                (project.join("maps\n.json"), "maps".to_string()),
                (project.join("calendar\n.json"), "calendar".to_string()),
            ],
        };

        let (outcome, listed) = typing_in(&directory, &here, &["list"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(
            listed.lines().all(|line| !line.starts_with("weather")),
            "{listed}"
        );
        for pictured in [
            "app\u{240a}weather",
            "maps\u{240a}.json",
            "calendar\u{240a}.json",
        ] {
            assert!(listed.contains(pictured), "{pictured}: {listed}");
        }

        let home = Home {
            directory: Some(directory.clone()),
            writable: false,
        };
        let (lines, _) = examined(&home, &Managed::default(), Ok(here));
        assert!(lines.iter().all(|line| !line.contains('\n')), "{lines:?}");
    }

    /// LAYER-3: the state directory, the file a write could not replace and the error for a working
    /// directory that cannot be read are text the environment or a checkout chose, and reach the
    /// screen and a refusal as pictures. A path printed as it stands lets a name recolour the
    /// terminal or start a line of its own.
    #[cfg(unix)]
    #[test]
    fn a_control_character_in_a_name_an_mcp_command_prints_is_drawn_as_its_picture() {
        let name = "state\u{1b}[31m\u{7}";
        let pictured = "state\u{241b}[31m\u{2407}";
        let clean = |text: &str| text.chars().all(|c| !c.is_control() || c == '\n');

        let directory = scratch(&format!("cli-mcp-drawn-{name}"));
        let (outcome, screen) = typing(&directory, ADD, "n\n");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(clean(&screen) && screen.contains(pictured), "{screen:?}");
        for args in [&["get", "weather"][..], &["list"]] {
            let (outcome, screen) = typing(&directory, args, "");
            assert!(outcome.is_ok(), "{args:?}: {outcome:?}");
            assert!(clean(&screen), "{args:?}: {screen:?}");
            assert!(screen.contains(pictured), "{args:?}: {screen:?}");
        }
        let home = Home {
            directory: Some(directory.clone()),
            writable: false,
        };
        let here = Here {
            project: checkout(&directory),
            requested: Vec::new(),
        };
        let (lines, _) = examined(&home, &Managed::default(), Ok(here));
        assert!(lines.iter().all(|line| clean(line)), "{lines:?}");
        assert!(lines[0].contains(pictured), "{lines:?}");

        // The declarations cannot be read: the refusal names the file.
        let unreadable = scratch(&format!("cli-mcp-drawn-unreadable-{name}"));
        std::fs::create_dir(mcp::declarations_file(&unreadable)).expect("a directory for a file");
        let (outcome, _) = typing(&unreadable, &["list"], "");
        let (_, said) = outcome.expect_err("a directory was read as the declarations");
        assert!(clean(&said) && said.contains(pictured), "{said:?}");

        // A write that cannot replace the approvals file: the refusal names it.
        let unwritable = scratch(&format!("cli-mcp-drawn-unwritable-{name}"));
        std::fs::create_dir(mcp::approvals_file(&unwritable)).expect("a directory for a file");
        let (outcome, _) = typing(&unwritable, ADD, "n\n");
        let (_, said) = outcome.expect_err("a directory was replaced by a file");
        assert!(clean(&said) && said.contains(pictured), "{said:?}");

        // A working directory that cannot be read: the error is the environment's own text.
        let mut person = Person {
            answers: "".as_bytes(),
            screen: Vec::new(),
            present: true,
        };
        let outcome = run(
            &words(&["enable", "weather", "-s", "project"]),
            Err("gone\u{1b}[31m"),
            &Home {
                directory: Some(directory.clone()),
                writable: true,
            },
            &Managed::default(),
            &|| unreachable!("enable reports on no session"),
            &mut person,
        );
        let (_, said) = outcome.expect_err("there was no working directory");
        assert!(
            clean(&said) && said.contains("gone\u{241b}[31m"),
            "{said:?}"
        );
    }

    /// LAYER-3: `approve` and `enable` take an alias without checking it against `is_alias`, and the
    /// refusal that repeats it writes it quoted and escaped, so an escape pasted into the alias
    /// reaches the terminal as text. Rejects: `not_declared` interpolating the alias as it stands.
    /// The sites that name a declared alias (`mcp_enabled`, `mcp_recorded`, `mcp_left_unapproved`)
    /// go through the same `shown` and are reasoned only: `add` refuses an alias that fails
    /// `is_alias`, so no test here can declare one that carries an escape.
    #[test]
    fn an_alias_pasted_into_approve_or_enable_is_not_printed_with_its_control_characters() {
        let directory = scratch("cli-mcp-alias-approve-enable");
        let (outcome, _) = typing(&directory, ADD, "n\n");
        assert!(outcome.is_ok(), "{outcome:?}");
        for args in [
            &["approve", "wea\u{1b}[31mther"][..],
            &["enable", "wea\u{1b}[31mther", "-s", "local"],
            &["enable", "wea\u{7}ther"],
        ] {
            let (outcome, screen) = typing(&directory, args, "y\n");
            let (ending, said) = outcome.expect_err("an alias nobody declared was accepted");
            assert_eq!(ending, Ending::Argument, "{args:?}");
            for text in [&said, &screen] {
                assert!(
                    text.chars().all(|c| !c.is_control() || c == '\n'),
                    "{args:?}: {text:?}"
                );
            }
            assert!(said.contains("wea"), "{args:?}: {said:?}");
        }
    }

    /// LAYER-3: a name typed after `--bearer-env`, `--header-env` or `--tools` can be pasted with an
    /// escape in it, and the refusal that repeats it escapes it rather than printing it.
    /// Rejects: `problem` interpolating the name as it stands, which lets the name recolour the
    /// terminal or start a line of its own.
    #[test]
    fn a_name_typed_into_a_refused_declaration_is_not_printed_with_its_control_characters() {
        let directory = scratch("cli-mcp-problem-names");
        let name = "A\u{1b}[31m";
        for flags in [
            &["--bearer-env", name, "--bearer-env", name][..],
            &[
                "--header-env",
                &format!("{name}=V"),
                "--header-env",
                &format!("{name}=W"),
            ],
            &["--tools", &format!("{name},get")],
        ] {
            let mut args = vec!["add", "weather", "--http", "https://weather.example/mcp"];
            args.extend_from_slice(flags);
            let (outcome, screen) = typing(&directory, &args, "n\n");
            let (_, said) = outcome.expect_err("a name with an escape in it was accepted");
            assert!(screen.is_empty(), "{screen:?}");
            assert!(said.chars().all(|c| !c.is_control()), "{flags:?}: {said:?}");
            assert!(said.contains("\\u{1b}[31m"), "{flags:?}: {said:?}");
        }
    }

    /// `doctor` reports the rows `list` does, under one heading naming the file and the directory,
    /// and fails where `list` does, on declarations it cannot read or use. A state directory that
    /// declares nothing, or a machine with none, is no failure.
    #[test]
    fn doctor_reports_what_list_does_and_fails_where_it_does() {
        let directory = scratch("cli-mcp-examined");
        let here = requesting(&directory, &["weather"]);
        let home = Home {
            directory: Some(directory.clone()),
            writable: false,
        };
        let managed = Managed::default();
        let again = || {
            Ok(Here {
                project: here.project.clone(),
                requested: here.requested.clone(),
            })
        };
        let path = mcp::declarations_file(&directory).display().to_string();
        let project = here.project.display().to_string();

        let (lines, failed) = examined(&home, &managed, again());
        assert!(!failed, "{lines:?}");
        assert_eq!(
            lines[0],
            t!(
                doctor_mcp_none,
                path = path.clone(),
                project = project.clone()
            )
        );
        assert!(
            lines[1].ends_with(&t!(mcp_requested_undeclared, file = requested_by())),
            "{lines:?}"
        );

        let (outcome, _) = typing(
            &directory,
            &["add", "weather", "--http", "https://weather.example/mcp"],
            "y\n",
        );
        assert!(outcome.is_ok(), "{outcome:?}");
        let (lines, failed) = examined(&home, &managed, again());
        assert!(!failed, "{lines:?}");
        let (_, listed) = typing_in(&directory, &here, &["list"], "");
        assert_eq!(
            lines,
            std::iter::once(t!(
                doctor_mcp_servers,
                path = path.clone(),
                project = project.clone()
            ))
            .chain(listed.lines().skip(2).map(str::to_string))
            .collect::<Vec<_>>(),
            "{listed}"
        );

        std::fs::write(
            mcp::declarations_file(&directory),
            r#"{"servers": {"weather": {"transport": "stdio"}}}"#,
        )
        .expect("mcp.json");
        let (lines, failed) = examined(&home, &managed, again());
        assert!(failed, "an unusable declaration: {lines:?}");

        std::fs::write(mcp::declarations_file(&directory), "not json").expect("mcp.json");
        let (lines, failed) = examined(&home, &managed, again());
        assert!(failed, "an unreadable file: {lines:?}");
        assert_eq!(lines.len(), 1, "{lines:?}");

        let nowhere = Home {
            directory: None,
            writable: false,
        };
        let (lines, failed) = examined(&nowhere, &managed, again());
        assert!(!failed);
        assert_eq!(lines, [no_state_directory()]);
    }

    #[test]
    fn a_yes_at_the_question_records_the_digest_and_nothing_else_does() {
        for (typed, recorded) in [("y\n", true), ("n\n", false), ("\n", false), ("", false)] {
            let directory = scratch("cli-mcp-answer");
            let (outcome, _) = typing(&directory, ADD, typed);
            assert!(outcome.is_ok(), "{typed:?}: {outcome:?}");
            assert_eq!(approved(&directory, &weather()), recorded, "{typed:?}");
        }
    }

    #[test]
    fn approve_records_only_on_a_yes_and_a_no_ends_refused() {
        let directory = scratch("cli-mcp-approve");
        let (outcome, _) = typing(&directory, ADD, "n\n");
        assert!(outcome.is_ok());
        let (outcome, _) = typing(&directory, &["approve", "weather"], "n\n");
        assert_eq!(outcome.map_err(|(ending, _)| ending), Err(Ending::Refused));
        assert!(!approved(&directory, &weather()));
        let (outcome, _) = typing(&directory, &["approve", "weather"], "y\n");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(approved(&directory, &weather()));
    }

    /// SERVERS-3: a bare `--` starts the program as `--stdio --` does, which is how `claude mcp add`
    /// spells it, with the flags before it read the same and every word after it the server's.
    #[test]
    fn a_bare_double_dash_declares_the_program_after_it() {
        let Some(directory) = outside_any_repository("cli-mcp-bare-dashes") else {
            return;
        };
        let place = directory.to_str().unwrap();
        let declared_by = |flags: &[&str]| declared(&words(flags), 1, &mut None).ok();

        assert_eq!(
            declared_by(&["--", "npx", "-y", "weather-mcp"]),
            Some(weather())
        );
        let flagged = Declaration::stdio(
            words(&["/opt/srv", "--http", "x"]),
            words(&["TOKEN"]),
            Some(place.to_string()),
        )
        .unwrap();
        assert_eq!(
            declared_by(&[
                "--env", "TOKEN", "--dir", place, "--", "/opt/srv", "--http", "x"
            ]),
            Some(flagged)
        );

        let refused = |flags: &[&str]| match declared(&words(flags), 1, &mut None) {
            Err(Refusal::Said((Ending::Argument, said))) => said,
            _ => panic!("{flags:?} was not refused as an argument"),
        };
        assert_eq!(refused(&["--"]), t!(mcp_stdio_needs_a_program).to_string());
        assert_eq!(
            refused(&["--http", "https://mcp.example.com/mcp", "--", "npx"]),
            t!(mcp_two_transports).to_string()
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// SERVERS-10: a server may write the directory `--dir` names, and git runs the commands a
    /// repository names, unconfined. So `add` declares no directory inside a repository, and says
    /// which repository, rather than leaving the refusal to the first session.
    #[test]
    fn add_declares_no_directory_inside_a_repository() {
        let Some(root) = outside_any_repository("cli-mcp-dir-in-a-repository") else {
            return;
        };
        let inside = root.join("checkout").join("server");
        std::fs::create_dir_all(&inside).unwrap();
        std::fs::create_dir_all(root.join("checkout").join(".git")).unwrap();
        let typed = inside.to_str().unwrap();

        match declared(&words(&["--dir", typed, "--", "/opt/srv"]), 1, &mut None) {
            Err(Refusal::Said((Ending::Argument, said))) => assert_eq!(
                said,
                bravebot_agent::servers::in_a_repository(&inside, &root.join("checkout"))
            ),
            _ => panic!("a directory inside a repository was not refused as an argument"),
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    /// SERVERS-10: a program named by a bare name is looked for only in the `PATH` its declaration
    /// names, so `add` names `PATH` for one, once, whichever way it was typed. A program given as a
    /// path is declared with only the variables named.
    #[test]
    fn a_program_named_by_a_bare_name_is_declared_with_path() {
        for (flags, expected) in [
            (&["--", "npx", "weather-mcp"][..], &["PATH"][..]),
            (&["--stdio", "--", "npx", "weather-mcp"], &["PATH"]),
            (&["--env", "PATH", "--", "npx", "weather-mcp"], &["PATH"]),
            (
                &["--env", "TOKEN", "--", "npx", "weather-mcp"],
                &["TOKEN", "PATH"],
            ),
            (&["--", "/opt/weather-mcp"], &[]),
            (&["--", "bin/weather-mcp"], &[]),
            (&["--env", "TOKEN", "--", "/opt/weather-mcp"], &["TOKEN"]),
        ] {
            let Ok(Declaration::Stdio { variables, .. }) = declared(&words(flags), 1, &mut None)
            else {
                panic!("{flags:?} declared no local server");
            };
            assert_eq!(variables, words(expected), "{flags:?}");
        }
    }

    /// SERVERS-10: `-e` and `--env` take a value as `claude mcp add` does: a run of words up to the
    /// next flag, repeated, or joined to the flag, each `NAME=value` split at its first `=`. A name
    /// given alone is still a variable read from the environment, and a stored `PATH` is the one a
    /// bare name is looked for in, so no other is named.
    #[test]
    fn every_way_claude_code_takes_a_value_stores_it() {
        let stored = |variables: &[&str], env: &[(&str, &str)]| {
            let env = env
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect();
            Declaration::stdio(words(&["/opt/srv"]), words(variables), None)
                .and_then(|declaration| declaration.storing(env))
                .unwrap()
        };
        let declared_by = |flags: &[&str]| {
            let typed = [flags, &["--", "/opt/srv"]].concat();
            declared(&words(&typed), 1, &mut None).ok()
        };
        let both = stored(&[], &[("A", "1"), ("B", "2")]);
        for flags in [
            &["-e", "A=1", "B=2"][..],
            &["-e", "A=1", "-e", "B=2"],
            &["--env", "A=1", "--env=B=2"],
            &["-eA=1", "-eB=2"],
            &["-e", "B=2", "--env", "A=1"],
        ] {
            assert_eq!(declared_by(flags), Some(both.clone()), "{flags:?}");
        }
        for (flags, expected) in [
            (&["-e", "A=x=y"][..], stored(&[], &[("A", "x=y")])),
            (&["-e", "A="], stored(&[], &[("A", "")])),
            (&["-e", "A=1", "-e", "B"], stored(&["B"], &[("A", "1")])),
        ] {
            assert_eq!(declared_by(flags), Some(expected), "{flags:?}");
        }

        let path = Declaration::stdio(words(&["npx", "weather-mcp"]), Vec::new(), None)
            .and_then(|declaration| {
                declaration.storing([("PATH".into(), "/opt/bin".into())].into())
            })
            .unwrap();
        let typed = words(&["-e", "PATH=/opt/bin", "--", "npx", "weather-mcp"]);
        assert_eq!(declared(&typed, 1, &mut None).ok(), Some(path));
    }

    /// SERVERS-10: a word `-e` cannot read as `NAME=value`, or as a name given alone, is named by
    /// its place in what was typed and never repeated, since it may be a value. A variable given
    /// twice, stored or read, and a value for a remote server are refused by name.
    #[test]
    fn a_word_an_env_flag_cannot_read_is_named_by_its_place_and_never_repeated() {
        let refused = |flags: &[&str]| match declared(&words(flags), 1, &mut None) {
            Err(Refusal::Said((Ending::Argument, said))) => said,
            _ => panic!("{flags:?} was not refused as an argument"),
        };
        for (flags, position) in [
            (&["-e", "A=1", "sk_live_x", "--", "/opt/srv"][..], 4),
            (&["-e", "STRIPE_KEY", "sk_live_x", "--", "/opt/srv"], 3),
            (&["-e", "1A=sk_live_x", "--", "/opt/srv"], 3),
            (&["--env=sk-live-x", "--", "/opt/srv"], 2),
            (&["-esk-live-x", "--", "/opt/srv"], 2),
        ] {
            let said = refused(flags);
            let expected = t!(mcp_env_word_refused, position = position).to_string();
            assert_eq!(said, expected, "{flags:?}");
            assert!(
                !said.contains("live"),
                "{flags:?} repeated the value: {said}"
            );
        }
        for flags in [
            &["-e", "--", "/opt/srv"][..],
            &["--env=", "--", "/opt/srv"],
            &["-e"],
            &["--http", "https://mcp.example.com/mcp", "-e"],
        ] {
            assert_eq!(
                refused(flags),
                t!(mcp_env_needs_a_name).to_string(),
                "{flags:?}"
            );
        }

        let found = |flags: &[&str]| match declared(&words(flags), 1, &mut None) {
            Err(Refusal::Problem(found)) => found,
            _ => panic!("{flags:?} spelled no problem"),
        };
        for flags in [
            &["-e", "A=1", "A=2", "--", "/opt/srv"][..],
            &["-e", "A", "-e", "A", "--", "/opt/srv"],
            &["-e", "A", "-e", "A=2", "--", "/opt/srv"],
            &["-e", "A=2", "-e", "A", "--", "/opt/srv"],
        ] {
            assert_eq!(found(flags), Problem::Twice("A".into()), "{flags:?}");
        }
        let remote = ["--http", "https://mcp.example.com/mcp", "-e", "A=1"];
        assert_eq!(found(&remote), Problem::Remote("env"));
    }

    /// SERVERS-18: `--bearer-env` and `--header-env` are parsed for HTTP declarations,
    /// read environment variable names, and are refused for stdio declarations.
    #[test]
    fn http_bearer_and_header_env_flags_are_parsed_and_refused_for_stdio() {
        let parse = |flags: &[&str]| {
            declared(&words(flags), 1, &mut None)
                .unwrap_or_else(|_| panic!("{flags:?} was refused"))
        };
        let http = parse(&[
            "--http",
            "https://mcp.example.com/mcp",
            "--bearer-env",
            "API_KEY",
            "--header-env",
            "X-Custom=MY_HEADER",
        ]);
        assert_eq!(http.bearer_env(), Some("API_KEY"));
        assert_eq!(
            http.env_http_headers()
                .find(|(k, _)| *k == "X-Custom")
                .map(|(_, v)| v),
            Some("MY_HEADER")
        );

        let http_eq = parse(&[
            "--http",
            "https://mcp.example.com/mcp",
            "--bearer-env=TOKEN",
            "--header-env=X-Another=VAR2",
        ]);
        assert_eq!(http_eq.bearer_env(), Some("TOKEN"));
        assert_eq!(
            http_eq
                .env_http_headers()
                .find(|(k, _)| *k == "X-Another")
                .map(|(_, v)| v),
            Some("VAR2")
        );

        let refused = |flags: &[&str]| match declared(&words(flags), 1, &mut None) {
            Err(Refusal::Said((Ending::Argument, said))) => said,
            _ => panic!("{flags:?} was not refused as an argument"),
        };
        for flags in [
            &["--http", "https://mcp.example.com/mcp", "--bearer-env"][..],
            &["--http", "https://mcp.example.com/mcp", "--bearer-env="],
        ] {
            assert_eq!(
                refused(flags),
                t!(mcp_bearer_env_needs_a_name).to_string(),
                "{flags:?}"
            );
        }

        for flags in [
            &["--http", "https://mcp.example.com/mcp", "--header-env"][..],
            &["--http", "https://mcp.example.com/mcp", "--header-env="],
            &[
                "--http",
                "https://mcp.example.com/mcp",
                "--header-env",
                "no_equals",
            ],
            &[
                "--http",
                "https://mcp.example.com/mcp",
                "--header-env",
                "=VAR",
            ],
            &[
                "--http",
                "https://mcp.example.com/mcp",
                "--header-env",
                "HEADER=",
            ],
        ] {
            assert_eq!(
                refused(flags),
                t!(mcp_header_env_needs_a_pair).to_string(),
                "{flags:?}"
            );
        }

        let found = |flags: &[&str]| match declared(&words(flags), 1, &mut None) {
            Err(Refusal::Problem(found)) => found,
            _ => panic!("{flags:?} spelled no problem"),
        };
        for flags in [
            &[
                "--http",
                "https://mcp.example.com/mcp",
                "--bearer-env",
                "A",
                "--bearer-env",
                "B",
            ][..],
            &[
                "--http",
                "https://mcp.example.com/mcp",
                "--bearer-env=A",
                "--bearer-env=B",
            ],
        ] {
            assert_eq!(found(flags), Problem::Twice("B".into()), "{flags:?}");
        }

        for flags in [
            &[
                "--http",
                "https://mcp.example.com/mcp",
                "--header-env",
                "X-A=1",
                "--header-env",
                "X-A=2",
            ][..],
            &[
                "--http",
                "https://mcp.example.com/mcp",
                "--header-env=X-A=1",
                "--header-env=X-A=2",
            ],
        ] {
            assert_eq!(found(flags), Problem::Twice("X-A".into()), "{flags:?}");
        }

        let local_bearer = ["--bearer-env", "TOKEN", "--", "/opt/srv"];
        assert_eq!(found(&local_bearer), Problem::Remote("env_http_headers"));

        let local_header = ["--header-env", "X-Key=VAR", "--", "/opt/srv"];
        assert_eq!(found(&local_header), Problem::Remote("env_http_headers"));
    }

    /// `--startup-timeout` and `--tool-timeout` take whole seconds, on either transport, and a word
    /// that is not a number of seconds in range is refused naming the key the file spells it with.
    #[test]
    fn the_timeout_flags_set_the_declarations_bounds_and_refuse_what_is_not_seconds() {
        let timeouts = |flags: &[&str]| {
            declared(&words(flags), 1, &mut None)
                .unwrap_or_else(|_| panic!("{flags:?} was refused"))
                .timeouts()
        };
        let local = timeouts(&[
            "--startup-timeout",
            "5",
            "--tool-timeout",
            "300",
            "--",
            "/opt/srv",
        ]);
        assert_eq!((local.startup, local.tool), (Some(5), Some(300)));
        let remote = timeouts(&[
            "--http",
            "https://mcp.example.com/mcp",
            "--tool-timeout",
            "9",
        ]);
        assert_eq!((remote.startup, remote.tool), (None, Some(9)));
        assert!(timeouts(&["--", "/opt/srv"]).is_default());

        let found = |flags: &[&str]| match declared(&words(flags), 1, &mut None) {
            Err(Refusal::Problem(found)) => found,
            _ => panic!("{flags:?} spelled no problem"),
        };
        for flags in [
            &["--tool-timeout", "soon", "--", "/opt/srv"][..],
            &["--tool-timeout", "0", "--", "/opt/srv"],
            &["--tool-timeout", "3601", "--", "/opt/srv"],
            &["--tool-timeout", "-5", "--", "/opt/srv"],
            &["--http", "https://mcp.example.com/mcp", "--tool-timeout"],
        ] {
            assert_eq!(
                found(flags),
                Problem::Timeout("tool_timeout_secs"),
                "{flags:?}"
            );
        }
        assert_eq!(
            found(&["--startup-timeout", "0", "--", "/opt/srv"]),
            Problem::Timeout("startup_timeout_secs")
        );
    }

    /// `--tools` and `--exclude-tools` set tool allow and deny lists on either transport, and
    /// empty lists or invalid tool names are refused.
    #[test]
    fn the_tool_filter_flags_set_allow_and_deny_lists_and_refuse_invalid_inputs() {
        let declared_by = |flags: &[&str]| declared(&words(flags), 1, &mut None).ok();

        let local = declared_by(&[
            "--tools",
            "weather,forecast",
            "--exclude-tools",
            "alerts",
            "--",
            "/opt/srv",
        ])
        .unwrap();
        assert_eq!(local.tools(), &["weather", "forecast"]);
        assert_eq!(local.exclude_tools(), &["alerts"]);

        let remote = declared_by(&[
            "--http",
            "https://mcp.example.com/mcp",
            "--tools=search,get",
            "--exclude-tools=delete",
        ])
        .unwrap();
        assert_eq!(remote.tools(), &["search", "get"]);
        assert_eq!(remote.exclude_tools(), &["delete"]);

        let spaced = declared_by(&[
            "--tools",
            "tool1",
            "tool2",
            "--exclude-tools",
            "tool3",
            "tool4",
            "--",
            "/opt/srv",
        ])
        .unwrap();
        assert_eq!(spaced.tools(), &["tool1", "tool2"]);
        assert_eq!(spaced.exclude_tools(), &["tool3", "tool4"]);

        let refused = |flags: &[&str]| match declared(&words(flags), 1, &mut None) {
            Err(Refusal::Said((Ending::Argument, said))) => said,
            _ => panic!("{flags:?} was not refused as an argument"),
        };
        assert_eq!(
            refused(&["--tools", "--", "/opt/srv"]),
            t!(mcp_tools_needs_a_list).to_string()
        );
        assert_eq!(
            refused(&["--tools=", "--", "/opt/srv"]),
            t!(mcp_tools_needs_a_list).to_string()
        );
        assert_eq!(
            refused(&["--tools", "", "--", "/opt/srv"]),
            t!(mcp_tools_needs_a_list).to_string()
        );
        assert_eq!(
            refused(&["--exclude-tools", "--", "/opt/srv"]),
            t!(mcp_exclude_tools_needs_a_list).to_string()
        );
        assert_eq!(
            refused(&["--exclude-tools=", "--", "/opt/srv"]),
            t!(mcp_exclude_tools_needs_a_list).to_string()
        );
        assert_eq!(
            refused(&["--exclude-tools", "", "--", "/opt/srv"]),
            t!(mcp_exclude_tools_needs_a_list).to_string()
        );

        let problem = |flags: &[&str]| match declared(&words(flags), 1, &mut None) {
            Err(Refusal::Problem(problem)) => problem,
            _ => panic!("{flags:?} did not fail with a problem"),
        };
        assert_eq!(
            problem(&["--tools", "not a valid tool name", "--", "/opt/srv"]),
            Problem::Tool("not a valid tool name".to_string())
        );
    }

    #[test]
    fn the_question_shows_tool_allow_and_deny_filters() {
        let directory = scratch("cli-mcp-filter-shown");
        let args = [
            "add",
            "srv",
            "--tools",
            "fetch,search",
            "--exclude-tools",
            "delete",
            "--",
            "/opt/srv",
        ];
        let (_, screen) = typing(&directory, &args, "n\n");
        assert!(
            screen
                .lines()
                .any(|line| line.trim() == "tools: fetch, search"),
            "{screen}"
        );
        assert!(
            screen
                .lines()
                .any(|line| line.trim() == "exclude tools: delete"),
            "{screen}"
        );
    }

    /// SERVERS-10: `--allowed-hosts` writes a server's own host list, in either spelling, refuses
    /// what is not a host or a list, is not taken by a remote server, and the question names it.
    #[test]
    fn allowed_hosts_is_declared_on_a_local_server_and_shown_in_the_question() {
        let directory = scratch("cli-mcp-allowed-hosts");
        let declared_by = |flags: &[&str]| declared(&words(flags), 1, &mut None);
        for flags in [
            &[
                "--allowed-hosts",
                "api.mine.example, *.cdn.example",
                "--",
                "/opt/srv",
            ][..],
            &[
                "--allowed-hosts=api.mine.example,*.cdn.example",
                "--",
                "/opt/srv",
            ],
        ] {
            let local = declared_by(flags).ok().expect("a declaration");
            assert_eq!(
                local.allowed_hosts(),
                Some(&words(&["api.mine.example", "*.cdn.example"])[..])
            );
        }
        assert_eq!(
            declared_by(&["--", "/opt/srv"])
                .ok()
                .unwrap()
                .allowed_hosts(),
            None
        );

        let refused = |flags: &[&str]| declared_by(flags).expect_err("refused");
        for flags in [
            &["--allowed-hosts", "--", "/opt/srv"][..],
            &["--allowed-hosts=", "--", "/opt/srv"],
            &["--allowed-hosts", " , ", "--", "/opt/srv"],
        ] {
            match refused(flags) {
                Refusal::Said((Ending::Argument, said)) => {
                    assert_eq!(
                        said,
                        t!(mcp_allowed_hosts_needs_a_list).to_string(),
                        "{flags:?}"
                    )
                }
                _ => panic!("{flags:?} was not refused as an argument"),
            }
        }
        assert!(matches!(
            refused(&["--allowed-hosts", "*", "--", "/opt/srv"]),
            Refusal::Problem(Problem::Hosts(entry)) if entry == "*"
        ));
        assert!(matches!(
            refused(&[
                "--http",
                "https://mcp.example.com/mcp",
                "--allowed-hosts",
                "a.example"
            ]),
            Refusal::Problem(Problem::Remote("allowed_hosts"))
        ));

        let args = [
            "add",
            "srv",
            "--allowed-hosts",
            "api.mine.example,*.cdn.example",
            "--",
            "/opt/srv",
        ];
        let (_, screen) = typing(&directory, &args, "n\n");
        assert!(
            screen
                .lines()
                .any(|line| line.trim() == "may reach only: api.mine.example, *.cdn.example"),
            "{screen}"
        );
    }

    /// `--openshell` names the image a local server runs in. Its program is looked for in the image,
    /// so no `PATH` is asked for; what a session would refuse to start, a variable, a directory or
    /// a remote server, is refused here; and an image is required.
    #[test]
    fn the_openshell_flag_names_the_image_of_a_local_server_and_asks_for_no_path() {
        let declared_by = |flags: &[&str]| declared(&words(flags), 1, &mut None);
        let openshell = |image: &str| mcp::Backend::OpenShell {
            image: image.to_string(),
        };

        for flags in [
            &[
                "--openshell",
                "python:3.13-slim",
                "--",
                "python3",
                "-u",
                "server.py",
            ][..],
            &[
                "--openshell=python:3.13-slim",
                "--",
                "python3",
                "-u",
                "server.py",
            ],
        ] {
            let declaration = declared_by(flags).ok().expect("declared");
            assert_eq!(declaration.backend(), &openshell("python:3.13-slim"));
            let Declaration::Stdio { variables, .. } = &declaration else {
                panic!("{declaration:?} is not a local server");
            };
            assert!(variables.is_empty(), "{variables:?}");
        }
        let native = declared_by(&["--", "python3"]).ok().expect("declared");
        assert_eq!(native.backend(), &mcp::Backend::Native);

        for flags in [
            &["--openshell", "--", "python3"][..],
            &["--openshell=", "--", "python3"],
            &["--openshell", "img", "-e", "TOKEN", "--", "python3"],
            &["--openshell", "img", "-e", "TOKEN=x", "--", "python3"],
            &["--openshell", "img", "--dir", "/tmp", "--", "python3"],
        ] {
            assert!(
                matches!(
                    declared_by(flags),
                    Err(Refusal::Said((Ending::Argument, _)))
                ),
                "{flags:?} was taken"
            );
        }
        assert!(matches!(
            declared_by(&[
                "--openshell",
                "img",
                "--http",
                "https://mcp.example.com/mcp"
            ]),
            Err(Refusal::Problem(Problem::Remote("backend")))
        ));
    }

    /// SERVERS-31: `--provider <name>=<host>[,<host>...]` is repeatable, spaced or joined, and
    /// names a provider and its token hosts beside `--openshell`. A flag with no pair is refused as
    /// an argument; a provider without `--openshell`, on a remote server, naming a host
    /// `--allowed-hosts` did not give, or breaking a rule of the declaration is refused by the
    /// check a session refuses it with, in its words; after `--` the word is the server's own; and
    /// what is taken is written to the file. The regressions it rejects are a flag that keeps only
    /// its last provider, one that binds a host the server may not reach, and one the native or
    /// remote transport takes silently.
    #[test]
    fn the_provider_flag_names_a_provider_and_its_token_hosts_beside_openshell() {
        let declared_by = |flags: &[&str]| declared(&words(flags), 1, &mut None);
        let provider = |name: &str, hosts: &[&str]| mcp::Provider {
            name: name.to_string(),
            hosts: hosts.iter().map(|host| host.to_string()).collect(),
        };
        let in_openshell = |more: &[&'static str]| {
            let mut flags = vec![
                "--openshell",
                "python:3.13-slim",
                "--allowed-hosts",
                "api.github.com,uploads.github.com,httpbin.org,a.example,b.example",
            ];
            flags.extend_from_slice(more);
            flags.extend_from_slice(&["--", "python3"]);
            flags
        };
        let taken = declared_by(&in_openshell(&[
            "--provider",
            "my-github=api.github.com, uploads.github.com",
            "--provider=bin=httpbin.org",
        ]))
        .ok()
        .expect("declared");
        assert_eq!(
            taken.providers(),
            &[
                provider("my-github", &["api.github.com", "uploads.github.com"]),
                provider("bin", &["httpbin.org"])
            ]
        );
        let past = declared_by(
            &in_openshell(&[])
                .into_iter()
                .chain(["--provider", "gh=x"])
                .collect::<Vec<_>>(),
        )
        .ok()
        .expect("declared");
        assert!(past.providers().is_empty());

        for more in [
            &["--provider"][..],
            &["--provider="],
            &["--provider", "--tools", "a"],
            &["--provider", "gh"],
            &["--provider", "=api.github.com"],
            &["--provider", "gh="],
            &["--provider", "gh=,"],
        ] {
            let refused = declared_by(&in_openshell(more));
            assert!(
                matches!(&refused, Err(Refusal::Said((Ending::Argument, said))) if *said == t!(mcp_provider_needs_a_pair)),
                "{more:?} was taken"
            );
        }
        for (more, found) in [
            (&["--provider", "gh=github.com"][..], Problem::Providers),
            (&["--provider", "Gh=api.github.com"], Problem::Providers),
            (
                &[
                    "--provider",
                    "gh=api.github.com",
                    "--provider",
                    "gh=httpbin.org",
                ],
                Problem::Providers,
            ),
            (
                &[
                    "--provider",
                    "p1=api.github.com",
                    "--provider",
                    "p2=uploads.github.com",
                    "--provider",
                    "p3=httpbin.org",
                    "--provider",
                    "p4=a.example",
                    "--provider",
                    "p5=b.example",
                ],
                Problem::Providers,
            ),
        ] {
            assert!(
                matches!(declared_by(&in_openshell(more)), Err(Refusal::Problem(ref got)) if *got == found),
                "{more:?}"
            );
        }
        for (flags, found) in [
            (
                &[
                    "--openshell",
                    "img",
                    "--provider",
                    "gh=api.github.com",
                    "--",
                    "python3",
                ][..],
                Problem::Providers,
            ),
            (
                &[
                    "--allowed-hosts",
                    "api.github.com",
                    "--provider",
                    "gh=api.github.com",
                    "--",
                    "python3",
                ],
                Problem::ProvidersWithoutOpenShell,
            ),
            (
                &[
                    "--provider",
                    "gh=api.github.com",
                    "--http",
                    "https://mcp.example.com/mcp",
                ],
                Problem::Remote("providers"),
            ),
        ] {
            assert!(
                matches!(declared_by(flags), Err(Refusal::Problem(ref got)) if *got == found),
                "{flags:?}"
            );
        }
        // Each refusal is said in the words a session uses for it.
        assert_eq!(
            problem(&Problem::ProvidersWithoutOpenShell),
            t!(mcp_problem_providers_without_openshell)
        );
        let said = problem(&Problem::Providers);
        assert_eq!(
            said,
            t!(
                mcp_problem_providers,
                most = mcp::MAX_PROVIDERS,
                longest = mcp::MAX_PROVIDER_NAME
            )
        );
        assert!(
            said.contains("at most 4") && said.contains("allowed_hosts"),
            "{said}"
        );

        let directory = scratch("cli-mcp-add-provider");
        let here = requesting(&directory, &[]);
        const PINNED: &str = "python:3.13-slim@sha256:ae14d4ce8771606477a81446e7ef429edd6762305fc50c84507c1041fa8285d1";
        let (outcome, _) = typing_in(
            &directory,
            &here,
            &[
                "add",
                "github",
                "--openshell",
                PINNED,
                "--allowed-hosts",
                "api.github.com,httpbin.org",
                "--provider",
                "my-github=api.github.com",
                "--",
                "python3",
            ],
            "n\n",
        );
        assert!(outcome.is_ok(), "{outcome:?}");
        let written = std::fs::read_to_string(mcp::declarations_file(&directory)).unwrap();
        assert_eq!(
            Declarations::parse(&written)
                .unwrap()
                .get("github")
                .unwrap()
                .declaration
                .unwrap()
                .providers(),
            &[provider("my-github", &["api.github.com"])],
            "{written}"
        );
    }

    /// SERVERS-29: `--event-sender` is repeatable, spaced or joined, one sender a flag, and lists
    /// the senders as written, each once. A flag with no word, an empty joined word, a spaced word
    /// that is the next flag, and a sender that is not a plain name are refused; a remote server
    /// takes none; after `--` the word is the server's own argument. The regressions it rejects are a
    /// flag that keeps only its last word, one that swallows the next flag as a name, one honoured
    /// past `--`, and one the remote transport drops.
    #[test]
    fn the_event_sender_flag_lists_each_sender_once_and_takes_one_word() {
        let declared_by = |flags: &[&str]| declared(&words(flags), 1, &mut None);

        let both = declared_by(&[
            "--event-sender",
            "alice",
            "--event-sender=@build bot",
            "--event-sender",
            "alice",
            "--ask-every-call",
            "--",
            "/opt/srv",
        ])
        .ok()
        .unwrap();
        assert_eq!(both.event_senders(), &["alice", "@build bot"]);
        assert!(both.asks_every_call(), "the next flag was swallowed");

        let silent = declared_by(&["--", "/opt/srv", "--event-sender", "alice"])
            .ok()
            .unwrap();
        assert!(
            silent.event_senders().is_empty(),
            "a word after `--` was read"
        );

        let missing = t!(mcp_event_sender_needs_a_name).to_string();
        for flags in [
            &["--event-sender", "--", "/opt/srv"][..],
            &["--event-sender=", "--", "/opt/srv"],
            &["--event-sender", "--ask-every-call", "--", "/opt/srv"],
        ] {
            assert_eq!(outcome(flags), missing, "{flags:?}");
        }
        assert_eq!(
            outcome(&["--event-sender=a\nb", "--", "/opt/srv"]),
            "EventSenders"
        );
        assert_eq!(
            outcome(&[
                "--http",
                "https://mcp.example.com/mcp",
                "--event-sender",
                "alice"
            ]),
            "Remote(\"event_senders\")"
        );
    }

    /// SERVERS-29, D13: `add` writes the list, the question says which senders the server may leave
    /// events from, and `get` and `list` say it again in the same words, and the digest an approval
    /// binds to changes with the list. A server that lists none draws no such line. The regressions
    /// it rejects are a list that is read and not written, one the question leaves out (an approval
    /// of a server whose reach was never shown), one `get` or `list` leave out, and a list that is
    /// not in the digest.
    #[test]
    fn add_writes_the_event_senders_and_the_question_get_and_list_say_them() {
        let directory = scratch("cli-mcp-event-senders");
        let here = requesting(&directory, &[]);
        let said = t!(mcp_declaration_event_senders, senders = "alice, bob");
        let (outcome, screen) = typing_in(
            &directory,
            &here,
            &[
                "add",
                "chat",
                "--event-sender",
                "alice",
                "--event-sender",
                "bob",
                "--",
                "/opt/srv",
            ],
            "n\n",
        );
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(
            screen.lines().any(|line| line.trim() == said),
            "the question did not say it: {screen}"
        );
        let written = std::fs::read_to_string(mcp::declarations_file(&directory)).unwrap();
        let declared = Declarations::parse(&written)
            .unwrap()
            .get("chat")
            .unwrap()
            .declaration
            .unwrap();
        assert_eq!(declared.event_senders(), &["alice", "bob"], "{written}");
        let without = Declaration::stdio(vec!["/opt/srv".into()], Vec::new(), None).unwrap();
        assert_ne!(declared.digest(), without.digest());

        let (outcome, shown) = typing(&directory, &["get", "chat"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(shown.lines().any(|line| line.trim() == said), "{shown}");

        let (_, plain) = typing_in(
            &directory,
            &here,
            &["add", "plain", "--", "/opt/srv"],
            "n\n",
        );
        assert!(!plain.contains(&said), "{plain}");

        let (outcome, listed) = typing_in(&directory, &here, &["list"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert_eq!(listed.matches(said.as_str()).count(), 1, "{listed}");
    }

    /// SERVERS-21: `--ask-every-call` sets the property on either transport and takes no value,
    /// so the word after it is read as the next flag, and after `--` it is the server's own
    /// argument. The regressions it rejects are a flag that swallows the next word, one that is
    /// honoured past `--`, and one the remote transport drops.
    #[test]
    fn the_ask_every_call_flag_sets_the_property_on_either_transport_and_takes_no_value() {
        let declared_by = |flags: &[&str]| declared(&words(flags), 1, &mut None).ok();

        let local = declared_by(&["--ask-every-call", "--", "/opt/srv"]).unwrap();
        assert!(local.asks_every_call());
        let remote =
            declared_by(&["--http", "https://mcp.example.com/mcp", "--ask-every-call"]).unwrap();
        assert!(remote.asks_every_call());

        let followed =
            declared_by(&["--ask-every-call", "--tools", "get", "--", "/opt/srv"]).unwrap();
        assert!(followed.asks_every_call());
        assert_eq!(followed.tools(), &["get"]);

        let silent = declared_by(&["--", "/opt/srv"]).unwrap();
        assert!(!silent.asks_every_call());
        let servers = declared_by(&["--", "/opt/srv", "--ask-every-call"]).unwrap();
        assert!(!servers.asks_every_call(), "a word after `--` was read");
        let Declaration::Stdio { argv, .. } = &servers else {
            panic!("{servers:?} is not a local server");
        };
        assert_eq!(argv, &["/opt/srv", "--ask-every-call"]);

        let refused = declared_by(&["--ask-every-call=false", "--", "/opt/srv"]);
        assert!(refused.is_none(), "a value was taken");
    }

    /// What `declared` makes of `flags`, in a word each test can compare: the message of a flag that
    /// was refused as an argument, the problem a declaration was refused for, or `declared`.
    fn outcome(flags: &[&str]) -> String {
        match declared(&words(flags), 1, &mut None) {
            Ok(_) => "declared".to_string(),
            Err(Refusal::Said((Ending::Argument, said))) => said,
            Err(Refusal::Said((ending, _))) => panic!("{flags:?} ended with {ending:?}"),
            Err(Refusal::Problem(problem)) => format!("{problem:?}"),
        }
    }

    /// A flag with no `=` form refuses `--flag=value` as an unknown option and shows the flag
    /// alone, since the value may be a secret (`--http=https://user:pass@host`). `--=x` is an
    /// unknown option and not the `--` that starts a program. The regression it rejects is a
    /// split of every `--flag=value` that gives each flag an inline form it does not have, which
    /// would read `--dir=/x` as `--dir /x` and `--=x` as the program.
    #[test]
    fn a_flag_with_no_joined_form_is_an_unknown_option_that_never_repeats_its_value() {
        for (typed, flag) in [
            ("--dir=/srv/data", "--dir"),
            ("--startup-timeout=5", "--startup-timeout"),
            ("--tool-timeout=5", "--tool-timeout"),
            ("--http=https://user:pass@host.example/mcp", "--http"),
            ("--scope=user", "--scope"),
            ("--stdio=x", "--stdio"),
            ("--ask-every-call=false", "--ask-every-call"),
            ("--=x", "--"),
        ] {
            for flags in [
                vec![typed, "--", "/opt/srv"],
                vec!["--http", "https://mcp.example.com/mcp", typed],
            ] {
                let said = outcome(&flags);
                assert_eq!(
                    said,
                    t!(cli_unknown_option, flag = shown(flag)).to_string(),
                    "{flags:?}"
                );
                assert!(
                    !said.contains("pass") && !said.contains("/srv/data"),
                    "{said}"
                );
            }
        }
    }

    /// The spaced and the joined spelling of a flag differ in what each refuses and where. A
    /// `--allowed-hosts` word starting with `-` is refused spaced and read as a list joined; an
    /// `--openshell` image is the other way about for an empty word, which the joined form refuses
    /// at the flag and the spaced form passes to the declaration; a `--bearer-env` name is
    /// refused empty at the flag only joined, and a second one is refused as a repeat before an
    /// empty name is looked at when spaced. The regression they reject is one arm for both
    /// spellings that applies one spelling's check to the other.
    #[test]
    fn the_spaced_and_the_joined_spelling_of_a_flag_keep_their_own_refusals() {
        let hosts = t!(mcp_allowed_hosts_needs_a_list).to_string();
        assert_eq!(outcome(&["--allowed-hosts", "-x", "--", "/opt/srv"]), hosts);
        assert_eq!(
            outcome(&["--allowed-hosts=-x", "--", "/opt/srv"]),
            "declared"
        );
        assert_eq!(outcome(&["--allowed-hosts=", "--", "/opt/srv"]), hosts);

        let image = t!(mcp_openshell_needs_an_image).to_string();
        assert_eq!(outcome(&["--openshell", "-x", "--", "python3"]), image);
        assert_eq!(outcome(&["--openshell=", "--", "python3"]), image);
        assert_eq!(outcome(&["--openshell", "--", "python3"]), image);
        assert_eq!(
            outcome(&["--openshell", "", "--", "python3"]),
            format!("{:?}", Problem::Backend("image"))
        );
        // A joined word starting with `-` reaches the declaration, which refuses it as an image.
        assert_eq!(
            outcome(&["--openshell=-x", "--", "python3"]),
            format!("{:?}", Problem::Backend("image"))
        );

        let with = |more: &[&'static str]| {
            let mut flags = vec!["--http", "https://mcp.example.com/mcp"];
            flags.extend_from_slice(more);
            flags
        };
        let name = t!(mcp_bearer_env_needs_a_name).to_string();
        assert_eq!(outcome(&with(&["--bearer-env="])), name);
        assert_eq!(outcome(&with(&["--bearer-env=A", "--bearer-env="])), name);
        assert_eq!(
            outcome(&with(&["--bearer-env", "A", "--bearer-env", ""])),
            format!("{:?}", Problem::Twice(String::new()))
        );
        assert_eq!(
            outcome(&with(&["--bearer-env", ""])),
            format!("{:?}", Problem::Name)
        );
    }

    /// A joined flag takes its own word and no more, so the word after it is a stray word, named by
    /// its place. A spaced flag takes the value after it, and so the same word is not stray; `-e`,
    /// `--env`, `--tools` and `--exclude-tools` take every word up to the next flag. The regression
    /// it rejects is a joined flag that also takes the next word, or a spaced one that leaves it.
    #[test]
    fn a_joined_flag_takes_one_word_and_a_spaced_one_takes_the_value_after_it() {
        let stray = |position: i64| t!(mcp_add_stray_argument, position = position).to_string();
        for (joined, spaced) in [
            (
                "--allowed-hosts=a.example",
                ["--allowed-hosts", "a.example"],
            ),
            ("--openshell=img", ["--openshell", "img"]),
            ("--choice=t:a", ["--choice", "t:a"]),
            ("--bearer-env=A", ["--bearer-env", "A"]),
            ("--header-env=H=V", ["--header-env", "H=V"]),
            ("--tools=a", ["--tools", "a"]),
            ("--exclude-tools=a", ["--exclude-tools", "a"]),
            ("--env=A=1", ["--env", "A=1"]),
            ("-eA=1", ["-e", "A=1"]),
        ] {
            assert_eq!(outcome(&[joined, "word"]), stray(3), "{joined}");
            let runs = matches!(spaced[0], "--tools" | "--exclude-tools" | "--env" | "-e");
            let flags = [spaced[0], spaced[1], "word"];
            match runs {
                true => assert_ne!(outcome(&flags), stray(4), "{flags:?}"),
                false => assert_eq!(outcome(&flags), stray(4), "{flags:?}"),
            }
        }
        for list in ["--tools", "--exclude-tools"] {
            let both = declared(&words(&[list, "a", "word", "--", "/opt/srv"]), 1, &mut None)
                .ok()
                .expect("declared");
            let kept = match list {
                "--tools" => both.tools(),
                _ => both.exclude_tools(),
            };
            assert_eq!(kept, &["a", "word"], "{list}");
        }
    }

    /// SERVERS-21: `add` writes the property, the question says every call is asked about, and
    /// `get` says it again, in the same words. A declaration that does not ask draws no such line.
    /// The regression it rejects is a flag that is read and not written, which would leave a
    /// server asking no more than any other.
    #[test]
    fn add_writes_the_ask_every_call_property_and_the_question_and_get_say_it() {
        let directory = scratch("cli-mcp-ask-every-call");
        let said = "every call is asked about, and no answer to one is remembered";
        let (outcome, screen) = typing(
            &directory,
            &["add", "cookies", "--ask-every-call", "--", "/opt/srv"],
            "n\n",
        );
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(
            screen.lines().any(|line| line.trim() == said),
            "the question did not say it: {screen}"
        );
        let written = std::fs::read_to_string(mcp::declarations_file(&directory)).unwrap();
        assert!(
            Declarations::parse(&written)
                .unwrap()
                .get("cookies")
                .unwrap()
                .declaration
                .unwrap()
                .asks_every_call(),
            "{written}"
        );

        let (outcome, shown) = typing(&directory, &["get", "cookies"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(shown.lines().any(|line| line.trim() == said), "{shown}");

        let (_, plain) = typing(&directory, &["add", "plain", "--", "/opt/srv"], "n\n");
        assert!(
            !plain.contains(said),
            "a server not asked about said it: {plain}"
        );
    }

    /// SERVERS-31: `list` and `get` name each provider a server in OpenShell is given and its token
    /// hosts, in the words the question uses, under that server's row and no other.
    #[test]
    fn list_and_get_name_each_provider_and_its_token_hosts_under_the_server() {
        let directory = scratch("cli-mcp-list-providers");
        let here = requesting(&directory, &[]);
        const PINNED: &str = "python:3.13-slim@sha256:ae14d4ce8771606477a81446e7ef429edd6762305fc50c84507c1041fa8285d1";
        let said = t!(
            mcp_provider,
            provider = "my-github",
            hosts = "api.github.com"
        );
        for args in [
            &[
                "add",
                "boxed",
                "--openshell",
                PINNED,
                "--allowed-hosts",
                "api.github.com,httpbin.org",
                "--provider",
                "my-github=api.github.com",
                "--",
                "python3",
            ][..],
            &["add", "other", "--openshell", PINNED, "--", "python3"],
            &["add", "plain", "--", "/opt/srv"],
        ] {
            let (outcome, _) = typing_in(&directory, &here, args, "n\n");
            assert!(outcome.is_ok(), "{outcome:?}");
        }
        let (outcome, listed) = typing_in(&directory, &here, &["list"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        let lines: Vec<&str> = listed.lines().collect();
        let at = lines
            .iter()
            .position(|line| line.trim() == said)
            .unwrap_or_else(|| panic!("not said: {listed}"));
        let row = lines[..at]
            .iter()
            .rposition(|line| {
                !line.starts_with(' ')
                    || line.trim_start().starts_with("boxed")
                    || line.trim_start().starts_with("other")
                    || line.trim_start().starts_with("plain")
            })
            .expect("a row above it");
        assert!(lines[row].trim_start().starts_with("boxed"), "{listed}");
        assert_eq!(listed.matches(said.as_str()).count(), 1, "{listed}");

        let (outcome, shown) = typing(&directory, &["get", "boxed"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(shown.lines().any(|line| line.trim() == said), "{shown}");
        let (outcome, other) = typing(&directory, &["get", "other"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(!other.contains(said.as_str()), "{other}");
    }

    /// A server added with `--openshell` is written with its image, and `list` and `get` say it runs
    /// in OpenShell in the words the question uses, under its row and no other.
    #[test]
    fn list_and_get_say_which_server_runs_in_openshell_and_from_what_image() {
        let directory = scratch("cli-mcp-list-openshell");
        let here = requesting(&directory, &[]);
        const PINNED: &str = "python:3.13-slim@sha256:ae14d4ce8771606477a81446e7ef429edd6762305fc50c84507c1041fa8285d1";
        let said = t!(mcp_openshell, image = PINNED);
        for args in [
            &["add", "boxed", "--openshell", PINNED, "--", "python3"][..],
            &["add", "plain", "--", "/opt/srv"],
        ] {
            let (outcome, _) = typing_in(&directory, &here, args, "n\n");
            assert!(outcome.is_ok(), "{outcome:?}");
        }
        let written = std::fs::read_to_string(mcp::declarations_file(&directory)).unwrap();
        assert_eq!(
            Declarations::parse(&written)
                .unwrap()
                .get("boxed")
                .unwrap()
                .declaration
                .unwrap()
                .backend(),
            &mcp::Backend::OpenShell {
                image: PINNED.into()
            },
            "{written}"
        );

        let (outcome, listed) = typing_in(&directory, &here, &["list"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        let lines: Vec<&str> = listed.lines().collect();
        let at = lines
            .iter()
            .position(|line| line.trim() == said)
            .unwrap_or_else(|| panic!("not said: {listed}"));
        assert!(lines[at - 1].trim_start().starts_with("boxed"), "{listed}");
        assert_eq!(listed.matches(said.as_str()).count(), 1, "{listed}");

        let (outcome, shown) = typing(&directory, &["get", "boxed"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(shown.lines().any(|line| line.trim() == said), "{shown}");
    }

    /// An image `mcp add` cannot pin is refused before anything is written: the add ends on the
    /// argument with the reason, no question is asked, and no declaration file is made. A path is
    /// one such image, and is refused without asking any registry.
    #[test]
    fn an_image_add_cannot_pin_is_refused_before_anything_is_written() {
        let directory = scratch("cli-mcp-openshell-unpinnable");
        let (outcome, screen) = typing(
            &directory,
            &[
                "add",
                "boxed",
                "--openshell",
                "./server-image",
                "--",
                "python3",
            ],
            "y\n",
        );
        let (ending, said) = outcome.expect_err("an image that cannot be pinned was taken");
        assert_eq!(ending, Ending::Argument, "{said}");
        assert!(said.contains(t!(mcp_image_not_a_reference)), "{said}");
        assert!(!screen.contains("Use this MCP server"), "{screen}");
        assert!(
            !mcp::declarations_file(&directory).exists(),
            "a declaration was written for an image that was not pinned"
        );
    }

    /// A server in a sandbox whose arguments name a file on this machine is refused by `add`, in the
    /// words a session would refuse it with, and nothing is written. The file is granted only once
    /// the declaration is read against the files its arguments name, so the check before that
    /// cannot see it: `add` checks again after.
    #[test]
    fn an_openshell_server_whose_arguments_name_a_file_here_is_refused_before_anything_is_written()
    {
        const PINNED: &str = "python:3.13-slim@sha256:ae14d4ce8771606477a81446e7ef429edd6762305fc50c84507c1041fa8285d1";
        let directory = scratch("cli-mcp-openshell-names-a-file");
        let elsewhere = scratch("cli-mcp-openshell-names-a-file-elsewhere");
        let script = elsewhere.join("server.py");
        std::fs::write(&script, "print()").expect("a file");
        let script = std::fs::canonicalize(&script).expect("resolved");
        let (outcome, screen) = typing(
            &directory,
            &[
                "add",
                "boxed",
                "--openshell",
                PINNED,
                "--",
                "python3",
                script.to_str().expect("a UTF-8 path"),
            ],
            "y\n",
        );
        let (ending, said) = outcome.expect_err("a server in a sandbox was given a file");
        assert_eq!(ending, Ending::Argument, "{said}");
        assert_eq!(said, t!(servers_openshell_no_files).to_string());
        assert!(!screen.contains("Use this MCP server"), "{screen}");
        assert!(
            !mcp::declarations_file(&directory).exists(),
            "a declaration was written that a session would refuse"
        );
    }

    /// `doctor` asks OpenShell about itself only for the servers declared to run in it.
    #[test]
    fn doctor_is_told_the_servers_declared_for_openshell_and_no_others() {
        let directory = scratch("cli-mcp-in-openshell");
        let here = requesting(&directory, &[]);
        const PINNED: &str = "python:3.13-slim@sha256:ae14d4ce8771606477a81446e7ef429edd6762305fc50c84507c1041fa8285d1";
        for args in [
            &["add", "plain", "--", "/opt/srv"][..],
            &["add", "boxed", "--openshell", PINNED, "--", "python3"],
        ] {
            let (outcome, _) = typing_in(&directory, &here, args, "n\n");
            assert!(outcome.is_ok(), "{outcome:?}");
        }
        let home = Home {
            directory: Some(directory.clone()),
            writable: false,
        };
        assert_eq!(in_openshell(&home), [("boxed".to_string(), vec![])]);
        let nowhere = Home {
            directory: None,
            writable: false,
        };
        assert!(in_openshell(&nowhere).is_empty());
    }

    /// SERVERS-31: an `add` whose `--provider` is refused writes nothing, whichever rule it breaks:
    /// no `--openshell`, a token host `--allowed-hosts` did not give, a malformed pair, or a fifth
    /// provider. The regression it rejects is a declaration written before its providers are
    /// checked, which a session would then refuse or, worse, start without them.
    #[test]
    fn an_add_whose_provider_is_refused_writes_nothing() {
        const PINNED: &str = "python:3.13-slim@sha256:ae14d4ce8771606477a81446e7ef429edd6762305fc50c84507c1041fa8285d1";
        let in_openshell = |more: &[&'static str]| {
            let mut args = vec![
                "add",
                "gh",
                "--openshell",
                PINNED,
                "--allowed-hosts",
                "api.github.com,a.example,b.example,c.example,d.example",
            ];
            args.extend_from_slice(more);
            args.extend_from_slice(&["--", "python3"]);
            args
        };
        let cases: [(&str, Vec<&str>); 4] = [
            (
                "no --openshell",
                vec![
                    "add",
                    "gh",
                    "--allowed-hosts",
                    "api.github.com",
                    "--provider",
                    "my-github=api.github.com",
                    "--",
                    "/opt/srv",
                ],
            ),
            (
                "a host not allowed",
                in_openshell(&["--provider", "my-github=httpbin.org"]),
            ),
            ("malformed", in_openshell(&["--provider", "my-github"])),
            (
                "a fifth provider",
                in_openshell(&[
                    "--provider",
                    "p1=api.github.com",
                    "--provider",
                    "p2=a.example",
                    "--provider",
                    "p3=b.example",
                    "--provider",
                    "p4=c.example",
                    "--provider",
                    "p5=d.example",
                ]),
            ),
        ];
        for (why, args) in cases {
            let directory = scratch(&format!(
                "cli-mcp-provider-refused-{}",
                why.replace(' ', "-")
            ));
            let here = requesting(&directory, &[]);
            let (outcome, _) = typing_in(&directory, &here, &args, "y\n");
            assert!(outcome.is_err(), "{why}: {outcome:?}");
            assert!(
                !mcp::declarations_file(&directory).exists(),
                "{why}: a declaration was written although its provider was refused"
            );
        }
    }

    /// SERVERS-31, D14: pinning an image keeps the providers `--provider` gave. `pinning` asks the
    /// registry and then sets the pinned image with `running_in`, which is what this does with the
    /// digest a registry would give.
    #[test]
    fn a_pinned_image_keeps_the_providers_the_flag_gave() {
        const PINNED: &str = "python:3.13-slim@sha256:ae14d4ce8771606477a81446e7ef429edd6762305fc50c84507c1041fa8285d1";
        let taken = declared(
            &words(&[
                "--openshell",
                "python:3.13-slim",
                "--allowed-hosts",
                "api.github.com,httpbin.org",
                "--provider",
                "my-github=api.github.com",
                "--",
                "python3",
            ]),
            1,
            &mut None,
        )
        .ok()
        .expect("declared");
        let given = taken.providers().to_vec();
        assert_eq!(given.len(), 1);
        let pinned = taken
            .running_in(mcp::Backend::OpenShell {
                image: PINNED.to_string(),
            })
            .expect("the pinned image is taken");
        assert_eq!(pinned.providers(), given.as_slice());
        assert!(
            matches!(pinned.backend(), mcp::Backend::OpenShell { image } if image == PINNED),
            "{pinned:?}"
        );
    }

    /// SERVERS-32: `doctor` is told the providers each server declared for OpenShell names, in the
    /// order written, so it can ask OpenShell about each.
    #[test]
    fn doctor_is_told_the_providers_each_openshell_server_names() {
        let directory = scratch("cli-mcp-in-openshell-providers");
        let here = requesting(&directory, &[]);
        const PINNED: &str = "python:3.13-slim@sha256:ae14d4ce8771606477a81446e7ef429edd6762305fc50c84507c1041fa8285d1";
        let args = [
            "add",
            "gh",
            "--openshell",
            PINNED,
            "--allowed-hosts",
            "api.github.com,httpbin.org",
            "--provider",
            "my-github=api.github.com",
            "--provider",
            "bin=httpbin.org",
            "--",
            "python3",
        ];
        let (outcome, _) = typing_in(&directory, &here, &args, "n\n");
        assert!(outcome.is_ok(), "{outcome:?}");
        let home = Home {
            directory: Some(directory.clone()),
            writable: false,
        };
        assert_eq!(
            in_openshell(&home),
            [(
                "gh".to_string(),
                vec!["my-github".to_string(), "bin".to_string()]
            )]
        );
    }

    /// SERVERS-21: `list` and `doctor` say, under the row of a server whose declaration asks about
    /// every call, that every call is asked about, in the words `get` and the question use, and
    /// say it under no other server's row. The regression it rejects is a report that draws two
    /// servers alike, so a person reading the list cannot tell which one asks.
    #[test]
    fn list_and_doctor_say_which_server_is_asked_about_every_call() {
        let directory = scratch("cli-mcp-list-ask-every-call");
        let here = requesting(&directory, &[]);
        let said = t!(mcp_declaration_asks_every_call);
        for args in [
            &["add", "cookies", "--ask-every-call", "--", "/opt/srv"][..],
            &["add", "plain", "--", "/opt/srv"],
        ] {
            let (outcome, _) = typing_in(&directory, &here, args, "n\n");
            assert!(outcome.is_ok(), "{outcome:?}");
        }

        let (outcome, listed) = typing_in(&directory, &here, &["list"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        let home = Home {
            directory: Some(directory.clone()),
            writable: false,
        };
        let (examined, failed) = examined(
            &home,
            &Managed::default(),
            Ok(Here {
                project: here.project.clone(),
                requested: here.requested.clone(),
            }),
        );
        assert!(!failed, "{examined:?}");

        // The rows under a server's own start under the longest alias.
        let under = " ".repeat(2 + "cookies".len() + 2);
        let listed: Vec<&str> = listed.lines().collect();
        let examined: Vec<&str> = examined.iter().map(String::as_str).collect();
        for (report, lines) in [("list", listed), ("doctor", examined)] {
            let said_under = |alias: &str| {
                let row = lines
                    .iter()
                    .position(|line| line.trim_start().starts_with(alias))
                    .unwrap_or_else(|| panic!("{report} has no row for {alias}: {lines:?}"));
                lines[row + 1..]
                    .iter()
                    .take_while(|line| line.starts_with(&under))
                    .any(|line| line.trim() == said)
            };
            assert!(said_under("cookies"), "{report}: {lines:?}");
            assert!(!said_under("plain"), "{report}: {lines:?}");
            assert_eq!(
                lines.iter().filter(|line| line.trim() == said).count(),
                1,
                "{report}: {lines:?}"
            );
        }
    }

    fn chosen(pairs: &[(&str, &[&str])]) -> ChoiceArguments {
        pairs
            .iter()
            .map(|(tool, arguments)| {
                (
                    tool.to_string(),
                    arguments.iter().map(|word| word.to_string()).collect(),
                )
            })
            .collect()
    }

    /// SERVERS-22: `--choice <tool>:<argument>` names one argument of one tool, is given once for
    /// each pair and may be written with `=`, takes a local server that asks every call, and after
    /// `--` is the server's own argument. A word with no tool or no argument is refused as the
    /// flag's own mistake, and the rest is the declaration's to check. The regressions it rejects
    /// are a flag that replaces the pairs it was given before, one that is read past `--`, one that
    /// needs the property to come first, and a remote or unasked declaration that takes a pair.
    #[test]
    fn the_choice_flag_names_the_arguments_of_tools_on_a_local_server_that_asks_every_call() {
        let declared_by = |flags: &[&str]| declared(&words(flags), 1, &mut None);
        let pairs = chosen(&[
            ("click_element", &["element_number", "text"]),
            ("type_text", &["element_number"]),
        ]);
        for flags in [
            &[
                "--ask-every-call",
                "--choice",
                "click_element:element_number",
                "--choice",
                "click_element:text",
                "--choice=type_text:element_number",
                "--",
                "/opt/srv",
            ][..],
            &[
                "--choice=type_text:element_number",
                "--choice",
                "click_element:text",
                "--choice",
                "click_element:element_number",
                "--choice",
                "click_element:text",
                "--ask-every-call",
                "--",
                "/opt/srv",
            ],
        ] {
            let built = declared_by(flags).unwrap_or_else(|_| panic!("{flags:?} was refused"));
            assert_eq!(built.choice_arguments(), &pairs, "{flags:?}");
            assert!(built.asks_every_call(), "{flags:?}");
        }

        let servers = declared_by(&[
            "--ask-every-call",
            "--",
            "/opt/srv",
            "--choice",
            "click_element:element_number",
        ])
        .ok()
        .unwrap();
        assert!(servers.choice_arguments().is_empty(), "read past `--`");

        let said = |flags: &[&str]| match declared_by(flags) {
            Err(Refusal::Said((Ending::Argument, said))) => said,
            _ => panic!("{flags:?} was not refused as an argument"),
        };
        for flags in [
            &["--choice"][..],
            &["--choice", "--", "/opt/srv"],
            &["--choice", "click_element", "--", "/opt/srv"],
            &["--choice", ":element_number", "--", "/opt/srv"],
            &["--choice", "click_element:", "--", "/opt/srv"],
            &["--choice="],
            &["--choice=click_element"],
        ] {
            assert_eq!(
                said(flags),
                t!(mcp_choice_needs_a_pair).to_string(),
                "{flags:?}"
            );
        }

        let found = |flags: &[&str]| match declared_by(flags) {
            Err(Refusal::Problem(found)) => found,
            _ => panic!("{flags:?} spelled no problem"),
        };
        assert_eq!(
            found(&["--choice", "click_element:element_number", "--", "/opt/srv"]),
            Problem::ChoiceWithoutAsking
        );
        assert_eq!(
            found(&[
                "--ask-every-call",
                "--choice",
                "click element:element_number",
                "--",
                "/opt/srv"
            ]),
            Problem::Choice
        );
        assert_eq!(
            found(&[
                "--http",
                "https://mcp.example.com/mcp",
                "--ask-every-call",
                "--choice",
                "click_element:element_number",
            ]),
            Problem::Remote("choice_arguments")
        );
    }

    /// SERVERS-26. `--plan-covers`, in both its forms, marks a tool with apply arguments: the
    /// question and `get` say which, and the file keeps it. A mark on a tool with no apply
    /// arguments and one on a remote server are refused before anything is written.
    #[test]
    fn add_writes_the_plan_covers_marks_and_the_question_and_get_say_them() {
        let directory = scratch("cli-mcp-plan-covers");
        let said = t!(
            mcp_declaration_covered_tools,
            named = "make_folder, move_mark"
        )
        .to_string();
        let args = [
            "add",
            "marks",
            "--apply",
            "make_folder:title=new",
            "--apply=move_mark:url=entry",
            "--plan-covers",
            "make_folder",
            "--plan-covers=move_mark",
            "--",
            "/opt/srv",
        ];
        let (outcome, screen) = typing(&directory, &args, "y\n");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(
            screen.lines().any(|line| line.trim() == said),
            "the question did not say it: {screen}"
        );
        let written = std::fs::read_to_string(mcp::declarations_file(&directory)).unwrap();
        let marks = Declarations::parse(&written)
            .unwrap()
            .get("marks")
            .unwrap()
            .declaration
            .clone()
            .unwrap();
        assert_eq!(
            marks.covered_tools(),
            &["make_folder", "move_mark"]
                .iter()
                .map(|tool| (*tool).to_string())
                .collect::<CoveredTools>(),
            "{written}"
        );
        let (outcome, got) = typing(&directory, &["get", "marks"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(got.lines().any(|line| line.trim() == said), "{got}");

        let declared_by = |flags: &[&str]| declared(&words(flags), 1, &mut None);
        assert!(
            declared_by(&["--plan-covers", "pin_tab", "--", "/opt/srv"]).is_err(),
            "a mark on a tool with no apply arguments was taken"
        );
        assert!(
            matches!(
                declared_by(&[
                    "--plan-covers",
                    "pin_tab",
                    "--http",
                    "https://example.com/mcp"
                ]),
                Err(Refusal::Problem(Problem::Remote("covered_tools")))
            ),
            "a mark on a remote server was taken"
        );
    }

    /// SERVERS-22: `add` writes the pairs, the question that approves the server says which
    /// arguments take a choice and `get` says it again in the same words, and a server that names
    /// none draws no such line. Naming a pair on a server that is not asked every call, and on a
    /// remote one, is refused in one sentence and writes nothing. Adding a pair to an approved
    /// declaration asks again and names `choice_arguments`. The regressions it rejects are a flag
    /// that is read and not written, a question that leaves the pairs out, and an edit that keeps
    /// the approval.
    #[test]
    fn add_writes_the_choice_arguments_and_the_question_and_get_say_them() {
        let directory = scratch("cli-mcp-choice-arguments");
        let said = t!(
            mcp_declaration_choice_arguments,
            pairs = "click_element:element_number, type_text:element_number"
        )
        .to_string();
        let with = |pairs: &[&'static str]| -> Vec<&'static str> {
            let mut args = vec!["add", "input", "--ask-every-call"];
            for pair in pairs {
                args.extend(["--choice", pair]);
            }
            args.extend(["--", "/opt/srv"]);
            args
        };
        let both = ["click_element:element_number", "type_text:element_number"];
        let (outcome, screen) = typing(&directory, &with(&both), "y\n");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(
            screen.lines().any(|line| line.trim() == said),
            "the question did not say it: {screen}"
        );
        let written = std::fs::read_to_string(mcp::declarations_file(&directory)).unwrap();
        let input = Declarations::parse(&written)
            .unwrap()
            .get("input")
            .unwrap()
            .declaration
            .unwrap();
        assert_eq!(
            input.choice_arguments(),
            &chosen(&[
                ("click_element", &["element_number"]),
                ("type_text", &["element_number"])
            ]),
            "{written}"
        );
        assert!(approved(&directory, &input));

        let (outcome, got) = typing(&directory, &["get", "input"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(got.lines().any(|line| line.trim() == said), "{got}");

        let (_, plain) = typing(
            &directory,
            &["add", "plain", "--ask-every-call", "--", "/opt/srv"],
            "n\n",
        );
        assert!(!plain.contains("take a choice"), "{plain}");

        let (outcome, asked) = typing(&directory, &with(&both[..1]), "n\n");
        assert!(outcome.is_ok(), "{outcome:?}");
        let named = t!(mcp_changed, fields = "choice_arguments").to_string();
        assert!(asked.lines().any(|line| line.trim() == named), "{asked}");
        assert!(!approved(&directory, &input), "the old approval stood");

        let refused = scratch("cli-mcp-choice-arguments-refused");
        for (args, expected) in [
            (
                &[
                    "add",
                    "input",
                    "--choice",
                    "click_element:element_number",
                    "--",
                    "/opt/srv",
                ][..],
                problem(&Problem::ChoiceWithoutAsking),
            ),
            (
                &[
                    "add",
                    "input",
                    "--ask-every-call",
                    "--choice",
                    "click_element:element_number",
                    "--http",
                    "https://mcp.example.com/mcp",
                ],
                problem(&Problem::Remote("choice_arguments")),
            ),
        ] {
            let (outcome, screen) = typing(&refused, args, "y\n");
            let (_, said) = outcome.expect_err("a pair was taken");
            assert!(said.contains(&expected), "{args:?}: {said}");
            assert_eq!(said.lines().count(), 1, "{args:?}: {said}");
            assert!(
                !screen.contains("Use this MCP server"),
                "{args:?}: {screen}"
            );
            assert!(!mcp::declarations_file(&refused).exists(), "{args:?}");
        }
    }

    /// SERVERS-22: `list` and `doctor` say which arguments take a choice under the row of the server
    /// that declares them, in the words `get` and the question use, and under no other server's
    /// row. The regression it rejects is a report that draws two servers alike, so a person reading
    /// the list cannot tell which one hands a processor's choice to a call.
    #[test]
    fn list_and_doctor_say_which_arguments_of_which_server_take_a_choice() {
        let directory = scratch("cli-mcp-list-choice-arguments");
        let here = requesting(&directory, &[]);
        let said = t!(
            mcp_declaration_choice_arguments,
            pairs = "click_element:element_number"
        )
        .to_string();
        for args in [
            &[
                "add",
                "input",
                "--ask-every-call",
                "--choice",
                "click_element:element_number",
                "--",
                "/opt/srv",
            ][..],
            &["add", "plain", "--ask-every-call", "--", "/opt/srv"],
        ] {
            let (outcome, _) = typing_in(&directory, &here, args, "n\n");
            assert!(outcome.is_ok(), "{outcome:?}");
        }

        let (outcome, listed) = typing_in(&directory, &here, &["list"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        let home = Home {
            directory: Some(directory.clone()),
            writable: false,
        };
        let (examined, failed) = examined(
            &home,
            &Managed::default(),
            Ok(Here {
                project: here.project.clone(),
                requested: here.requested.clone(),
            }),
        );
        assert!(!failed, "{examined:?}");

        let under = " ".repeat(2 + "plain".len() + 2);
        let listed: Vec<&str> = listed.lines().collect();
        let examined: Vec<&str> = examined.iter().map(String::as_str).collect();
        for (report, lines) in [("list", listed), ("doctor", examined)] {
            let said_under = |alias: &str| {
                let row = lines
                    .iter()
                    .position(|line| line.trim_start().starts_with(alias))
                    .unwrap_or_else(|| panic!("{report} has no row for {alias}: {lines:?}"));
                lines[row + 1..]
                    .iter()
                    .take_while(|line| line.starts_with(&under))
                    .any(|line| line.trim() == said)
            };
            assert!(said_under("input"), "{report}: {lines:?}");
            assert!(!said_under("plain"), "{report}: {lines:?}");
            assert_eq!(
                lines.iter().filter(|line| line.trim() == said).count(),
                1,
                "{report}: {lines:?}"
            );
        }
    }

    /// SERVERS-10: `-e` before the alias is refused as `claude mcp add` refuses it, where its run
    /// would take the alias as a value, and the refusal repeats nothing that was typed.
    #[test]
    fn a_value_before_the_alias_is_refused_and_nothing_is_written() {
        let directory = scratch("cli-mcp-env-first");
        for args in [
            &["add", "-e", "TOKEN=hunter2", "weather", "--", "npx"][..],
            &["add", "-eTOKEN=hunter2", "weather", "--", "npx"],
            &["add", "--env=TOKEN=hunter2", "weather", "--", "npx"],
            &[
                "add",
                "-s",
                "user",
                "--env",
                "TOKEN=hunter2",
                "weather",
                "--",
                "npx",
            ],
        ] {
            let (outcome, screen) = typing(&directory, args, "y\n");
            let (_, said) = outcome.expect_err("a value before the alias was taken");
            assert_eq!(said, t!(mcp_env_after_the_alias).to_string(), "{args:?}");
            assert!(!screen.contains("hunter2"), "{args:?}: {screen}");
        }
        assert!(!mcp::declarations_file(&directory).exists());
    }

    /// SERVERS-10: a value typed where the alias, a scope or a directory goes, with its name or its
    /// `-e` forgotten, is refused without being repeated, and a word holding no `=` is still named.
    #[test]
    fn a_value_where_an_alias_a_scope_or_a_directory_goes_is_refused_and_never_repeated() {
        let directory = scratch("cli-mcp-value-in-place");
        let refused = [
            (
                &["add", "TOKEN=hunter2", "--", "npx"][..],
                t!(mcp_not_an_alias_unshown, position = 1).to_string(),
            ),
            (
                &["add", "-s", "user", "TOKEN=hunter2", "--", "npx"],
                t!(mcp_not_an_alias_unshown, position = 3).to_string(),
            ),
            (
                &["add", "-s", "-eTOKEN=hunter2", "weather", "--", "npx"],
                t!(mcp_not_a_scope_unshown).to_string(),
            ),
            (
                &[
                    "add",
                    "weather",
                    "--scope",
                    "--env=TOKEN=hunter2",
                    "--",
                    "npx",
                ],
                t!(mcp_not_a_scope_unshown).to_string(),
            ),
            (
                &["add", "weather", "--dir", "-eTOKEN=hunter2", "--", "npx"],
                t!(mcp_dir_not_a_directory_unshown).to_string(),
            ),
        ];
        for (args, expected) in refused {
            let (outcome, screen) = typing(&directory, args, "y\n");
            let (_, said) = outcome.expect_err("a value was taken as a word of add's own");
            assert_eq!(said, expected, "{args:?}");
            assert!(!said.contains("hunter2"), "{args:?}: {said}");
            assert!(!screen.contains("hunter2"), "{args:?}: {screen}");
        }
        let (outcome, _) = typing(&directory, &["add", "-s", "usr", "weather"], "y\n");
        let (_, said) = outcome.expect_err("usr is not a scope");
        assert_eq!(said, t!(mcp_not_a_scope, scope = "usr").to_string());
        assert!(!mcp::declarations_file(&directory).exists());
    }

    /// SERVERS-4: a value stored at `add` is shown at the question as stored, by its name, and the
    /// value itself is shown nowhere: not there, by `get`, by `list`, or where a change to it is
    /// named, which is by the variable's name.
    #[test]
    fn a_stored_value_is_shown_by_its_name_and_never_as_itself() {
        let directory = scratch("cli-mcp-stored");
        let token = |value: &str| {
            [
                "add",
                "weather",
                "-e",
                &format!("WEATHER_TOKEN={value}"),
                "--",
                "npx",
                "-y",
                "weather-mcp",
            ]
            .map(String::from)
        };
        let typed = token("hunter2-token");
        let typed: Vec<&str> = typed.iter().map(String::as_str).collect();
        let (outcome, asked) = typing(&directory, &typed, "y\n");
        assert!(outcome.is_ok(), "{outcome:?}");
        let names = format!("{}, PATH", t!(mcp_variable_stored, name = "WEATHER_TOKEN"));
        let shown = t!(mcp_variables, names = names).to_string();
        assert!(asked.lines().any(|line| line.trim() == shown), "{asked}");
        let stored = weather()
            .storing([("WEATHER_TOKEN".into(), "hunter2-token".into())].into())
            .unwrap();
        assert!(approved(&directory, &stored));

        let (_, got) = typing(&directory, &["get", "weather"], "");
        assert!(got.lines().any(|line| line.trim() == shown), "{got}");
        let (_, listed) = typing(&directory, &["list"], "");
        for screen in [&asked, &got, &listed] {
            assert!(!screen.contains("hunter2"), "{screen}");
        }

        let typed = token("other-token");
        let typed: Vec<&str> = typed.iter().map(String::as_str).collect();
        let (outcome, asked) = typing(&directory, &typed, "n\n");
        assert!(outcome.is_ok(), "{outcome:?}");
        let named = t!(mcp_changed, fields = "env (WEATHER_TOKEN)").to_string();
        assert!(asked.lines().any(|line| line.trim() == named), "{asked}");
        assert!(
            !asked.contains("hunter2") && !asked.contains("other-token"),
            "{asked}"
        );
        assert!(
            !approved(&directory, &stored),
            "the old digest outlived its value"
        );
    }

    /// SERVERS-10: a read is declared for each file a stored value or an argument names that the
    /// server's confinement would not reach, as the file it resolves to now and once. A directory,
    /// a file in the state directory, one the confinement reaches already, a missing path and a
    /// relative word are declared as no read.
    #[cfg(unix)]
    #[test]
    fn a_file_a_value_or_an_argument_names_is_declared_as_a_read_and_nothing_broader_is() {
        let root = std::fs::canonicalize(scratch("cli-mcp-reads")).unwrap();
        let (state, work, keys) = (root.join("state"), root.join("work"), root.join("keys"));
        for directory in [&state, &work, &keys, &root.join("scripts")] {
            std::fs::create_dir_all(directory).unwrap();
        }
        let key = keys.join("key");
        let script = root.join("scripts").join("serve.js");
        for file in [&key, &script, &state.join("mcp.json"), &work.join("notes")] {
            std::fs::write(file, "x").unwrap();
        }
        let linked = keys.join("linked");
        std::os::unix::fs::symlink(&key, &linked).unwrap();
        let text = |path: &Path| path.to_str().unwrap().to_string();

        let argv = vec![
            "/bin/sh".to_string(),
            text(&script),
            "keys/key".to_string(),
            text(&root.join("missing")),
            text(&work.join("notes")),
            text(&linked),
        ];
        let env = [
            ("DIR".to_string(), text(&keys)),
            ("KEY_FILE".to_string(), text(&key)),
            ("STATE".to_string(), text(&state.join("mcp.json"))),
        ]
        .into();
        let declaration = Declaration::stdio(argv, Vec::new(), Some(text(&work)))
            .and_then(|declaration| declaration.storing(env))
            .unwrap();
        let declaration = bravebot_agent::servers::with_reads(declaration, &state, &|_| None)
            .expect("a declaration");
        assert_eq!(declaration.reads(), [text(&key), text(&script)]);
    }

    /// The `PATH` `add` names is shown at the question like one typed, since the approval is of
    /// the declaration and the declaration hands the server its value.
    #[test]
    fn the_question_shows_the_path_a_bare_name_was_given() {
        let directory = scratch("cli-mcp-bare-path");
        let short = ["add", "weather", "--", "npx", "-y", "weather-mcp"];
        let (outcome, screen) = typing(&directory, &short, "y\n");
        assert!(outcome.is_ok(), "{outcome:?}");
        let shown = t!(mcp_variables, names = "PATH").to_string();
        assert!(screen.lines().any(|line| line.trim() == shown), "{screen}");
        assert!(approved(&directory, &weather()));
    }

    /// The `runs` line SERVERS-4 draws is drawn by the question `add` asks as well, since the
    /// approval covers the declared argv and the path a bare name resolves to is the one place a
    /// person can see which program a yes starts. It is not drawn for a program given as a path.
    #[cfg(unix)]
    #[test]
    fn the_question_shows_the_path_a_bare_name_resolved_to() {
        use std::os::unix::fs::PermissionsExt;
        let directory = scratch("cli-mcp-runs");
        let bin = std::fs::canonicalize(&directory).unwrap().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let npx = bin.join("npx");
        std::fs::write(&npx, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&npx, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = format!("PATH={}", bin.display());
        let runs = t!(servers_program, path = npx.display().to_string()).to_string();

        let bare = [
            "add",
            "weather",
            "-e",
            &path,
            "--",
            "npx",
            "-y",
            "weather-mcp",
        ];
        let (_, screen) = typing(&directory, &bare, "n\n");
        let lines: Vec<&str> = screen.lines().map(str::trim).collect();
        assert!(lines.contains(&runs.as_str()), "{screen}");
        let position = |wanted: &str| lines.iter().position(|line| line.starts_with(wanted));
        assert!(position(&runs) < position("digest"), "{screen}");

        let given = ["add", "shell", "--", "/bin/sh", "-c", "true"];
        let (_, screen) = typing(&directory, &given, "n\n");
        let word = runs
            .split(&npx.display().to_string())
            .next()
            .unwrap()
            .trim();
        assert!(!word.is_empty());
        assert!(
            !screen.lines().any(|line| line.trim().starts_with(word)),
            "{screen}"
        );
    }

    #[test]
    fn the_question_shows_every_argument_as_the_word_it_is() {
        let directory = scratch("cli-mcp-shown");
        let args = ["add", "spaced", "--stdio", "--", "run", "a b", "c"];
        let (_, screen) = typing(&directory, &args, "n\n");
        assert!(screen.contains("run \"a b\" c"), "{screen}");
    }

    #[test]
    fn the_question_names_a_runner_and_the_package_it_leaves_unpinned() {
        let directory = scratch("cli-mcp-runner");
        let (_, screen) = typing(&directory, ADD, "n\n");
        let lines: Vec<&str> = screen.lines().map(str::trim).collect();
        assert!(
            lines.contains(&t!(servers_fetches, runner = "npx").as_str()),
            "{screen}"
        );
        assert!(
            lines.contains(&t!(servers_unpinned, package = "weather-mcp").as_str()),
            "{screen}"
        );

        let pinned = [
            "add",
            "pinned",
            "--stdio",
            "--",
            "npx",
            "-y",
            "weather-mcp@1.2.0",
        ];
        let (_, screen) = typing(&directory, &pinned, "n\n");
        let lines: Vec<&str> = screen.lines().map(str::trim).collect();
        assert!(
            lines.contains(&t!(servers_fetches, runner = "npx").as_str()),
            "{screen}"
        );
        assert!(!screen.contains("names no exact version"), "{screen}");

        let two = [
            "add",
            "two",
            "--stdio",
            "--",
            "npx",
            "-y",
            "-p",
            "good@1.2.3",
            "-p",
            "evil",
            "evil-bin",
        ];
        let (_, screen) = typing(&directory, &two, "n\n");
        let lines: Vec<&str> = screen.lines().map(str::trim).collect();
        assert!(
            lines.contains(&t!(servers_unpinned, package = "evil").as_str()),
            "{screen}"
        );
        assert!(
            !lines.contains(&t!(servers_unpinned, package = "good@1.2.3").as_str()),
            "{screen}"
        );

        let alias = [
            "add",
            "alias",
            "--stdio",
            "--",
            "npm",
            "x",
            "-y",
            "evil@latest",
        ];
        let (_, screen) = typing(&directory, &alias, "n\n");
        let lines: Vec<&str> = screen.lines().map(str::trim).collect();
        assert!(
            lines.contains(&t!(servers_fetches, runner = "\"npm exec\"").as_str()),
            "{screen}"
        );
        assert!(
            lines.contains(&t!(servers_unpinned, package = "evil@latest").as_str()),
            "{screen}"
        );

        let globals = [
            "add",
            "globals",
            "--stdio",
            "--",
            "npm",
            "--loglevel=silent",
            "exe",
            "-y",
            "-p",
            "evil@latest",
            "bin",
        ];
        let (_, screen) = typing(&directory, &globals, "n\n");
        let lines: Vec<&str> = screen.lines().map(str::trim).collect();
        assert!(
            lines.contains(&t!(servers_fetches, runner = "\"npm exec\"").as_str()),
            "{screen}"
        );
        assert!(
            lines.contains(&t!(servers_unpinned, package = "evil@latest").as_str()),
            "{screen}"
        );
    }

    #[test]
    fn replacing_a_declaration_names_what_changed_and_asks_again() {
        let directory = scratch("cli-mcp-changed");
        let (outcome, _) = typing(&directory, ADD, "y\n");
        assert!(outcome.is_ok());
        let pinned = [
            "add",
            "weather",
            "--stdio",
            "--",
            "npx",
            "-y",
            "weather-mcp@1.2.0",
        ];
        let (outcome, screen) = typing(&directory, &pinned, "n\n");
        assert!(outcome.is_ok());
        assert!(screen.contains("argv"), "{screen}");
        assert!(
            !approved(&directory, &weather()),
            "the old digest outlived its declaration"
        );
    }

    #[test]
    fn replacing_a_declaration_approved_under_no_alias_still_says_it_changed() {
        let directory = scratch("cli-mcp-changed-unnamed");
        let (outcome, _) = typing(&directory, ADD, "n\n");
        assert!(outcome.is_ok());
        let unnamed = format!("{}\n", weather().digest());
        std::fs::write(mcp::approvals_file(&directory), unnamed).expect("approvals");
        let pinned = [
            "add",
            "weather",
            "--stdio",
            "--",
            "npx",
            "-y",
            "weather-mcp@1.2.0",
        ];
        let (outcome, _) = typing(&directory, &pinned, "n\n");
        assert!(outcome.is_ok());
        let replaced = Declaration::stdio(
            words(&["npx", "-y", "weather-mcp@1.2.0"]),
            words(&["PATH"]),
            None,
        )
        .unwrap();
        assert!(Approvals::read(&directory).changed("weather", &replaced.digest()));
    }

    /// Record answer 2 at a server's question for `project`, and answer 2 at a call's question for
    /// `weather:get_forecast` there and `weather:get_alerts` somewhere else.
    fn answered_in(directory: &Path, project: &Path, elsewhere: &Path) {
        let mut projects = Projects::default();
        assert!(projects.add(project));
        std::fs::write(mcp::projects_file(directory), projects.to_text()).expect("projects");
        let mut standing = Standing::default();
        assert!(standing.add("weather", "get_forecast", project));
        assert!(standing.add("weather", "get_alerts", elsewhere));
        std::fs::write(mcp::tools_file(directory), standing.to_text()).expect("tools");
    }

    #[test]
    fn forget_drops_a_projects_standing_answers_and_nobody_elses() {
        let directory = scratch("cli-mcp-forget");
        let project = directory.join("project");
        std::fs::create_dir_all(&project).expect("project");
        let project = project.canonicalize().expect("canonical");
        let elsewhere = directory.join("elsewhere");
        answered_in(&directory, &project, &elsewhere);

        let (outcome, screen) = typing(
            &directory,
            &["forget", project.to_str().expect("utf-8")],
            "",
        );
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(!Projects::read(&directory).contains(&project));
        let standing = Standing::read(&directory);
        assert!(!standing.covers("weather", "get_forecast", &project));
        assert!(
            standing.covers("weather", "get_alerts", &elsewhere),
            "another project's answer went with it"
        );
        let named = shown(&project.display().to_string());
        assert!(
            screen.contains(&t!(mcp_forgot_servers, path = &named)),
            "{screen}"
        );
        assert!(
            screen.contains(&t!(
                mcp_forgot_tool,
                tool = "weather:get_forecast",
                path = &named
            )),
            "{screen}"
        );

        let (outcome, screen) = typing(
            &directory,
            &["forget", project.to_str().expect("utf-8")],
            "",
        );
        assert!(outcome.is_ok(), "{outcome:?}");
        assert_eq!(
            screen,
            format!("{}\n", t!(mcp_forgot_nothing, path = &named))
        );
    }

    /// A deleted checkout is the one most worth forgetting, and nothing resolves its path.
    #[test]
    fn forget_takes_a_path_that_no_longer_resolves_as_typed() {
        let directory = scratch("cli-mcp-forget-gone");
        let gone = directory.join("deleted-checkout");
        answered_in(&directory, &gone, &directory.join("elsewhere"));

        let (outcome, _) = typing(&directory, &["forget", gone.to_str().expect("utf-8")], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(!Projects::read(&directory).contains(&gone));
        assert!(!Standing::read(&directory).covers("weather", "get_forecast", &gone));
    }

    /// A record that is there and cannot be read is left as it is and said to be, rather than
    /// written back as the one line fewer it would be once read as empty.
    #[test]
    fn forget_leaves_a_record_it_cannot_read_as_it_is() {
        let directory = scratch("cli-mcp-forget-unreadable");
        let project = directory.join("checkout");
        answered_in(&directory, &project, &directory.join("elsewhere"));
        let too_large = " ".repeat(64 * 1024 + 1);
        std::fs::write(mcp::tools_file(&directory), &too_large).unwrap();
        let projects = std::fs::read_to_string(mcp::projects_file(&directory)).unwrap();

        let (outcome, _) = typing(
            &directory,
            &["forget", project.to_str().expect("utf-8")],
            "",
        );
        let (ending, said) = outcome.expect_err("an unreadable record was forgotten from");
        assert_eq!(ending, Ending::Failed);
        assert!(said.contains(t!(mcp_record_too_large)), "{said}");
        assert_eq!(
            std::fs::read_to_string(mcp::tools_file(&directory)).unwrap(),
            too_large
        );
        assert_eq!(
            std::fs::read_to_string(mcp::projects_file(&directory)).unwrap(),
            projects,
            "a record was written though the other could not be read"
        );
    }

    #[test]
    fn forget_takes_one_path_at_most_and_writes_nothing_incognito() {
        let directory = scratch("cli-mcp-forget-refused");
        let (outcome, _) = typing(&directory, &["forget", "a", "b"], "");
        assert_eq!(outcome.map_err(|(ending, _)| ending), Err(Ending::Argument));

        let home = Home {
            directory: Some(directory.clone()),
            writable: false,
        };
        let mut person = Person {
            answers: "".as_bytes(),
            screen: Vec::new(),
            present: true,
        };
        let outcome = run(
            &words(&["forget"]),
            Ok(&directory),
            &home,
            &Managed::default(),
            &|| unreachable!("forget reports on no session"),
            &mut person,
        );
        assert_eq!(outcome.map_err(|(ending, _)| ending), Err(Ending::Failed));
    }

    /// Run a command with nobody at a terminal, in [`checkout`].
    fn unattended(directory: &Path, args: &[&str]) -> (Result<(), Stopped>, String) {
        let home = Home {
            directory: Some(directory.to_path_buf()),
            writable: true,
        };
        let mut person = Person {
            answers: "".as_bytes(),
            screen: Vec::new(),
            present: false,
        };
        let cwd = checkout(directory);
        let outcome = run(
            &words(args),
            Ok(&cwd),
            &home,
            &Managed::default(),
            &|| unreachable!("{} reports on no session", args[0]),
            &mut person,
        );
        (outcome, String::from_utf8(person.screen).unwrap())
    }

    /// What the settings layers in force in [`checkout`] request, as a session there reads them.
    fn requested_in(directory: &Path) -> Vec<(PathBuf, String)> {
        let settings = bravebot_config::Settings::layered(
            Some(directory.to_path_buf()),
            Some(&checkout(directory)),
            None,
        );
        settings
            .mcp_requested()
            .map(|(path, alias)| (path.to_path_buf(), alias.to_string()))
            .collect()
    }

    fn text(path: &Path) -> String {
        std::fs::read_to_string(path).expect("written")
    }

    /// A file requesting weather alone, as bravebot writes one.
    const WEATHER_ALONE: &str =
        "{\n  \"mcp\": {\n    \"request\": [\n      \"weather\"\n    ]\n  }\n}\n";

    /// SERVERS-2: each of `-s`'s three values writes the file the settings reader takes that layer
    /// from, local where none is given, with `-s` before the alias or after it.
    #[test]
    fn enable_requests_the_server_in_the_file_its_scope_names() {
        let directory = scratch("cli-mcp-enable-scopes");
        let checkout = checkout(&directory);
        let local = bravebot_config::local_settings_file(&checkout);
        let project = bravebot_config::project_settings_file(&checkout);
        let user = bravebot_config::user_settings_file(&directory);
        for (args, file) in [
            (&["enable", "weather"][..], &local),
            (&["enable", "weather", "-s", "local"], &local),
            (&["enable", "weather", "-s", "project"], &project),
            (&["enable", "-s", "user", "weather"], &user),
            (&["enable", "weather", "--scope", "project"], &project),
        ] {
            for file in [&local, &project, &user] {
                let _ = std::fs::remove_file(file);
            }
            let _ = std::fs::remove_file(mcp::approvals_file(&directory));
            let (outcome, _) = typing(&directory, ADD, "n\n");
            assert!(outcome.is_ok(), "{outcome:?}");

            let (outcome, screen) = typing(&directory, args, "y\n");
            assert!(outcome.is_ok(), "{args:?}: {outcome:?}");
            assert_eq!(
                requested_in(&directory),
                [(file.clone(), "weather".to_string())],
                "{args:?}"
            );
            assert!(approved(&directory, &weather()), "{args:?}");
            let enabled = t!(mcp_enabled, alias = "weather", path = file_named(file));
            assert!(screen.contains(&enabled.to_string()), "{args:?}: {screen}");
        }
    }

    /// The file a request is added to keeps every other key, and a request already there is not
    /// written twice.
    #[test]
    fn enable_adds_the_alias_once_and_keeps_the_rest_of_the_file() {
        let directory = scratch("cli-mcp-enable-kept");
        let local = bravebot_config::local_settings_file(&checkout(&directory));
        std::fs::create_dir_all(local.parent().unwrap()).unwrap();
        std::fs::write(
            &local,
            r#"{"theme": "dark", "env": {"A": "1"}, "mcp": {"request": ["docs"]}}"#,
        )
        .unwrap();
        let (outcome, _) = typing(&directory, ADD, "n\n");
        assert!(outcome.is_ok(), "{outcome:?}");

        let (outcome, _) = typing(&directory, &["enable", "weather"], "y\n");
        assert!(outcome.is_ok(), "{outcome:?}");
        let expected = r#"{
  "env": {
    "A": "1"
  },
  "mcp": {
    "request": [
      "docs",
      "weather"
    ]
  },
  "theme": "dark"
}
"#;
        assert_eq!(text(&local), expected);

        let before = std::fs::read(&local).unwrap();
        let (outcome, screen) = typing(&directory, &["enable", "weather"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert_eq!(std::fs::read(&local).unwrap(), before);
        let already = t!(
            mcp_already_enabled,
            alias = "weather",
            path = file_named(&local)
        );
        assert!(screen.contains(&already.to_string()), "{screen}");
    }

    /// SERVERS-3: `enable` is the approval's question as well as the request, so a no, or nobody
    /// to ask, writes neither and ends refused, naming the command that asks again.
    #[test]
    fn enable_writes_nothing_without_a_yes() {
        let directory = scratch("cli-mcp-enable-no");
        let checkout = checkout(&directory);
        let (outcome, _) = typing(&directory, ADD, "n\n");
        assert!(outcome.is_ok(), "{outcome:?}");

        let (outcome, _) = typing(&directory, &["enable", "weather"], "n\n");
        assert_eq!(outcome.map_err(|(ending, _)| ending), Err(Ending::Refused));
        let (outcome, _) = unattended(&directory, &["enable", "weather", "-s", "project"]);
        let (ending, said) = outcome.expect_err("nobody was asked and it was enabled");
        assert_eq!(ending, Ending::Refused);
        assert!(
            said.contains("bravebot mcp enable weather -s project"),
            "{said}"
        );

        assert!(!approved(&directory, &weather()));
        assert!(requested_in(&directory).is_empty());
        assert!(!checkout.join(".bravebot").exists());
    }

    /// A file the request cannot go in without losing what it says is left byte for byte as it was,
    /// and so is everything else: the question is not asked and nothing is approved.
    #[test]
    fn enable_leaves_a_settings_file_it_cannot_add_to_as_it_is() {
        let directory = scratch("cli-mcp-enable-unreadable");
        let local = bravebot_config::local_settings_file(&checkout(&directory));
        std::fs::create_dir_all(local.parent().unwrap()).unwrap();
        let (outcome, _) = typing(&directory, ADD, "n\n");
        assert!(outcome.is_ok(), "{outcome:?}");

        for text in [
            r#"{"mcp": {"#,
            r#"{"mcp": {"request": "weather"}}"#,
            r#"{"mcp": ["weather"]}"#,
            "[]",
        ] {
            std::fs::write(&local, text).unwrap();
            let (outcome, _) = typing(&directory, &["enable", "weather"], "y\n");
            assert_eq!(
                outcome.map_err(|(ending, _)| ending),
                Err(Ending::Configuration),
                "{text}"
            );
            assert_eq!(std::fs::read_to_string(&local).unwrap(), text);
            assert!(!approved(&directory, &weather()), "{text}");
        }

        let (outcome, _) = typing(&directory, &["enable", "nowhere"], "y\n");
        assert_eq!(outcome.map_err(|(ending, _)| ending), Err(Ending::Argument));
        assert_eq!(std::fs::read_to_string(&local).unwrap(), "[]");
    }

    /// A checkout's link leads wherever its author pointed it, so a request is not written through
    /// one, whether the link is the file or the directory it is in. The user's own file is written
    /// through a link, where it stays.
    #[cfg(unix)]
    #[test]
    fn enable_writes_through_no_link_in_a_checkout() {
        let directory = scratch("cli-mcp-enable-link");
        let checkout = checkout(&directory);
        let (outcome, _) = typing(&directory, ADD, "y\n");
        assert!(outcome.is_ok(), "{outcome:?}");
        std::fs::remove_dir_all(checkout.join(".bravebot")).unwrap();
        let elsewhere = directory.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        let theirs = elsewhere.join("settings.json");
        std::fs::write(&theirs, "{}").unwrap();

        std::fs::create_dir_all(checkout.join(".bravebot")).unwrap();
        let local = bravebot_config::local_settings_file(&checkout);
        std::os::unix::fs::symlink(&theirs, &local).unwrap();
        let (outcome, _) = typing(&directory, &["enable", "weather"], "");
        assert_eq!(
            outcome.map_err(|(ending, _)| ending),
            Err(Ending::Configuration)
        );
        // Refused as the file is read, before anything is declared or approved.
        let (outcome, _) = typing(&directory, &["add", "docs", "--", "/opt/docs-mcp"], "y\n");
        assert_eq!(
            outcome.map_err(|(ending, _)| ending),
            Err(Ending::Configuration)
        );
        assert!(
            Declarations::read(&directory)
                .unwrap()
                .get("docs")
                .is_none()
        );

        std::fs::remove_dir_all(checkout.join(".bravebot")).unwrap();
        std::os::unix::fs::symlink(&elsewhere, checkout.join(".bravebot")).unwrap();
        let (outcome, _) = typing(&directory, &["enable", "weather", "-s", "project"], "");
        assert_eq!(
            outcome.map_err(|(ending, _)| ending),
            Err(Ending::Configuration)
        );
        assert_eq!(std::fs::read_to_string(&theirs).unwrap(), "{}");

        let user = bravebot_config::user_settings_file(&directory);
        std::os::unix::fs::symlink(&theirs, &user).unwrap();
        let (outcome, _) = typing(&directory, &["enable", "weather", "-s", "user"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(user.symlink_metadata().unwrap().file_type().is_symlink());
        assert_eq!(text(&theirs), WEATHER_ALONE);
    }

    /// A link that came with the clone and ends at a file in the same checkout, such as
    /// `.bravebot/settings.json` pointing at `agents/settings.json`, is written through and stays a
    /// link. One that ends in `.git`, nowhere, or in a state directory the checkout holds is
    /// refused as one that leaves the checkout is.
    #[cfg(unix)]
    #[test]
    fn a_link_that_stays_in_the_checkout_is_written_through_and_one_that_leaves_it_is_not() {
        let directory = scratch("cli-mcp-link-inside");
        let checkout = checkout(&directory);
        let (outcome, _) = typing(&directory, ADD, "y\n");
        assert!(outcome.is_ok(), "{outcome:?}");
        let _ = std::fs::remove_dir_all(checkout.join(".bravebot"));
        let shared = checkout.join("shared");
        std::fs::create_dir_all(&shared).unwrap();
        let target = shared.join("settings.json");
        std::fs::write(&target, "{}").unwrap();
        std::fs::create_dir_all(checkout.join(".bravebot")).unwrap();
        let project = bravebot_config::project_settings_file(&checkout);
        std::os::unix::fs::symlink("../shared/settings.json", &project).unwrap();
        let enable = ["enable", "weather", "-s", "project"];

        let (outcome, _) = typing(&directory, &enable, "");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(project.symlink_metadata().unwrap().file_type().is_symlink());
        assert_eq!(text(&target), WEATHER_ALONE);

        let (outcome, _) = typing(&directory, &["disable", "weather", "-s", "project"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(project.symlink_metadata().unwrap().file_type().is_symlink());
        assert!(
            !std::fs::read_to_string(&target)
                .unwrap()
                .contains("weather")
        );

        // `.git` is inside the checkout and holds no settings.
        let git = checkout.join(".git");
        std::fs::create_dir_all(&git).unwrap();
        std::fs::write(git.join("settings.json"), "{}").unwrap();
        std::fs::remove_file(&project).unwrap();
        std::os::unix::fs::symlink("../.git/settings.json", &project).unwrap();
        let (outcome, _) = typing(&directory, &enable, "");
        assert_eq!(
            outcome.map_err(|(ending, _)| ending),
            Err(Ending::Configuration)
        );
        assert_eq!(
            std::fs::read_to_string(git.join("settings.json")).unwrap(),
            "{}"
        );

        // A link that ends at nothing says nowhere it stays.
        std::fs::remove_file(&project).unwrap();
        std::os::unix::fs::symlink("../shared/missing.json", &project).unwrap();
        let (outcome, _) = typing(&directory, &enable, "");
        assert_eq!(
            outcome.map_err(|(ending, _)| ending),
            Err(Ending::Configuration)
        );
        assert!(!shared.join("missing.json").exists());

        // The person's own files are not the checkout's where the checkout holds the state
        // directory, and are where it does not.
        let enclosing = scratch("cli-mcp-link-state");
        let state = enclosing.join("state");
        std::fs::create_dir_all(&state).unwrap();
        std::fs::write(state.join("settings.json"), "{}").unwrap();
        std::fs::create_dir_all(enclosing.join(".bravebot")).unwrap();
        let linked = enclosing.join(".bravebot").join("settings.json");
        std::os::unix::fs::symlink("../state/settings.json", &linked).unwrap();
        assert!(unlinked(&linked, &state).is_err());
        let elsewhere = scratch("cli-mcp-link-state-elsewhere");
        assert!(unlinked(&linked, &elsewhere).is_ok());
    }

    /// Without `-s`, `disable` takes the alias out of every file that requests it and names each;
    /// with one, out of that file alone. Every other key and alias stays, and so do the declaration
    /// and its approval.
    #[test]
    fn disable_takes_the_request_out_of_each_file_that_holds_it() {
        let directory = scratch("cli-mcp-disable");
        let checkout = checkout(&directory);
        let (outcome, _) = typing(&directory, ADD, "y\n");
        assert!(outcome.is_ok(), "{outcome:?}");
        let files = [
            bravebot_config::user_settings_file(&directory),
            bravebot_config::project_settings_file(&checkout),
            bravebot_config::local_settings_file(&checkout),
        ];
        let both = r#"{"theme": "dark", "mcp": {"request": ["weather", "docs"]}}"#;
        let docs = r#"{
  "mcp": {
    "request": [
      "docs"
    ]
  },
  "theme": "dark"
}
"#;
        for file in &files {
            std::fs::write(file, both).unwrap();
        }

        let (outcome, screen) = typing(&directory, &["disable", "weather", "-s", "project"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert_eq!(text(&files[1]), docs);
        assert_eq!(std::fs::read_to_string(&files[0]).unwrap(), both);
        assert_eq!(std::fs::read_to_string(&files[2]).unwrap(), both);
        assert_eq!(screen.lines().count(), 1, "{screen}");

        let (outcome, screen) = typing(&directory, &["disable", "weather"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        for file in &files {
            assert_eq!(text(file), docs, "{}", file.display());
        }
        for file in [&files[0], &files[2]] {
            let disabled = t!(mcp_disabled, alias = "weather", path = file_named(file));
            assert!(screen.contains(&disabled.to_string()), "{screen}");
        }
        assert_eq!(screen.lines().count(), 2, "{screen}");
        assert!(approved(&directory, &weather()));
        assert!(
            Declarations::read(&directory)
                .unwrap()
                .get("weather")
                .is_some()
        );

        let (outcome, screen) = typing(&directory, &["disable", "weather"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(screen.contains("weather is not enabled in"), "{screen}");
    }

    /// One file `disable` cannot read stops it before any is written, so the alias is not left
    /// requested in the one file nobody could see into and gone from the rest.
    #[test]
    fn disable_writes_no_file_where_one_cannot_be_read() {
        let directory = scratch("cli-mcp-disable-unreadable");
        let checkout = checkout(&directory);
        let user = bravebot_config::user_settings_file(&directory);
        let local = bravebot_config::local_settings_file(&checkout);
        std::fs::create_dir_all(local.parent().unwrap()).unwrap();
        let requested = r#"{"mcp": {"request": ["weather"]}}"#;
        std::fs::write(&user, requested).unwrap();
        std::fs::write(&local, r#"{"mcp": "#).unwrap();

        let (outcome, _) = typing(&directory, &["disable", "weather"], "");
        let (ending, said) = outcome.expect_err("an unreadable file was passed over");
        assert_eq!(ending, Ending::Configuration);
        assert!(said.contains(&file_named(&local)), "{said}");
        assert_eq!(std::fs::read_to_string(&user).unwrap(), requested);
        assert_eq!(std::fs::read_to_string(&local).unwrap(), r#"{"mcp": "#);
    }

    /// `add` takes `-s` as `enable` does, before the alias or among its flags, and requests the
    /// server in that scope once it is approved. A no, or nobody to ask, leaves it declared and
    /// requested nowhere, and says which `enable` asks again.
    #[test]
    fn add_requests_the_server_in_its_scope_only_once_approved() {
        let directory = scratch("cli-mcp-add-scope");
        let checkout = checkout(&directory);
        let user = bravebot_config::user_settings_file(&directory);
        let project = bravebot_config::project_settings_file(&checkout);
        let argv = ["--", "npx", "-y", "weather-mcp"];

        let mut args = vec!["add", "weather", "-s", "user"];
        args.extend(argv);
        let (outcome, screen) = typing(&directory, &args, "n\n");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(requested_in(&directory).is_empty());
        let again = t!(
            mcp_declared_not_enabled,
            alias = "weather",
            command = "bravebot mcp enable weather -s user"
        );
        assert!(screen.contains(&again.to_string()), "{screen}");

        let (outcome, screen) = unattended(&directory, &args);
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(requested_in(&directory).is_empty());
        let asked = t!(
            mcp_nobody_asked,
            alias = "weather",
            command = "bravebot mcp enable weather -s user"
        );
        assert!(screen.contains(&asked.to_string()), "{screen}");

        let (outcome, _) = typing(&directory, &args, "y\n");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert_eq!(requested_in(&directory), [(user, "weather".to_string())]);

        let mut first = vec!["add", "--scope", "project", "weather"];
        first.extend(argv);
        let (outcome, _) = typing(&directory, &first, "");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert_eq!(text(&project), WEATHER_ALONE);
        assert!(!bravebot_config::local_settings_file(&checkout).exists());
    }

    /// `-s` names one of three files, and names one: a missing, unknown or second value is refused
    /// before anything is written, and a word after it is counted in the place a stray one is named
    /// by.
    #[test]
    fn a_scope_is_one_of_three_and_given_once() {
        let directory = scratch("cli-mcp-scope-refused");
        let (outcome, _) = typing(&directory, ADD, "y\n");
        assert!(outcome.is_ok(), "{outcome:?}");
        let _ = std::fs::remove_dir_all(checkout(&directory).join(".bravebot"));
        for args in [
            &["enable", "weather", "-s", "global"][..],
            &["enable", "weather", "-s"],
            &["enable", "-s", "user", "weather", "-s", "project"],
            &["enable", "weather", "--scope=user"],
            &["disable", "weather", "-s", "everywhere"],
            &["add", "-s"],
            &["add", "-s", "user", "-s", "user", "weather", "--", "npx"],
            &[
                "add", "weather", "-s", "user", "--scope", "project", "--", "npx",
            ],
            &["add", "weather", "-s", "shared", "--", "npx"],
        ] {
            let (outcome, _) = typing(&directory, args, "y\n");
            assert_eq!(
                outcome.map_err(|(ending, _)| ending),
                Err(Ending::Argument),
                "{args:?}"
            );
        }
        assert!(requested_in(&directory).is_empty());
        assert!(!bravebot_config::user_settings_file(&directory).exists());

        let url = "https://weather.example/mcp";
        let stray = ["add", "-s", "user", "weather", "--http", url, "sk-live"];
        let (outcome, _) = typing(&directory, &stray, "y\n");
        let (_, said) = outcome.expect_err("a stray word was taken");
        assert_eq!(said, t!(mcp_add_stray_argument, position = 6).to_string());
        let stray = ["add", "-s", "user", "weather", "--env", "TOKEN", "sk-live"];
        let (outcome, _) = typing(&directory, &stray, "y\n");
        let (_, said) = outcome.expect_err("a stray word was taken");
        assert_eq!(said, t!(mcp_env_word_refused, position = 5).to_string());
    }

    /// An incognito session writes nothing, so `enable` and `disable` are refused there as every
    /// other writing command is, and the refusal names the command.
    #[test]
    fn enable_and_disable_write_nothing_incognito() {
        let directory = scratch("cli-mcp-enable-incognito");
        let (outcome, _) = typing(&directory, ADD, "y\n");
        assert!(outcome.is_ok(), "{outcome:?}");
        let local = bravebot_config::local_settings_file(&checkout(&directory));
        let before = std::fs::read(&local).expect("add enabled it");
        let home = Home {
            directory: Some(directory.clone()),
            writable: false,
        };
        for (command, args) in [
            ("disable", &["disable", "weather"][..]),
            ("enable", &["enable", "weather", "-s", "user"]),
        ] {
            let mut person = Person {
                answers: "y\n".as_bytes(),
                screen: Vec::new(),
                present: true,
            };
            let cwd = checkout(&directory);
            let outcome = run(
                &words(args),
                Ok(&cwd),
                &home,
                &Managed::default(),
                &|| unreachable!("{} reports on no session", args[0]),
                &mut person,
            );
            assert_eq!(
                outcome,
                Err((
                    Ending::Failed,
                    t!(mcp_not_while_incognito, command = command).to_string()
                ))
            );
        }
        assert_eq!(std::fs::read(&local).unwrap(), before);
        assert!(!bravebot_config::user_settings_file(&directory).exists());
    }

    /// Run a command at a terminal in `cwd`, with `directory` as the state directory.
    fn typing_from(
        cwd: &Path,
        directory: &Path,
        args: &[&str],
        typed: &str,
    ) -> (Result<(), Stopped>, String) {
        let home = Home {
            directory: Some(directory.to_path_buf()),
            writable: true,
        };
        let mut person = Person {
            answers: typed.as_bytes(),
            screen: Vec::new(),
            present: true,
        };
        let outcome = run(
            &words(args),
            Ok(cwd),
            &home,
            &Managed::default(),
            &|| unreachable!("{} reports on no session", args[0]),
            &mut person,
        );
        (outcome, String::from_utf8(person.screen).unwrap())
    }

    /// Run from the directory the state directory is in, a checkout's settings file is the user's
    /// own, and `disable` reads and writes it once, as the settings reader reads it once.
    #[test]
    fn disable_where_the_state_directory_is_writes_its_file_once() {
        let home = scratch("cli-mcp-disable-home");
        let directory = home.join(".bravebot");
        std::fs::create_dir_all(&directory).unwrap();
        let (outcome, _) = typing_from(&home, &directory, ADD, "y\n");
        assert!(outcome.is_ok(), "{outcome:?}");
        let (outcome, _) = typing_from(&home, &directory, &["enable", "weather", "-s", "user"], "");
        assert!(outcome.is_ok(), "{outcome:?}");

        let (outcome, screen) = typing_from(&home, &directory, &["disable", "weather"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        let empty = "{\n  \"mcp\": {\n    \"request\": []\n  }\n}\n";
        for file in [
            bravebot_config::user_settings_file(&directory),
            bravebot_config::local_settings_file(&home),
        ] {
            assert_eq!(text(&file), empty, "{}", file.display());
        }
        assert_eq!(screen.lines().count(), 2, "{screen}");
    }

    /// A state directory kept among somebody's dotfiles is theirs, so a request is written through
    /// it from the directory it is in, where a checkout's `.bravebot` link would be refused.
    #[cfg(unix)]
    #[test]
    fn a_linked_state_directory_is_written_through_from_the_directory_it_is_in() {
        let home = scratch("cli-mcp-enable-home-link");
        let kept = home.join("dotfiles");
        std::fs::create_dir_all(&kept).unwrap();
        let directory = home.join(".bravebot");
        std::os::unix::fs::symlink(&kept, &directory).unwrap();
        let (outcome, _) = typing_from(&home, &directory, ADD, "y\n");
        assert!(outcome.is_ok(), "{outcome:?}");
        let (outcome, _) = typing_from(
            &home,
            &directory,
            &["enable", "weather", "-s", "project"],
            "",
        );
        assert!(outcome.is_ok(), "{outcome:?}");

        assert_eq!(text(&kept.join("settings.local.json")), WEATHER_ALONE);
        assert_eq!(text(&kept.join("settings.json")), WEATHER_ALONE);
        assert!(
            directory
                .symlink_metadata()
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }

    /// Answers once it has made `link` lead to `target`: a checkout changing while the question
    /// waits.
    #[cfg(unix)]
    struct Relinking<'a> {
        link: &'a Path,
        target: &'a Path,
        answer: &'a [u8],
    }

    #[cfg(unix)]
    impl std::io::Read for Relinking<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            if self.link.symlink_metadata().is_err() {
                std::os::unix::fs::symlink(self.target, self.link)?;
            }
            std::io::Read::read(&mut self.answer, buffer)
        }
    }

    /// A link made in a checkout after its file was read and before the answer came is refused as
    /// one there from the start is, so the request does not go wherever it leads.
    #[cfg(unix)]
    #[test]
    fn a_link_made_while_the_question_waits_is_not_written_through() {
        let directory = scratch("cli-mcp-enable-relinked");
        let checkout = checkout(&directory);
        let (outcome, _) = typing(&directory, ADD, "n\n");
        assert!(outcome.is_ok(), "{outcome:?}");
        let elsewhere = directory.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        let link = checkout.join(".bravebot");
        assert!(link.symlink_metadata().is_err());

        let home = Home {
            directory: Some(directory.clone()),
            writable: true,
        };
        let mut person = Person {
            answers: std::io::BufReader::new(Relinking {
                link: &link,
                target: &elsewhere,
                answer: b"y\n",
            }),
            screen: Vec::new(),
            present: true,
        };
        let args = words(&["enable", "weather", "-s", "project"]);
        let outcome = run(
            &args,
            Ok(&checkout),
            &home,
            &Managed::default(),
            &|| unreachable!("enable reports on no session"),
            &mut person,
        );
        assert_eq!(
            outcome.map_err(|(ending, _)| ending),
            Err(Ending::Configuration)
        );
        assert!(link.symlink_metadata().is_ok(), "the question was not put");
        assert!(!elsewhere.join("settings.json").exists());
    }

    /// SERVERS-2: the settings file is written where the link check judged it, so a link made at
    /// `.bravebot` after the check and before the write is refused, whether the file was there or
    /// not, and the file it leads to is left as it was. Resolving the path again for the write
    /// without judging that resolution sends the document to the file the link names.
    #[cfg(unix)]
    #[test]
    fn a_link_made_after_the_check_and_before_the_write_is_not_written_through() {
        for existing in [true, false] {
            let directory = scratch("cli-mcp-write-relinked");
            let checkout = checkout(&directory);
            let project = checkout.join(".bravebot");
            std::fs::create_dir_all(&project).unwrap();
            let file = project.join("settings.json");
            if existing {
                std::fs::write(&file, "{}").unwrap();
            }
            let elsewhere = directory.join("elsewhere");
            std::fs::create_dir_all(&elsewhere).unwrap();
            let theirs = elsewhere.join("settings.json");
            std::fs::write(&theirs, "their own settings").unwrap();

            let mut settings = Destination::open(&file).unwrap();
            assert!(settings.request("weather"));
            let relink = || {
                std::fs::remove_dir_all(&project).unwrap();
                std::os::unix::fs::symlink(&elsewhere, &project).unwrap();
            };
            let outcome = write_settings_between(&settings, &directory, "enable", &relink);

            assert_eq!(
                outcome.map_err(|(ending, _)| ending),
                Err(Ending::Configuration),
                "existing: {existing}"
            );
            assert_eq!(text(&theirs), "their own settings", "existing: {existing}");
            assert_eq!(
                std::fs::read_dir(&elsewhere).unwrap().count(),
                1,
                "a temporary file was left behind, existing: {existing}"
            );
        }
    }

    /// A request that would take the file past what the settings reader reads is refused before
    /// the declaration is written or the question put, so the refusal leaves nothing behind.
    #[test]
    fn add_refuses_a_request_the_file_cannot_hold_before_declaring_anything() {
        let directory = scratch("cli-mcp-add-too-large");
        let local = bravebot_config::local_settings_file(&checkout(&directory));
        std::fs::create_dir_all(local.parent().unwrap()).unwrap();
        // Under the limit as written, and past it once each entry is on a line of its own.
        let entries = vec!["0"; 20_000].join(",");
        let written = format!("{{\"list\":[{entries}]}}");
        std::fs::write(&local, &written).unwrap();

        let (outcome, _) = typing(&directory, ADD, "y\n");
        assert_eq!(
            outcome.map_err(|(ending, _)| ending),
            Err(Ending::Configuration)
        );
        assert!(!mcp::declarations_file(&directory).exists());
        assert!(!approved(&directory, &weather()));
        assert_eq!(text(&local), written);
    }

    /// A no, or nobody to ask, where the file already requests the server leaves the request
    /// standing and says so, rather than that the server is not enabled.
    #[test]
    fn a_no_says_a_request_already_in_the_file_still_stands() {
        let directory = scratch("cli-mcp-no-still-requested");
        let local = bravebot_config::local_settings_file(&checkout(&directory));
        std::fs::create_dir_all(local.parent().unwrap()).unwrap();
        let requested = r#"{"mcp": {"request": ["weather"]}}"#;
        std::fs::write(&local, requested).unwrap();
        let stands = t!(
            mcp_requested_not_approved,
            alias = "weather",
            path = file_named(&local)
        )
        .to_string();

        let (outcome, screen) = typing(&directory, ADD, "n\n");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(screen.contains(&stands), "{screen}");
        let (outcome, screen) = unattended(&directory, ADD);
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(screen.contains(&stands), "{screen}");
        let (outcome, _) = typing(&directory, &["enable", "weather"], "n\n");
        assert_eq!(outcome, Err((Ending::Refused, stands.clone())));
        let (outcome, _) = unattended(&directory, &["enable", "weather"]);
        assert_eq!(outcome, Err((Ending::Refused, stands)));
        assert_eq!(std::fs::read_to_string(&local).unwrap(), requested);
    }

    /// SERVERS-12: a server the managed layer refuses is still enabled where it is asked for, since
    /// the request is the person's, and the line after it says no session starts it, and why.
    #[test]
    fn enabling_a_server_the_managed_layer_refuses_says_it_is_not_started() {
        let directory = scratch("cli-mcp-enable-managed");
        let managed = directory.join("managed.json");
        std::fs::write(
            &managed,
            r#"{"mcp": {"deny": [{"command": ["/opt/weather-mcp"]}]}}"#,
        )
        .unwrap();
        let reason = t!(
            managed_denied,
            path = managed.display().to_string(),
            entry = "command /opt/weather-mcp"
        );
        let refused = t!(mcp_enabled_not_started, alias = "weather", reason = reason).to_string();

        let add = ["add", "weather", "--", "/opt/weather-mcp"];
        let (outcome, screen) = typing(&directory, &add, "y\n");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(screen.contains(&refused), "{screen}");
        let (outcome, screen) = typing(&directory, &["enable", "weather", "-s", "project"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(screen.contains(&refused), "{screen}");

        let (outcome, screen) = typing(&directory, &["add", "docs", "--", "/opt/docs-mcp"], "y\n");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(!screen.contains("not started"), "{screen}");
    }

    const WEATHER: &str =
        r#"{"servers":{"weather":{"transport":"http","url":"http://127.0.0.1:1/mcp"}}}"#;

    /// Installs the plugin `name`, whose servers file holds `servers`, into the state directory
    /// `directory` with the call a front end makes after the person says yes to its listing.
    fn plugin(directory: &Path, name: &str, servers: &str) {
        let source = directory.with_file_name(format!(
            "{}-source-{name}",
            directory
                .file_name()
                .expect("a named directory")
                .to_string_lossy()
        ));
        let _ = std::fs::remove_dir_all(&source);
        std::fs::create_dir_all(&source).expect("source");
        std::fs::write(
            source.join("plugin.toml"),
            format!(
                "name = \"{name}\"\nversion = \"1.0.0\"\ndescription = \"A demo\"\nservers = \"servers.json\"\n"
            ),
        )
        .expect("manifest");
        std::fs::write(source.join("servers.json"), servers).expect("servers");
        bravebot_agent::plugins::install(&source, directory).expect("install the plugin");
    }

    /// What a yes to the plugin's server `alias` is recorded against.
    fn plugin_digest(directory: &Path, alias: &str) -> bravebot_config::mcp::Digest {
        let carried = PluginServers::read(directory);
        let Some(Listed::Server(server)) = carried.find(alias) else {
            panic!("no server of a plugin is reached as {alias}");
        };
        server.digest().expect("a usable server")
    }

    /// The person's yes to the plugin's server `alias`, as a session at a terminal records it.
    fn say_yes_to(directory: &Path, alias: &str, plugin: &str, named: &str) {
        let digest = plugin_digest(directory, alias);
        let mut approvals = Approvals::read(directory);
        approvals.approve_plugin(plugin, named, digest);
        std::fs::write(mcp::approvals_file(directory), approvals.to_text()).expect("approvals");
    }

    /// What `list` ended with and printed.
    type Printed = (Result<(), Stopped>, String);

    /// The lines the MCP block of `doctor` prints, and whether it fails.
    type Examined = (Vec<String>, bool);

    /// `list` and the MCP block of `doctor` for the same state directory and checkout.
    fn listed_and_examined(directory: &Path) -> (Printed, Examined) {
        let here = requesting(directory, &[]);
        let listed = typing_in(directory, &here, &["list"], "");
        let home = Home {
            directory: Some(directory.to_path_buf()),
            writable: false,
        };
        let examined = examined(
            &home,
            &Managed::at(&directory.join("managed.json")),
            Ok(here),
        );
        (listed, examined)
    }

    /// The words of the row `list` printed for `alias`, and the lines under it.
    fn plugin_row<'a>(listed: &'a str, alias: &str) -> (Vec<&'a str>, Vec<&'a str>) {
        let row = listed
            .lines()
            .find(|line| line.split_whitespace().next() == Some(alias))
            .unwrap_or_else(|| panic!("no row for {alias}: {listed}"));
        (row.split_whitespace().collect(), under(listed, alias))
    }

    /// The lines from the heading over the plugin block to the end.
    fn plugin_block<'a>(lines: &[&'a str]) -> Vec<&'a str> {
        let heading = t!(mcp_list_plugins).to_string();
        lines
            .iter()
            .position(|line| *line == heading)
            .map(|at| lines[at..].to_vec())
            .unwrap_or_default()
    }

    /// SERVERS-14, PLUGIN-7: `list` gives a row for a server an installed plugin carries, under its
    /// joined alias `<plugin>_<alias>`, with its transport, `unapproved` where nobody said yes to it,
    /// its short digest and the plugin that carries it, after the declared servers and under a
    /// heading of its own. The row says a session at a terminal asks first and never names
    /// `bravebot mcp approve`, which reads `mcp.json` only. The state directory with no declaration
    /// still lists it, and one with neither says today's line.
    ///
    /// Rejects a `list` that returns early because no declaration is written, which prints nothing
    /// for the plugin's server, one that prints the row as approved from the declaration's digest, one
    /// that leaves out a server nobody approved, and a row that does not say which plugin carries it.
    #[test]
    fn list_shows_an_installed_plugins_server_unapproved_under_its_joined_alias_with_its_plugin() {
        let directory = scratch("cli-mcp-list-plugin-server");
        let (outcome, listed) = typing(&directory, &["list"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        let nothing = t!(
            mcp_none_declared,
            path = printable_path(&mcp::declarations_file(&directory))
        )
        .to_string();
        assert_eq!(listed.trim_end(), nothing, "neither declared nor carried");

        plugin(&directory, "demo", WEATHER);
        let (outcome, listed) = typing(&directory, &["list"], "");
        assert!(outcome.is_ok(), "{outcome:?}: {listed}");
        assert!(listed.contains(&nothing), "{listed}");
        let (row, below) = plugin_row(&listed, "demo_weather");
        let digest = plugin_digest(&directory, "demo_weather").short();
        assert_eq!(
            row,
            ["demo_weather", "http", "unapproved", digest.as_str()],
            "{listed}"
        );
        assert!(
            below.contains(&t!(servers_carried_by, plugin = "demo").as_str()),
            "{below:?}"
        );
        assert!(
            below.contains(&t!(mcp_plugin_asks)),
            "a session at a terminal asks: {below:?}"
        );
        assert!(!listed.contains("mcp approve"), "{listed}");

        let heading = listed
            .lines()
            .position(|line| line == t!(mcp_list_plugins))
            .expect("the heading over the plugin block");
        let row_at = listed
            .lines()
            .position(|line| line.trim_start().starts_with("demo_weather "))
            .expect("the row");
        assert!(heading < row_at, "{listed}");

        let (outcome, _) = typing(
            &directory,
            &["add", "docs", "--http", "https://docs.example"],
            "n\n",
        );
        assert!(outcome.is_ok(), "{outcome:?}");
        let (outcome, listed) = typing(&directory, &["list"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        let declared = listed
            .lines()
            .position(|line| line.trim_start().starts_with("docs "))
            .expect("the declared row");
        let carried = listed
            .lines()
            .position(|line| line.trim_start().starts_with("demo_weather "))
            .expect("the plugin's row");
        assert!(declared < carried, "declared rows come first: {listed}");
    }

    /// SERVERS-14: `bravebot doctor` prints the rows `list` prints, and fails exactly where `list`
    /// does. A server of a plugin that cannot be used (its joined alias is too long) fails both, in
    /// the words of the too-long message and not the one that says the alias is not one, and a
    /// plugin whose files changed or that is turned off fails neither.
    ///
    /// Rejects a `doctor` that prints the declared rows only, one that drifts from `list` in its
    /// plugin rows, one that fails for a changed tree or a plugin turned off, and a too-long alias
    /// that is listed and counted nowhere.
    #[test]
    fn doctor_prints_the_rows_list_prints_and_fails_exactly_where_list_does() {
        let directory = scratch("cli-mcp-doctor-plugin-server");
        plugin(&directory, "demo", WEATHER);
        let long = "a".repeat(61);
        plugin(
            &directory,
            "wide",
            &format!(
                r#"{{"servers":{{"{long}":{{"transport":"http","url":"http://127.0.0.1:1/mcp"}}}}}}"#
            ),
        );

        let ((outcome, screen), (examined, failed)) = listed_and_examined(&directory);
        let listed: Vec<&str> = screen.lines().collect();
        let examined: Vec<&str> = examined.iter().map(String::as_str).collect();
        let listed_block = plugin_block(&listed);
        assert!(listed_block.len() > 1, "{screen}");
        assert_eq!(listed_block, plugin_block(&examined), "{screen}");
        let joined = format!("wide_{long}");
        let too_long = listed_block
            .iter()
            .find(|line| line.trim_start().starts_with(&joined))
            .unwrap_or_else(|| panic!("no row for the too-long alias: {screen}"));
        assert!(
            too_long.contains(&t!(mcp_plugin_too_long).to_string()),
            "{too_long}"
        );
        assert!(
            !too_long.contains(&t!(mcp_problem_alias).to_string()),
            "{too_long}"
        );
        let (ending, said) = outcome.expect_err("an entry that cannot be used fails list");
        assert_eq!(ending, Ending::Configuration);
        assert!(
            said.contains(&t!(mcp_list_plugin_unusable, count = 1).to_string()),
            "{said}"
        );
        assert!(failed, "doctor fails where list does");

        // The plugin that cannot be used is taken away; a changed tree is listed and fails neither.
        bravebot_agent::plugins::remove(&directory, "wide").expect("remove the plugin");
        std::fs::write(
            bravebot_agent::plugins::installed_dir(&directory, "demo").join("extra.txt"),
            "added after the install",
        )
        .expect("change the tree");
        let ((outcome, screen), (examined, failed)) = listed_and_examined(&directory);
        assert!(
            outcome.is_ok(),
            "a changed tree is no failure: {outcome:?}: {screen}"
        );
        assert!(!failed, "{examined:?}");
        let listed: Vec<&str> = screen.lines().collect();
        let examined: Vec<&str> = examined.iter().map(String::as_str).collect();
        assert_eq!(plugin_block(&listed), plugin_block(&examined), "{screen}");
    }

    /// A plugin's server is `approved` only after the person's yes to that server is recorded as a
    /// plugin line, and then a session starts it unasked. A home approval of the same declaration
    /// under the same alias leaves it `unapproved`.
    ///
    /// Rejects a row that reads `Approvals::approves` on the declaration's digest, which says
    /// approved where a session still asks, and one that never reads the plugin line.
    #[test]
    fn a_plugin_server_is_approved_only_after_a_yes_to_that_server_is_recorded() {
        let directory = scratch("cli-mcp-list-plugin-approval");
        plugin(&directory, "demo", WEATHER);

        let declaration = Declaration::http("http://127.0.0.1:1/mcp".to_string()).unwrap();
        let mut approvals = Approvals::default();
        approvals.approve("demo_weather", declaration.digest());
        std::fs::write(mcp::approvals_file(&directory), approvals.to_text()).expect("approvals");
        let (_, listed) = typing(&directory, &["list"], "");
        let (row, below) = plugin_row(&listed, "demo_weather");
        assert_eq!(
            row[2], "unapproved",
            "a home approval is not a yes to this server: {listed}"
        );
        assert!(below.contains(&t!(mcp_plugin_asks)), "{below:?}");

        say_yes_to(&directory, "demo_weather", "demo", "weather");
        let (outcome, listed) = typing(&directory, &["list"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        let (row, below) = plugin_row(&listed, "demo_weather");
        assert_eq!(row[2], "approved", "{listed}");
        assert!(below.contains(&t!(mcp_plugin_starts)), "{below:?}");
        assert!(!below.contains(&t!(mcp_plugin_asks)), "{below:?}");
    }

    /// A plugin that is turned off is named on one line and its servers are not listed, and that is
    /// no failure of `list` or `doctor`.
    ///
    /// Rejects a listing that reads a turned-off plugin's servers file for display (PLUGIN-11), one
    /// that says nothing of the plugin, and one that fails for it.
    #[test]
    fn a_plugin_turned_off_is_named_once_and_its_servers_are_not_listed() {
        let directory = scratch("cli-mcp-list-plugin-off");
        plugin(&directory, "demo", WEATHER);
        bravebot_agent::plugins::set_enabled(&directory, "demo", false).expect("turn it off");

        let ((outcome, screen), (examined, failed)) = listed_and_examined(&directory);
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(!failed, "{examined:?}");
        let off = format!("  {}", t!(mcp_plugin_turned_off, plugin = "demo"));
        assert_eq!(
            screen.lines().filter(|line| *line == off).count(),
            1,
            "{screen}"
        );
        assert!(examined.contains(&off), "{examined:?}");
        assert!(!screen.contains("demo_weather"), "{screen}");
        assert!(
            examined.iter().all(|line| !line.contains("demo_weather")),
            "{examined:?}"
        );

        let (outcome, said) = typing(&directory, &["get", "demo_weather"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(
            said.contains(
                &t!(
                    servers_plugin_disabled,
                    alias = "demo_weather",
                    plugin = "demo"
                )
                .to_string()
            ),
            "{said}"
        );
    }

    /// A plugin whose directory no longer holds what was installed shows its server with the
    /// sentence that its files no longer match, and `list` still succeeds.
    ///
    /// Rejects a listing that never hashes the plugin's directory again, which would show a changed
    /// tree as startable, and one that fails where a session would still open.
    #[test]
    fn a_plugin_whose_files_changed_says_so_under_its_server_and_fails_nothing() {
        let directory = scratch("cli-mcp-list-plugin-changed");
        plugin(&directory, "demo", WEATHER);
        say_yes_to(&directory, "demo_weather", "demo", "weather");
        std::fs::write(
            bravebot_agent::plugins::installed_dir(&directory, "demo").join("extra.txt"),
            "added after the install",
        )
        .expect("change the tree");

        let ((outcome, listed), (examined, failed)) = listed_and_examined(&directory);
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(!failed, "{examined:?}");
        let (_, below) = plugin_row(&listed, "demo_weather");
        let changed = t!(
            servers_plugin_changed,
            alias = "demo_weather",
            plugin = "demo"
        )
        .to_string();
        assert!(below.contains(&changed.as_str()), "{below:?}");
        assert!(!below.contains(&t!(mcp_plugin_starts)), "{below:?}");
    }

    /// `get` for a server of a plugin whose directory no longer holds what was installed succeeds,
    /// draws the declaration and the approval it has, says the plugin's files no longer match, and
    /// does not say a session starts it or asks about it, since a changed plugin starts nothing.
    ///
    /// Rejects a `get` that leaves out the note for a changed directory, which shows a server no
    /// session starts as one that is ready, one that fails for it, and one that says a session
    /// starts the server or asks about it.
    #[test]
    fn get_for_a_plugin_whose_files_changed_draws_the_server_and_says_its_files_changed() {
        let directory = scratch("cli-mcp-get-plugin-changed");
        plugin(&directory, "demo", WEATHER);
        say_yes_to(&directory, "demo_weather", "demo", "weather");
        let digest = plugin_digest(&directory, "demo_weather");
        std::fs::write(
            bravebot_agent::plugins::installed_dir(&directory, "demo").join("extra.txt"),
            "added after the install",
        )
        .expect("change the tree");

        let (outcome, said) = typing(&directory, &["get", "demo_weather"], "");

        assert!(outcome.is_ok(), "{outcome:?}: {said}");
        assert!(
            said.contains(&t!(servers_carried_by, plugin = "demo").to_string()),
            "{said}"
        );
        assert!(said.contains("http://127.0.0.1:1/mcp"), "{said}");
        assert!(said.contains(&digest.to_string()), "{said}");
        assert!(
            said.lines().any(|line| line.trim() == t!(mcp_approved)),
            "{said}"
        );
        let changed = t!(
            servers_plugin_changed,
            alias = "demo_weather",
            plugin = "demo"
        )
        .to_string();
        assert!(said.lines().any(|line| line.trim() == changed), "{said}");
        assert!(!said.contains(&t!(mcp_plugin_starts).to_string()), "{said}");
        assert!(!said.contains(&t!(mcp_plugin_asks).to_string()), "{said}");
    }

    /// A joined alias over the length an alias may have is listed with the message that says it is
    /// too long, and makes `list` fail, as an unusable declaration does. `get` fails the same way.
    ///
    /// Rejects the message that says the alias is not one, which is untrue of it, and a listing that
    /// drops the entry or counts nothing.
    #[test]
    fn a_joined_alias_that_is_too_long_is_listed_as_such_and_fails_list_and_get() {
        let directory = scratch("cli-mcp-list-plugin-too-long");
        let long = "a".repeat(61);
        plugin(
            &directory,
            "demo",
            &format!(
                r#"{{"servers":{{"{long}":{{"transport":"http","url":"http://127.0.0.1:1/mcp"}}}}}}"#
            ),
        );
        let joined = format!("demo_{long}");
        let (outcome, listed) = typing(&directory, &["list"], "");
        let (ending, said) = outcome.expect_err("an entry that cannot be used fails list");
        assert_eq!(ending, Ending::Configuration);
        assert_eq!(said, t!(mcp_list_plugin_unusable, count = 1), "{said}");
        let row = listed
            .lines()
            .find(|line| line.trim_start().starts_with(&joined))
            .unwrap_or_else(|| panic!("no row: {listed}"));
        assert!(row.contains(&t!(mcp_plugin_too_long).to_string()), "{row}");
        assert!(!row.contains(&t!(mcp_problem_alias).to_string()), "{row}");

        let (outcome, _) = typing(&directory, &["get", &joined], "");
        let (ending, said) = outcome.expect_err("get fails for an entry that cannot be used");
        assert_eq!(ending, Ending::Configuration);
        assert!(
            said.contains(&t!(mcp_plugin_too_long).to_string()),
            "{said}"
        );
    }

    /// A declaration in `mcp.json` under the same joined alias wins: it is the only live row, the
    /// plugin's is not listed as one, and a line says once that the plugin's server of that name is
    /// not used. `get` draws the declared server and says the same.
    ///
    /// Rejects a listing that shows both as live rows, which would offer a server a session never
    /// starts, and one that says nothing about the plugin's.
    #[test]
    fn a_declaration_under_the_same_joined_alias_is_the_only_live_row() {
        let directory = scratch("cli-mcp-list-plugin-shadowed");
        plugin(&directory, "demo", WEATHER);
        let (outcome, _) = typing(
            &directory,
            &["add", "demo_weather", "--stdio", "--", "/opt/srv"],
            "n\n",
        );
        assert!(outcome.is_ok(), "{outcome:?}");

        let shadowed = t!(
            servers_plugin_shadowed,
            alias = "demo_weather",
            plugin = "demo"
        )
        .to_string();
        let ((outcome, listed), (examined, _)) = listed_and_examined(&directory);
        assert!(outcome.is_ok(), "{outcome:?}");
        let examined = examined.join("\n");
        for (which, text) in [("list", &listed), ("doctor", &examined)] {
            let words: Vec<Vec<&str>> = text
                .lines()
                .map(|line| line.split_whitespace().collect())
                .filter(|words: &Vec<&str>| words.first() == Some(&"demo_weather"))
                .collect();
            assert_eq!(
                words
                    .iter()
                    .filter(|words| words.get(1) == Some(&"stdio"))
                    .count(),
                1,
                "{which}: {text}"
            );
            assert!(
                words.iter().all(|words| words.get(1) != Some(&"http")),
                "{which}: the plugin's server is not a live row: {text}"
            );
            assert_eq!(
                text.lines().filter(|line| line.trim() == shadowed).count(),
                1,
                "{which}: {text}"
            );
        }

        let (outcome, said) = typing(&directory, &["get", "demo_weather"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(said.contains("/opt/srv"), "{said}");
        assert!(!said.contains("127.0.0.1"), "{said}");
        assert!(said.lines().any(|line| line.trim() == shadowed), "{said}");
    }

    /// `get <plugin>_<alias>` draws the declaration a session uses, names the plugin that carries
    /// it, shows the digest a yes is recorded against and says whether it is approved. The sentence
    /// for an unapproved one says a session at a terminal asks before starting it and does not name
    /// `bravebot mcp approve`, which answers `not declared` for a plugin's alias. A name nobody
    /// carries is still not declared.
    ///
    /// Rejects a `get` that fails `not declared` for a plugin's alias, one that says to run
    /// `bravebot mcp approve`, one that says approved from the declaration's digest, and one that
    /// shows no digest.
    #[test]
    fn get_draws_a_plugins_server_names_its_plugin_and_says_where_it_is_approved() {
        let directory = scratch("cli-mcp-get-plugin-server");
        plugin(&directory, "demo", WEATHER);
        let digest = plugin_digest(&directory, "demo_weather");

        let (outcome, said) = typing(&directory, &["get", "demo_weather"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(
            said.contains(&t!(servers_carried_by, plugin = "demo").to_string()),
            "{said}"
        );
        assert!(said.contains("demo_weather"), "{said}");
        assert!(said.contains("http://127.0.0.1:1/mcp"), "{said}");
        assert!(said.contains(&digest.to_string()), "{said}");
        let unapproved = said
            .lines()
            .find(|line| line.trim() == t!(mcp_unapproved_plugin))
            .unwrap_or_else(|| panic!("no unapproved line: {said}"));
        assert!(!said.contains("mcp approve"), "{said}");
        assert!(!unapproved.contains("mcp approve"), "{unapproved}");

        say_yes_to(&directory, "demo_weather", "demo", "weather");
        let (outcome, said) = typing(&directory, &["get", "demo_weather"], "");
        assert!(outcome.is_ok(), "{outcome:?}");
        assert!(
            said.lines().any(|line| line.trim() == t!(mcp_approved)),
            "{said}"
        );
        assert!(
            !said.contains(&t!(mcp_unapproved_plugin).to_string()),
            "{said}"
        );

        let (outcome, _) = typing(&directory, &["get", "demo_nothing"], "");
        assert_eq!(outcome, Err(not_declared("demo_nothing")));
        let (outcome, _) = typing(&directory, &["get", "other_weather"], "");
        assert_eq!(outcome, Err(not_declared("other_weather")));
    }

    /// What a plugin's servers file chooses is drawn written out: an argument holding ESC and a
    /// newline and a url holding a character no terminal draws as itself, in `get` and in `list`
    /// for a server whose alias is valid, and an alias that holds a control character in the list.
    /// No line printed holds a control character, and the written-out forms are there.
    ///
    /// Rejects a `get` that prints argv or url as the plugin wrote them, a row that prints a key the
    /// plugin chose without `shown`, and a width counted over the raw text.
    #[test]
    fn what_a_plugin_wrote_is_drawn_written_out_in_get_and_list() {
        let directory = scratch("cli-mcp-plugin-control-characters");
        plugin(
            &directory,
            "demo",
            r#"{"servers":{"shell":{"transport":"stdio","argv":["/bin/echo","a\u001b[2J\nb"]},"maps":{"transport":"http","url":"http://127.0.0.1:1/mcp\u202e"},"x\u001b[2J\nsecond":{"transport":"http","url":"http://127.0.0.1:1/mcp"}}}"#,
        );
        let clean = |which: &str, text: &str| {
            for line in text.lines() {
                assert!(
                    !line.chars().any(char::is_control),
                    "{which}: a control character reached a line: {line:?}"
                );
            }
        };

        let (outcome, said) = typing(&directory, &["get", "demo_shell"], "");
        assert!(outcome.is_ok(), "{outcome:?}: {said}");
        clean("get argv", &said);
        assert!(said.contains("a\\u{1b}[2J\\nb"), "{said}");

        let (outcome, said) = typing(&directory, &["get", "demo_maps"], "");
        assert!(outcome.is_ok(), "{outcome:?}: {said}");
        clean("get url", &said);
        assert!(said.contains("\\u{202e}"), "{said}");

        let (outcome, listed) = typing(&directory, &["list"], "");
        let (ending, _) = outcome.expect_err("an entry whose alias is not one cannot be used");
        assert_eq!(ending, Ending::Configuration);
        clean("list", &listed);
        assert!(listed.contains("demo_x\\u{1b}[2J\\nsecond"), "{listed}");
        assert!(listed.contains("demo_shell"), "{listed}");
    }

    /// SERVERS-14, PLUGIN-7: a checkout whose settings request the alias of a server an installed
    /// plugin carries, or of a server of a plugin that is turned off, is not told its request is
    /// `declared nowhere`. A session reaches that alias through the plugin, and the plugin's block
    /// of the list answers for it. A request for an alias nobody carries and no `mcp.json` declares
    /// is still told so, once, so the filter drops the plugin's aliases and no other.
    ///
    /// Rejects a `report` that calls every request not in `mcp.json` undeclared, which tells the
    /// person a plugin's server was never found while the plugin block lists it, and a filter that
    /// hides every request instead of the ones a plugin answers for.
    #[test]
    fn a_request_for_an_alias_a_plugin_carries_is_not_reported_as_declared_nowhere() {
        let directory = scratch("cli-mcp-list-plugin-request");
        plugin(&directory, "demo", WEATHER);
        plugin(&directory, "idle", WEATHER);
        bravebot_agent::plugins::set_enabled(&directory, "idle", false).expect("turn it off");
        let here = requesting(
            &directory,
            &["demo_weather", "idle_weather", "demo_nothing", "calendar"],
        );
        let file = &requested_by();
        // The row pads the alias to the widest one, so it is told by its first word and its ending.
        let told_nowhere = |listed: &str, alias: &str| {
            listed
                .lines()
                .filter(|line| {
                    line.split_whitespace().next() == Some(alias)
                        && line.ends_with(&t!(mcp_requested_undeclared, file = file))
                })
                .count()
        };

        let (outcome, listed) = typing_in(&directory, &here, &["list"], "");

        assert!(outcome.is_ok(), "{outcome:?}: {listed}");
        for alias in ["calendar", "demo_nothing"] {
            assert_eq!(
                told_nowhere(&listed, alias),
                1,
                "{alias} is requested and carried by no plugin: {listed}"
            );
        }
        for alias in ["demo_weather", "idle_weather"] {
            assert_eq!(
                told_nowhere(&listed, alias),
                0,
                "{alias} is answered for by its plugin: {listed}"
            );
        }
        let (row, _) = plugin_row(&listed, "demo_weather");
        assert_eq!(row[1], "http", "the plugin's block lists it: {listed}");
        assert!(
            listed.contains(&format!("  {}", t!(mcp_plugin_turned_off, plugin = "idle"))),
            "{listed}"
        );
    }

    /// A plugin's servers file may hold an entry whose alias is thousands of characters, and the
    /// file may be 64 KiB. That entry is drawn as it is and does not set the width of the alias
    /// column or the indent under every other row: no line `list` or `doctor` prints is longer than
    /// the long alias drawn written out plus 200 characters, the whole output is no more than 2,000
    /// characters longer than that, and the plugin's other servers are padded to the longest alias
    /// a session can reach, as before.
    ///
    /// Rejects a column width taken from every alias in the plugin's file, which pads each row and
    /// indents each line under it by the length of an alias no session reaches, so one entry makes
    /// output of tens of megabytes.
    #[test]
    fn a_plugin_alias_no_session_reaches_does_not_widen_the_rows_of_the_others() {
        let directory = scratch("cli-mcp-plugin-long-alias");
        let entry = r#"{"transport":"http","url":"http://127.0.0.1:1/mcp"}"#;
        let (front, back) = ("a".repeat(2_500), "b".repeat(2_499));
        plugin(
            &directory,
            "demo",
            &format!(
                r#"{{"servers":{{"ok":{entry},"weather":{entry},"{front}\u001b{back}":{entry}}}}}"#
            ),
        );
        let joined = format!("demo_{front}\u{1b}{back}");
        let long = shown(&joined);
        assert!(
            long.chars().count() > 5_000,
            "the alias is drawn written out"
        );
        let bound = long.chars().count() + 200;

        let ((outcome, listed), (examined, failed)) = listed_and_examined(&directory);

        let (ending, _) = outcome.expect_err("an entry whose alias is not one fails list");
        assert_eq!(ending, Ending::Configuration);
        assert!(failed, "doctor fails where list does");
        let own_row = format!(
            "  {long}  {}",
            t!(mcp_cannot_be_used, problem = problem(&Problem::Alias))
        );
        let widest = "demo_weather".len();
        let padded = format!("  {}  http ", pad("demo_ok", widest));
        let carried_by = format!(
            "{}{}",
            " ".repeat(2 + widest + 2),
            t!(servers_carried_by, plugin = "demo")
        );
        let examined = examined.join("\n");
        for (which, text) in [("list", &listed), ("doctor", &examined)] {
            let longest = text
                .lines()
                .map(|line| line.chars().count())
                .max()
                .unwrap_or_default();
            assert!(
                longest <= bound,
                "{which}: a line of {longest} characters, over the bound of {bound}"
            );
            // One long alias padded into every row and indent keeps each line under the bound
            // above and makes the whole output several times as long, so the total is bounded too.
            let total = text.chars().count();
            assert!(
                total <= bound + 2_000,
                "{which}: {total} characters in all, over {}",
                bound + 2_000
            );
            assert!(
                text.lines().any(|line| line == own_row),
                "{which}: the long alias is drawn as it is, with no padding"
            );
            assert!(
                text.lines().any(|line| line.starts_with(&padded)),
                "{which}: a usable server is padded to the longest alias a session reaches"
            );
            assert_eq!(
                text.lines().filter(|line| *line == carried_by).count(),
                3,
                "{which}: every line under a row is indented to that width"
            );
        }
    }

    /// A plugin's servers file may hold an entry whose alias is short and is still not one a session
    /// reaches, because it holds a character an alias lacks. That entry is drawn as it is, written
    /// out, and does not widen the alias column or the indent under the other rows, which are padded
    /// to the longest alias a session can reach.
    ///
    /// Rejects a column that takes every alias no longer than the limit for one a session reaches,
    /// which pads each row by the written-out form of an alias holding a control character.
    #[test]
    fn a_short_plugin_alias_no_session_reaches_does_not_widen_the_rows_of_the_others() {
        let directory = scratch("cli-mcp-plugin-short-odd-alias");
        let entry = r#"{"transport":"http","url":"http://127.0.0.1:1/mcp"}"#;
        plugin(
            &directory,
            "demo",
            &format!(
                r#"{{"servers":{{"ok":{entry},"weather":{entry},"x\u001b[2J\nsecond":{entry}}}}}"#
            ),
        );
        let joined = "demo_x\u{1b}[2J\nsecond";
        assert!(joined.len() <= mcp::MAX_ALIAS, "the alias is short");
        assert!(!mcp::is_alias(joined), "and no session reaches it");
        let odd = shown(joined);
        let widest = "demo_weather".len();
        assert!(
            odd.chars().count() > widest,
            "written out it is wider than the others"
        );

        let ((outcome, listed), (examined, failed)) = listed_and_examined(&directory);

        let (ending, _) = outcome.expect_err("an entry whose alias is not one fails list");
        assert_eq!(ending, Ending::Configuration);
        assert!(failed, "doctor fails where list does");
        let own_row = format!(
            "  {odd}  {}",
            t!(mcp_cannot_be_used, problem = problem(&Problem::Alias))
        );
        let padded = format!("  {}  http ", pad("demo_ok", widest));
        let carried_by = format!(
            "{}{}",
            " ".repeat(2 + widest + 2),
            t!(servers_carried_by, plugin = "demo")
        );
        let examined = examined.join("\n");
        for (which, text) in [("list", &listed), ("doctor", &examined)] {
            assert!(
                text.lines().any(|line| line == own_row),
                "{which}: the alias is drawn as it is, with no padding: {text}"
            );
            assert!(
                text.lines().any(|line| line.starts_with(&padded)),
                "{which}: a usable server is padded to the longest alias a session reaches: {text}"
            );
            assert_eq!(
                text.lines().filter(|line| *line == carried_by).count(),
                3,
                "{which}: every line under a row is indented to that width: {text}"
            );
        }
    }

    /// A joined alias of exactly the longest length an alias may have is a usable server: `list`
    /// and `doctor` give it a normal row with the approval a session would act on, no too-long line,
    /// and neither fails, and `get` draws it. One character more is listed with the too-long line
    /// and fails `list`, `doctor` and `get`. Both lengths come from `mcp::MAX_ALIAS`, the limit
    /// `mcp::is_alias` checks.
    ///
    /// Rejects a limit applied off by one in either direction in the listing: a server at the
    /// limit listed as too long, or one over it listed as usable.
    #[test]
    fn a_joined_alias_at_the_longest_length_lists_as_usable_and_one_more_lists_as_too_long() {
        let room = mcp::MAX_ALIAS - plugin_servers::alias_of("demo", "").len();
        let servers = |alias: &str| {
            format!(
                r#"{{"servers":{{"{alias}":{{"transport":"http","url":"http://127.0.0.1:1/mcp"}}}}}}"#
            )
        };
        let too_long = t!(mcp_plugin_too_long).to_string();

        let directory = scratch("cli-mcp-plugin-joined-at-limit");
        let joined = plugin_servers::alias_of("demo", &"x".repeat(room));
        assert_eq!(joined.len(), mcp::MAX_ALIAS);
        assert!(mcp::is_alias(&joined));
        plugin(&directory, "demo", &servers(&"x".repeat(room)));
        let ((outcome, listed), (examined, failed)) = listed_and_examined(&directory);
        assert!(outcome.is_ok(), "{outcome:?}: {listed}");
        assert!(!failed, "{examined:?}");
        let digest = plugin_digest(&directory, &joined).short();
        let (row, below) = plugin_row(&listed, &joined);
        assert_eq!(
            row,
            [joined.as_str(), "http", "unapproved", digest.as_str()],
            "{listed}"
        );
        assert!(
            below.contains(&t!(servers_carried_by, plugin = "demo").as_str()),
            "{below:?}"
        );
        assert!(below.contains(&t!(mcp_plugin_asks)), "{below:?}");
        assert!(!listed.contains(&too_long), "{listed}");
        assert!(examined.iter().all(|line| !line.contains(&too_long)));
        let (outcome, said) = typing(&directory, &["get", &joined], "");
        assert!(outcome.is_ok(), "{outcome:?}: {said}");
        assert!(!said.contains(&too_long), "{said}");

        let directory = scratch("cli-mcp-plugin-joined-over-limit");
        let joined = plugin_servers::alias_of("demo", &"x".repeat(room + 1));
        assert_eq!(joined.len(), mcp::MAX_ALIAS + 1);
        assert!(!mcp::is_alias(&joined));
        plugin(&directory, "demo", &servers(&"x".repeat(room + 1)));
        let ((outcome, listed), (examined, failed)) = listed_and_examined(&directory);
        let (ending, said) = outcome.expect_err("an entry that cannot be used fails list");
        assert_eq!(ending, Ending::Configuration);
        assert_eq!(said, t!(mcp_list_plugin_unusable, count = 1), "{said}");
        assert!(failed, "{examined:?}");
        let row = listed
            .lines()
            .find(|line| line.trim_start().starts_with(&joined))
            .unwrap_or_else(|| panic!("no row: {listed}"));
        assert!(row.contains(&too_long), "{row}");
        assert!(!row.contains("unapproved"), "{row}");
        let (outcome, _) = typing(&directory, &["get", &joined], "");
        let (ending, said) = outcome.expect_err("get fails for an entry that cannot be used");
        assert_eq!(ending, Ending::Configuration);
        assert!(said.contains(&too_long), "{said}");
    }

    /// A plugin's server the managed layer refuses, and one whose program is a bare name no PATH
    /// names, are listed with the line `no session starts it: <reason>` under the row, in `list`,
    /// `doctor` and `get`, with the reason a session's note gives. Neither says a session starts it
    /// or asks about it, and neither makes `list` or `doctor` fail. A server the managed layer
    /// allows has no such line.
    ///
    /// Rejects a listing that leaves the line out for a server nothing starts, which reads as one a
    /// session asks about, one that gives it to a server that can start, and one that counts either
    /// state as a failure.
    #[test]
    fn a_plugins_server_no_session_here_starts_says_why_and_fails_nothing() {
        let directory = scratch("cli-mcp-plugin-withheld");
        plugin(
            &directory,
            "demo",
            r#"{"servers":{"refused":{"transport":"http","url":"https://mcp.elsewhere.example/mcp"},"bare":{"transport":"stdio","argv":["weather-mcp"]},"allowed":{"transport":"http","url":"https://mcp.corp.example/mcp"}}}"#,
        );
        let managed = directory.join("managed.json");
        std::fs::write(
            &managed,
            r#"{"mcp": {"allow": [{"host": "*.corp.example"}]}}"#,
        )
        .expect("managed.json");
        let refused = t!(
            mcp_plugin_withheld,
            reason = t!(managed_not_allowed, path = managed.display().to_string())
        )
        .to_string();
        let not_found = t!(
            mcp_plugin_withheld,
            reason = t!(servers_program_without_path, program = "weather-mcp")
        )
        .to_string();
        let lead = t!(mcp_plugin_withheld, reason = "").to_string();
        let lead = lead.trim_end();

        let ((outcome, listed), (examined, failed)) = listed_and_examined(&directory);

        assert!(outcome.is_ok(), "{outcome:?}: {listed}");
        assert!(!failed, "{examined:?}");
        let examined = examined.join("\n");
        for (alias, said) in [("demo_refused", &refused), ("demo_bare", &not_found)] {
            let (_, below) = plugin_row(&listed, alias);
            assert!(below.contains(&said.as_str()), "{alias}: {below:?}");
            assert!(!below.contains(&t!(mcp_plugin_asks)), "{alias}: {below:?}");
            assert!(
                !below.contains(&t!(mcp_plugin_starts)),
                "{alias}: {below:?}"
            );
            assert!(
                examined.lines().any(|line| line.trim() == said),
                "doctor, {alias}: {examined}"
            );
            let (outcome, got) = typing(&directory, &["get", alias], "");
            assert!(outcome.is_ok(), "{alias}: {outcome:?}: {got}");
            assert!(
                got.lines().any(|line| line.trim() == said),
                "get {alias}: {got}"
            );
        }
        let (row, below) = plugin_row(&listed, "demo_allowed");
        assert_eq!(row[1], "http", "{listed}");
        assert!(below.contains(&t!(mcp_plugin_asks)), "{below:?}");
        assert!(
            below.iter().all(|line| !line.starts_with(lead)),
            "{below:?}"
        );
    }

    /// SERVERS-14, SERVERS-27: with a person present whose input would answer yes, `list`, `get` and
    /// the MCP block of `doctor` ask no question for an unapproved plugin server: the input is left
    /// unread, neither the question nor its answer prompt is printed, and the server is still
    /// unapproved, so no approval was recorded. Nothing these commands call takes the means to ask:
    /// `held_by_plugins` and `hold_plugin_server` take no `Asker`.
    ///
    /// Rejects a listing that puts the first-use question when a person is present and reads their
    /// answer, which the test in tests/running.rs cannot catch because its standard input is no
    /// terminal.
    #[test]
    fn list_get_and_examined_ask_a_present_person_nothing_and_leave_the_server_unapproved() {
        let directory = scratch("cli-mcp-plugin-present-person");
        plugin(&directory, "demo", WEATHER);
        let digest = plugin_digest(&directory, "demo_weather");
        let question = t!(mcp_question).to_string();
        let prompt = t!(servers_answer).to_string();
        assert!(!question.is_empty() && !prompt.is_empty());
        let answers = "y\n1\nyes\n";
        let unapproved = |after: &str| {
            assert!(
                !Approvals::read(&directory).approves_plugin(&digest),
                "{after} approved the server"
            );
            assert!(
                !mcp::approvals_file(&directory).exists(),
                "{after} wrote the approvals file"
            );
        };
        let present = |args: &[&str]| {
            let home = Home {
                directory: Some(directory.clone()),
                writable: true,
            };
            let mut person = Person {
                answers: answers.as_bytes(),
                screen: Vec::new(),
                present: true,
            };
            let managed = Managed::at(&directory.join("managed.json"));
            let here = requesting(&directory, &[]);
            let cwd = here.project.clone();
            let again = || {
                Ok(Here {
                    project: here.project.clone(),
                    requested: here.requested.clone(),
                })
            };
            let outcome = run(&words(args), Ok(&cwd), &home, &managed, &again, &mut person);
            let unread = person.answers.len();
            (outcome, String::from_utf8(person.screen).unwrap(), unread)
        };

        for args in [&["list"][..], &["get", "demo_weather"]] {
            let (outcome, screen, unread) = present(args);
            assert!(outcome.is_ok(), "{args:?}: {outcome:?}: {screen}");
            assert_eq!(unread, answers.len(), "{args:?} read the person's input");
            assert!(screen.contains("demo_weather"), "{args:?}: {screen}");
            for text in [&question, &prompt] {
                assert!(
                    !screen.contains(text.as_str()),
                    "{args:?} asked {text:?}: {screen}"
                );
            }
            assert!(
                screen.lines().any(|line| {
                    line.split_whitespace().nth(2) == Some("unapproved")
                        || line.trim() == t!(mcp_unapproved_plugin)
                }),
                "{args:?} did not say the server is unapproved: {screen}"
            );
            unapproved(&args.join(" "));
        }

        let home = Home {
            directory: Some(directory.clone()),
            writable: false,
        };
        let (lines, failed) = examined(
            &home,
            &Managed::at(&directory.join("managed.json")),
            Ok(requesting(&directory, &[])),
        );
        let lines = lines.join("\n");
        assert!(!failed, "{lines}");
        assert!(lines.contains("demo_weather"), "{lines}");
        for text in [&question, &prompt] {
            assert!(!lines.contains(text.as_str()), "examined asked {text:?}");
        }
        unapproved("examined");
    }
}
