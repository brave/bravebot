//! What a session leaves on disk: the record, the state directory, and the audit trail.
//!
//! None of this is presentation. A record is read back by whatever is resuming it, and a front end
//! is not needed to read one — so this crate draws nothing and links no terminal library. The
//! record holds what the planner could have held, which is why the types here are its own rather
//! than an interface's: a struct on disk outlives the shape of a struct in memory.

#![forbid(unsafe_code)]
#![cfg_attr(
    test,
    allow(clippy::disallowed_methods, reason = "the test names its program")
)]

#[cfg(test)]
mod testutil;

#[cfg(test)]
#[path = "../test-support/profile.rs"]
mod test_profile;

pub mod audit;
pub mod compare;
pub mod excerpt;
pub mod idempotency;
pub mod import;
pub mod indexer;
pub mod jobs;
pub mod listing;
pub mod recorded;
pub mod retention;
pub mod retrieve;
pub mod retriever;
pub mod rewind;
pub mod search;
pub mod sessions;
pub mod stats;
pub mod store;
pub mod vectors;
