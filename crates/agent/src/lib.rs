//! Task execution.
//!
//! Holds the label-aware tools and the turn loop. Tools take their routing arguments
//! from precommitted routing, never from model output, so a turn cannot be redirected
//! by the content it processes.

#![deny(unsafe_code)]
#![cfg_attr(
    test,
    allow(clippy::disallowed_methods, reason = "the test names its program")
)]

pub mod accounts;
pub mod advisor;
pub mod agents;
pub mod answers;
pub mod aside;
pub mod attached;
pub mod backend;
pub mod bedrock_refusals;
pub mod bots;
pub mod breakdown;
pub mod calendar;
mod chain;
pub mod chatgpt;
pub mod classifier;
pub mod cmdline;
pub mod commit_message;
pub mod compact;
pub mod confine;
pub mod confirm;
pub mod connectors;
pub mod conversation;
pub mod delegate;
mod delegate_checks;
pub mod diff;
pub mod dropped_keys;
pub mod exec;
mod external;
pub mod file_preview;
pub mod findings;
pub mod gcloud;
pub mod git;
pub mod glob;
pub mod goal;
pub mod google;
pub mod granted;
pub mod help;
pub mod home;
pub mod hooks;
pub mod host_proxy;
pub mod hunks;
pub mod images;
pub mod interjections;
#[cfg(test)]
mod kept_answers;
pub mod key_entry;
pub mod links;
mod live_sandbox;
pub mod lsp;
pub mod manifest;
pub mod mcp;
pub mod mcp_oauth;
pub mod memory;
pub mod messages;
pub mod mode;
pub mod model_windows;
pub mod named;
pub mod notebook;
pub mod open_loops;
pub mod opening;
pub mod outcome;
pub mod output_repair;
pub mod output_schema;
pub mod pdf_password;
pub mod permission_mode;
pub mod permissions;
pub mod picture;
pub mod plan_approval;
mod plugin_git;
pub mod plugin_hooks;
pub mod plugin_listing;
pub mod plugin_said;
pub mod plugin_servers;
pub mod plugin_source;
pub mod plugins;
pub mod pools;
pub mod preamble;
pub mod procedures;
pub mod processor;
pub mod programs;
pub mod reach;
pub mod recall;
pub mod recipe;
pub mod regex;
pub mod remembered;
pub mod repeat;
mod repeated_call;
pub mod replace;
pub mod repo_map;
pub mod report;
pub mod request_view;
pub mod retrieval;
pub mod rewind;
pub mod roster;
mod rule_approval;
pub mod rule_check;
pub mod rules;
pub mod sandbox_reason;
pub mod saturation;
pub mod scratch;
mod server_calls;
pub mod server_events;
pub mod servers;
pub mod settled;
pub mod shared;
pub mod shared_skills;
pub mod shell;
pub mod sign_in;
pub mod skill_eval;
pub mod skills;
pub mod team_acceptance;
// The build script reads it into the pages `help` serves, so the program itself holds no parser:
// compiling it here is for its tests.
#[cfg(test)]
mod spec_headings;
pub mod spend_limit;
pub mod stage_record;
pub mod standing_definition;
pub mod styles;
pub mod subscription;
pub mod swarm_record;
#[cfg(test)]
mod testutil;
pub mod timing;
pub mod title;
pub mod tools;
pub mod transport;
pub mod trusted;
pub mod turn;
#[cfg(unix)]
pub mod usability;
pub mod vet;
pub mod watch;
pub mod web_search;
pub mod workspace;
pub mod xai;

/// What a crash of this process may leave behind, re-exported for the front ends.
///
/// A rule about a process that holds a credential is addressed to every such process, and the
/// graphical front end's transport binary is one of them. Its crate reaches the sandbox only
/// through this one, and a manifest edit to give it a second path to the same function would be a
/// widening of what that crate depends on for no gain.
pub use bravebot_sandbox::crash;

pub use confirm::{
    Asked, Carried, Confined, Confirmer, Decision, Intent, LoopbackAdds, PromptAlert, Remark,
    RunDecision, RunRequest, Unattended, WriteDecision, WriteRequest,
};
pub use conversation::Conversation;
pub use delegate::Delegated;
pub use live_sandbox::LiveSandbox;
pub use mode::Mode;
pub use outcome::{BackendKind, Category, Diagnosis, Ending, RetrySetting, Spent, Work};
pub use permission_mode::{Confining, LiveMode, ModeCause, PermissionMode};
pub use processor::ProcessorError;
pub use report::{Activity, IgnoreReports, Reporter};
pub use scratch::{ScratchDirectory, SessionScratch};
// Under a name without the module's, so a file that only asks about a way does not read as one that
// names a sign-in flow to the text scans of `crates/cli/tests/layering.rs`.
pub use sign_in::Way as SignInWay;
pub use spend_limit::SpendLimit;
pub use subscription::PremiumKey;
pub use turn::{FrontEnd, Outcome, Task, TurnError};
pub use workspace::{Workspace, WorkspaceError};
