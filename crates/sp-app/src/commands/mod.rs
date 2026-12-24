//! Every command shape `sp`, the remote page and the assistants can send, as one table of typed
//! rows ([`catalog`]): its words, its parameters, what it does (for policy), the widest principal
//! it is ever open to, whether it can be undone, how it finishes, and examples.
//!
//! A command's words are matched to their row ([`resolve`]), and what is made from the table
//! starts there: whether a command only reads, whether the window is drawn again, what the log
//! shows and which words are files (`control::only_reads`, `control::redraws_after`,
//! `control::shown_args`), and who may send it ([`policy`]), which the network roles in
//! `remote/policy.rs` and the assistants' in `mcp/policy.rs` ask.
//!
//! A row may be carried out in two halves, a plan that changes nothing and that plan carried out
//! ([`perform`]): the playlist rows are ([`playlists`]), the show's live moves ([`show`]), the
//! song and library rows ([`songs`]), a song's slides changed ([`slides`]), the media ([`media`]),
//! the settings ([`settings`]), the timers ([`timers`]), messages ([`messages`]) and macros
//! ([`macros`]), the screens ([`screens`]), the Bible page's settings ([`bible`]), the props
//! ([`props`]), the stage screens' message and layouts ([`stage`]), the themes and their versions
//! ([`themes`]), the live values with their sources and outputs ([`values`]), the updater's keys
//! ([`updates`]), and Remote Control's devices and pairings ([`remote`]).

// Read by the catalog's own tests and `sp help --json` only, until the help, the parser and the
// policies are made from it; most of its fields have no reader before then.
#![allow(dead_code)]

pub mod bible;
pub mod catalog;
pub mod codes;
pub mod ids;
pub mod macros;
pub mod media;
pub mod messages;
pub mod object_rows;
pub mod objects;
pub mod perform;
pub mod playlists;
pub mod policy;
pub mod props;
pub mod remote;
pub mod render;
pub mod resolve;
pub mod screens;
pub mod settings;
pub mod show;
pub mod slides;
pub mod songs;
pub mod songs_made;
pub mod stage;
pub mod structured;
pub mod themes;
pub mod timers;
pub mod updates;
pub mod values;
#[cfg(test)]
mod window_map;
