//! The Agent Client Protocol on stdin and stdout, for an editor that hosts a session.
//!
//! The whole of the transport, as `bravebot-rpc` is for the desktop window: it reads a line, hands
//! it to [`bravebot_ui_bridge::acp::Acp`] and writes what comes back. What each message means is
//! decided in the library, and the loop is [`bravebot_ui_bridge::acp_loop::serve`], which
//! `bravebot acp` runs as well. An editor starts this program and speaks newline-delimited
//! JSON-RPC to it.
//!
//! **This file and `bravebot-rpc` are the only ones in the crate allowed to touch stdout or end
//! the process.** Elsewhere a stray `println!` would interleave with the protocol and no editor
//! could stop it.

#![forbid(unsafe_code)]

use bravebot_ui_bridge::arguments::{Launch, launch};

fn main() {
    // First of all, before anything else runs: the descriptors this process speaks over exist
    // from the moment it starts, and they are the channel to the editor. Another process of the
    // same user must not be able to copy them out of it. See RPCVIEW-8. The protection starts
    // here, so a process already positioned to act before this runs is outside what it claims.
    if let Some(notice) = bravebot_sandbox::inspection::refuse_same_user_inspection().notice() {
        eprintln!("bravebot-acp: {notice}");
    }
    // And for the reason the terminal entry point does it early: a credential is in this process's
    // memory from the first turn, and a crash after this writes no image of it. See CRED-23.
    let _ = bravebot_agent::crash::disable_core_dumps();
    // A descriptor whoever started this process left open would reach every hook and tool it
    // starts, so each one other than standard input, output and error is marked close-on-exec
    // before any thread exists. See RPCVIEW-8.
    if let Err(error) = bravebot_sandbox::process::withhold_inherited_descriptors() {
        eprintln!(
            "bravebot-acp: the descriptors this process was started with could not be kept from the programs it starts: {error}"
        );
    }

    // The directories an earlier process let a stage write are left out of the search for the
    // programs this one starts, and each directory a session here opens is added to that record
    // for the next. Before a program is looked up. See SANDBOX-30.
    bravebot_agent::stage_record::load();
    // Also the directory this process runs in and the checkout holding it, since the sign-in check
    // starts `aws` and `gcloud` before any session has named a directory (ACP-27). Before the record
    // is followed, so this is held in memory and not appended, as `bravebot acp` holds it.
    if let Ok(cwd) = std::env::current_dir() {
        bravebot_sandbox::programs::keep_out_with_checkout(&cwd);
    }
    bravebot_agent::stage_record::follow();

    // Not a security decision. The only argument is `--settings <path>`, which names a settings
    // file for a developer driving this by hand, and what that file may grant is decided by the
    // policy layer rather than here. Nothing is authorised by an argument.
    // nosemgrep: rust.lang.security.args.args
    let args = std::env::args().skip(1);
    // This program configures no diagnostic log, so `launch` refuses `--log-level` and never
    // answers with a level.
    let settings = match launch("bravebot-acp", "speak ACP on stdin/stdout", false, args) {
        Launch::Serve { settings, .. } => settings,
        Launch::Version(line) => {
            println!("{line}");
            return;
        }
        Launch::Refused(lines) => {
            for line in lines {
                eprintln!("{line}");
            }
            std::process::exit(2);
        }
    };

    // As soon as this process knows it is serving, so a panic in anything that follows is covered.
    // A build with nowhere to send reports, or a person who switched them off, gets nothing from
    // this call (CRASH-3, CRASH-4). The directory is the one `home::writable` names, which is none
    // under incognito mode, so nothing would start if this process ever engaged it.
    bravebot_backtrace::start(bravebot_backtrace::Process::Acp);

    // Before a session is assembled, so every turn this process runs reads one answer. See
    // SANDBOX-20, SANDBOX-25 and SANDBOX-24.
    let process = bravebot_ui_bridge::settings::layers(
        std::env::current_dir().ok().as_deref(),
        settings.as_deref(),
    );
    bravebot_ui_bridge::settings::settle_for_process(&process);
    bravebot_ui_bridge::settings::start_the_sweep_for_process(&process);
    // No `bravebot_ui_bridge::usage_ping::start` call and no `take_usage_ping_notice` belong here,
    // unlike `bravebot acp`. An editor starts this program and nobody reads its standard error, so
    // taking the notice would record it as shown in the marker every front end shares, and the
    // desktop window would never say it. With no notice shown, no ping may be sent. See PING-6 and
    // PING-7.

    // EOF on stdin ends the loop with every session closed, which refuses anything waiting on an
    // answer from an editor that has gone away and fires `session-ended`.
    let finished = bravebot_ui_bridge::acp_loop::serve(
        std::io::BufReader::new(std::io::stdin()),
        std::io::stdout(),
        settings,
        // This program has no `--login` of its own to run `auth login` from, so it offers no
        // authentication method (ACP-15). `bravebot acp` offers them.
        &[],
        || eprintln!("bravebot-acp: unreadable line"),
    );
    if !finished {
        eprintln!("bravebot-acp: some sessions were still working when the process stopped");
    }
}
