//! Information-flow kernel.
//!
//! This crate performs no I/O. It defines the label lattice, quarantined storage,
//! capabilities, and the policy gates every consequential action passes through.
//! Nothing here prints: diagnostics leave through typed events so the audit trail
//! stays machine-readable.
//!
//! # Credit
//!
//! Ali Shahin Shamsabadi and Brian R. Bondy developed the idea this crate implements: the
//! `L = I × C` lattice, write-once quarantine, and the routing/content asymmetry that
//! makes injected text unable to redirect an action. Ali built the first prototype of it
//! in SafeHouse; this applies the same idea to a general-purpose agent.

#![forbid(unsafe_code)]
// A Verus contract on a loop is an attribute on an expression, which rustc takes only behind this
// feature. Verus's toolchain has it, and only Verus sets `verus_keep_ghost`.
#![cfg_attr(verus_keep_ghost, feature(proc_macro_hygiene))]

// Verus reads this crate as it is (docs/development/verification.md). A contract is a
// `verus_spec` attribute behind `cfg_attr(verus_keep_ghost, ...)`, which only Verus sets, so a
// build without Verus compiles none of it.
#[cfg(verus_keep_ghost)]
#[allow(
    unused_imports,
    reason = "Verus requires its prelude in the crate root"
)]
use vstd::prelude::*;

pub mod ambient;
pub mod apply;
pub mod ask;
mod block_rules;
pub mod board;
pub mod cancel;
mod canonical;
pub mod capability;
#[path = "../../sandbox-rules/src/carried_ipv4.rs"]
mod carried_ipv4;
pub mod colour_codes;
pub mod command;
mod compare;
pub mod counts;
pub mod credentials;
pub mod delegate;
pub mod device;
pub mod event;
pub mod excerpt;
pub mod fence;
pub mod file_authority;
pub mod incognito;
pub mod invisible;
pub mod label;
pub mod manifest;
pub mod mcp_class;
pub mod message;
pub mod paging;
pub mod permissions;
pub mod policy;
pub mod private_values;
pub mod processor;
pub mod programs;
pub mod protected;
mod punycode;
pub mod pure;
pub mod reference;
pub mod remembered;
pub mod safe;
pub mod scope;
pub mod selector;
#[path = "../../ui-files/src/short_name.rs"]
mod short_name;
pub mod slash_word;
pub mod slot;
#[cfg(verus_keep_ghost)]
mod spec;
pub mod spelling;
pub mod swarm_record;
pub mod todo;
pub mod tool_set;
pub mod trust;
pub mod url;
pub mod value;
pub mod vetting;
pub mod work;

pub use ask::{Answer, Choice, Prompt, Question};
pub use cancel::Cancel;
pub use capability::{Capability, CapabilitySet, ConnectorName, ServerAlias};
pub use command::{Pipeline, Stage};
pub use compare::same_variable;
pub use counts::saturating_token_sum;
pub use delegate::{DelegateSpec, Kind as DelegateKind};
pub use event::{Event, NullSink, Principle, RecordingSink, Role, Sink};
pub use label::{Confidentiality, Integrity, Label, taint_all};
pub use manifest::{Draft, DraftStep, Manifest, ManifestError, Step as ManifestStep, Tier};
pub use permissions::{Permissions, Ruling as PermissionRuling, Subject as PermissionSubject};
pub use policy::{
    Declassification, Denial, PathObserved, PathsObserved, PlanLabelled, Policy, ReleasePlan,
    Routing,
};
pub use processor::{EventQuestion, ProcessorSpec};
pub use programs::TrustedPrograms;
pub use pure::Filter;
pub use reference::{Presentation, Reference};
pub use remembered::{Remembered, RememberedLine};
pub use slot::{Fill, HandedSlot, Measured, SlotError, SlotId, SlotStore, SlotWriter};
pub use todo::{Item as TodoItem, List as TodoList, Status as TodoStatus};
pub use trust::{CaseFolding, TrustStore};
pub use value::Labelled;
