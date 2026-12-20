//! Every command shape `sp`, the remote page and the assistants can send, as one table of typed
//! rows ([`catalog`]): its words, its parameters, what it does (for policy), the widest principal
//! it is ever open to, whether it can be undone, how it finishes, and examples.
//!
//! A command's words are matched to their row ([`resolve`]), and what is made from the table
//! starts there: whether a command only reads, whether the window is drawn again, what the log
//! shows and which words are files (`control::only_reads`, `control::redraws_after`,
//! `control::shown_args`). The network roles in `remote/policy.rs` and the assistants' shapes in
//! `mcp/policy.rs` are still kept by hand; the table's tests compare each with it and name every
//! disagreement in `catalog::KNOWN_DRIFT`.

// Read by the catalog's own tests and `sp help --json` only, until the help, the parser and the
// policies are made from it; most of its fields have no reader before then.
#![allow(dead_code)]

pub mod catalog;
pub mod codes;
pub mod render;
pub mod resolve;
#[cfg(test)]
mod window_map;
