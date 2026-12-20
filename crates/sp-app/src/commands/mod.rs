//! Every command shape `sp`, the remote page and the assistants can send, as one table of typed
//! rows ([`catalog`]): its words, its parameters, what it does (for policy), the widest principal
//! it is ever open to, whether it can be undone, how it finishes, and examples.
//!
//! The table is data only for now. The hand-kept lists it will replace (`control::only_reads`,
//! `control::redraws_after`, `control::shown_args`, the network roles in `remote/policy.rs` and
//! the assistants' shapes in `mcp/policy.rs`) still decide; the table's tests compare each with
//! it and name every disagreement in `catalog::KNOWN_DRIFT`, which shrinks as each is fixed.

// Read by the catalog's own tests and `sp help --json` only, until the help, the parser and the
// policies are made from it; most of its fields have no reader before then.
#![allow(dead_code)]

pub mod catalog;
pub mod codes;
pub mod ids;
pub mod objects;
pub mod render;
#[cfg(test)]
mod window_map;
