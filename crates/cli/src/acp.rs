//! `bravebot acp`: the Agent Client Protocol on stdin and stdout, for an editor that hosts a session
//! (ACP-1, CLI-39).
//!
//! The loop is the one `bravebot-acp` runs, [`bravebot_ui_bridge::acp_loop::serve`], so what each
//! message means is decided in one place. What is left here is what a command of this binary does
//! before it: the process-wide answers were settled by the entry point, the usage-ping notice is
//! written to stderr when it is due, the retention sweep is started, the usage ping is sent as `cli`,
//! and the settings file the command line named is handed to the sessions the editor opens.
//!
//! `bravebot-acp` skips the notice and the ping on purpose (PING-6, PING-7). Nobody reads its
//! stderr, so taking the notice there would keep the desktop window from saying it.

use bravebot_agent::sign_in::Way;
use std::io::BufReader;
use std::process::ExitCode;

/// `bravebot acp`: serve the editor until its input ends, or with `--login <way>` run that way's
/// `bravebot auth login <way>` and end with its status (ACP-15).
///
/// The second form is the one an editor starts from the `args` of an authentication method it was
/// offered: it appends them to the command it started the agent with. It reads nothing from the
/// editor and writes nothing a protocol message could be mistaken for, because `auth login` talks
/// to the person's terminal and not to the editor.
///
/// `None` is a command line this does not take: the command takes no words besides that flag and
/// the name of a way after it, since the settings file was taken out of the arguments before
/// dispatch, and a word left over is a flag this command does not read. It is refused before
/// anything is read from the editor, because stdout is the protocol from the first byte.
pub(crate) fn command(args: &[String]) -> Option<ExitCode> {
    match args {
        [] => {}
        [flag, way] if flag == bravebot_agent::sign_in::LOGIN_FLAG => {
            let way = Way::named(way)?;
            return Some(crate::auth::login_by(way));
        }
        _ => return None,
    }
    crate::say_usage_ping_notice();
    let settings = bravebot_config::named_settings_file().map(std::path::Path::to_path_buf);
    // The same layers `bravebot-acp` reads: this directory's project files, the person's and the
    // named one. The answers every turn reads were settled before dispatch.
    let layers = bravebot_ui_bridge::settings::layers(
        std::env::current_dir().ok().as_deref(),
        settings.as_deref(),
    );
    bravebot_ui_bridge::settings::start_the_sweep_for_process(&layers);
    // The editor picks each session's model later, so the ping names the configured default. A
    // configuration that does not load sends nothing, as it opens no session either.
    if let Ok(config) =
        bravebot_config::Config::from_env_and_settings(&layers, &bravebot_config::Managed::load())
    {
        crate::usage_ping(&config, None);
    }

    // The editor opens sessions through the loop below, each of which records the directories its
    // stages may write. The record was read before dispatch, as for every command (SANDBOX-30).
    bravebot_agent::stage_record::follow();
    let finished = bravebot_ui_bridge::acp_loop::serve(
        BufReader::new(std::io::stdin()),
        std::io::stdout(),
        settings,
        // This command runs `auth login` for every way, through `--login` above.
        &Way::ALL,
        || eprintln!("{}", bravebot_i18n::t!(cli_acp_unreadable_line)),
    );
    if !finished {
        eprintln!("{}", bravebot_i18n::t!(cli_acp_sessions_still_working));
    }
    Some(ExitCode::SUCCESS)
}
