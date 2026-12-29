//! The file walk the graphical front end runs as a program and the terminal calls in process.
//!
//! [`replace_memory`] is the one place a memory save is refused for its size, a null, or a file
//! that is no longer the text the person started from.
#![deny(unsafe_code)]
// `deny` rather than `forbid` for the Windows calls, each of which names itself in `windows.rs`.
// A crate-level `forbid` cannot be lowered by those `allow`s.
#![cfg_attr(not(windows), forbid(unsafe_code))]
#![cfg_attr(
    not(feature = "binary"),
    allow(
        dead_code,
        reason = "the library compiles the binary's request loop and does not run it"
    )
)]
// The library target compiles this file with the default features off, so the binary's request
// loop is unused there. `--all-features` compiles that loop into the library as well.
#![cfg_attr(
    feature = "binary",
    allow(
        dead_code,
        reason = "the library target includes the binary and does not call its request loop"
    )
)]

#[path = "main.rs"]
mod files;

pub(crate) use files::invalid;
pub use files::{TEXT_MAX, read_text, replace_memory};
