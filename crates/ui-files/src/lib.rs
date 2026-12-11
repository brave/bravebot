//! The file walk the graphical front end runs as a program and the terminal calls in process.
//!
//! [`replace_memory`] is the one place a memory save is refused for its size, a null, or a file
//! that is no longer the text the person started from.

#![cfg_attr(
    not(feature = "binary"),
    allow(
        dead_code,
        reason = "the library compiles the binary's request loop and does not run it"
    )
)]

#[path = "main.rs"]
mod files;

pub(crate) use files::invalid;
pub use files::{TEXT_MAX, read_text, replace_memory};
