//! Settings › AI assistants (MCP): how much an assistant may do, over the two switches the app
//! checks every request from an assistant against (`policy`), and Full control over them, which
//! is chosen here and nowhere else; and a tile for each company that
//! adds SoftPresenter to its apps found on this computer with one click (`connect`), or copies a
//! message to paste into the assistant: how to connect, with this computer's path to `sp` filled
//! in, and how to use SoftPresenter.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use egui::{Rect, Sense, pos2, vec2};

use std::time::Instant;

use super::Switches;
use super::connect::{self, App, Company, Done, Place, Stands};
use super::grant::{Holder, Refusal, Token, Who};
use crate::cli_install::Tone;
use crate::home::settings::parts::{self, Pick, Picture};
use crate::i18n::{t, tf};
use crate::logos::{self, Logo, Mark};
use crate::quick_help::Hint;

/// The card's state: the switches (kept in `ai-assistants.json`), the assistants' tiles, and
/// what was said last.
#[derive(Debug, Default)]
pub struct View {
    pub switches: Switches,
    /// What the last click said (Copy setup, Add or Remove, or a switch that couldn't be
    /// saved): its tone, and the words.
    said: Option<(Tone, String)>,
    /// The company whose tile's Copy setup has just copied its message (its key says Copied
    /// until the page comes into view again or another key is pressed).
    copied: Option<Company>,
    /// The company whose message What gets copied shows (Claude's until one is copied).
    shown: Option<Company>,
    /// Open What gets copied when next drawn (once, after a copy).
    reveal_copied: bool,
    /// The program an assistant starts, found again each time the card comes into view.
    program: Option<PathBuf>,
    /// The pass the card was last drawn in, to know when it has just come into view.
    drawn: Option<u64>,
    /// Scroll the page to its top when next drawn.
    pub reveal: bool,
    /// The part of the page to open and bring into view when next drawn (a capture run's,
    /// `SOFTPRESENTER_CAPTURE_PREFERENCES=mcp-tiles`, `mcp-apps` or `mcp-copied`).
    pub show_part: Option<Part>,
    /// One tile for each company (Claude, ChatGPT, Gemini, Grok), then one for each other app
    /// (under More).
    tiles: Vec<Tile>,
    /// Full control: whether it is the choice now (`grant::Grants::offered`). Private to this
    /// file, so the one way to choose it is the key the question draws
    /// ([`View::give_full_control`]): no command, page or assistant reaches it. The choice is kept
    /// in `ai-assistants.json` for the next start, and taken out of it by Revoke, Stop assistants
    /// and another level; at a start that finds it there it is said in the notices
    /// ([`View::load`]), so it is never on unnoticed. The sessions it is given to are never kept.
    grants: super::grant::Grants,
    /// Hold: every assistant's commands that change what is up refused (`sp agents hold on|off`), in
    /// memory only.
    hold: super::grant::Hold,
    /// Live lock: each assistant's command that changes what is up waits on a yes in the window
    /// (`sp agents live-lock on|off`), in memory only.
    live_lock: bool,
    /// The questions asked in the window for assistants' commands (`super::confirm`), in memory
    /// only.
    asks: super::confirm::Asks,
    /// The sessions the window has been told hold Full control, by id, since it was chosen.
    told_sessions: Vec<String>,
    /// The question that chooses Full control is open, in the card.
    asking: bool,
    /// The words of the notices that say an assistant has full control, raised since it was
    /// chosen; and those to take out of the window's list now that it is over
    /// ([`View::take_withdrawn`]).
    full_notices: Vec<String>,
    withdrawn: Vec<String>,
    /// The assistants heard from since the app started, by the names they gave.
    heard: Vec<Heard>,
    /// What the card says of Full control last taken back.
    level_said: Option<(Tone, String)>,
    /// The notice that Full control is on as SoftPresenter starts, kept from before it last
    /// closed (a warning), or that it was chosen on another computer and is off here: raised in
    /// the window once ([`View::take_start_notice`]).
    start_notice: Option<(crate::notices::Kind, String)>,
    /// A capture run's made-up look of the card. It changes what is drawn and nothing else:
    /// [`View::full_control`], which the policy asks, never reads it.
    staged: Option<Staged>,
}

/// An assistant that has connected since the app started.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Heard {
    /// The name it gave, cleaned; empty for one that gave none.
    name: String,
    /// The notice that it has full control has been raised for it.
    told_full: bool,
}

/// The words of the notice a capture run's made-up picture shows (`Staged::Full`).
pub fn staged_notice() -> String {
    tf(
        "mcp.notice.full",
        "{name} is connected as an AI assistant with full control of SoftPresenter. To end it, press Stop assistants.",
        &[("name", "\u{201c}Claude Code\u{201d}")],
    )
}

/// The most assistants kept by name; more connect without being listed.
const MOST_HEARD: usize = 16;

/// The most sessions remembered as named in the window under Full control.
const MOST_TOLD: usize = 64;

/// A look of the card a capture run draws, for a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Staged {
    /// The question that chooses Full control, open.
    Ask,
    /// Full control on, with an assistant connected.
    Full,
    /// Just after Revoke.
    Revoked,
}

/// A notice for the window: an assistant connected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connected {
    /// It has full control: a warning the remote pages and assistants can't clear.
    pub full: bool,
    pub words: String,
}

/// A part of the page a capture run brings into view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The assistants' tiles (Connect one).
    Tiles,
    /// Other apps, opened.
    OtherApps,
    /// What gets copied, opened.
    WhatIsCopied,
}

/// A tile: a company's apps, or one other app.
#[derive(Debug)]
struct Tile {
    company: Option<Company>,
    /// The apps it covers that are made for this system.
    apps: Vec<App>,
    /// Those found on this computer, each with where SoftPresenter stands once looked at.
    found: Vec<(App, Place, Option<Stands>)>,
    /// What the last click did, in place of where it stands.
    said: Option<(Tone, String)>,
    /// A look or a click under way, on a thread of its own (never the window's: an app's own
    /// command can take a moment): what it will find.
    job: Option<Receiver<Answer>>,
}

/// What a tile's thread found.
#[derive(Debug)]
enum Answer {
    /// Where SoftPresenter stands in each app found, when the card came into view.
    Stands(Vec<Stands>),
    /// What a click did to each app, and where it stands in each after it.
    Clicked(Vec<(App, Result<Done, String>)>, Vec<Stands>),
}

/// A click on one of a tile's keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Click {
    Add,
    Replace,
    Remove,
    /// Copy setup: the message to paste into the assistant.
    Copy,
    /// Get Claude Code ↗: its page, in the browser.
    Get,
}

impl View {
    /// The switches as last saved, both off when nothing was, and Full control when it was the
    /// choice as SoftPresenter last closed on this computer (with its notice).
    pub fn load() -> View {
        let mut view = View { switches: Switches::load(), ..View::default() };
        // A test never reads this computer's file.
        let kept = if cfg!(test) { None } else { super::full_control_kept() };
        // Full control chosen before SoftPresenter last closed, on this computer, and not taken
        // back: on again, and said so in the notices, as a warning no page or assistant can clear
        // (never on unnoticed).
        if kept == Some(super::KeptHere::On) {
            view.grants.set_offered(true);
            let words = t(
                "mcp.notice.full_kept",
                "Full control for AI assistants is on, as it was when SoftPresenter last closed: every assistant connected to this computer can run and change almost everything without asking. To end it, press Stop assistants, or Revoke in Settings \u{203a} AI assistants.",
            )
            .to_owned();
            view.full_notices.push(words.clone());
            view.start_notice = Some((crate::notices::Kind::Warning, words));
            crate::applog::event("mcp", "Full control is on, kept from before SoftPresenter last closed");
        }
        // Chosen on another computer (the data folder synced or copied here), or on one that
        // can't be told apart: off here, and said so. The file is left as it is, so the computer
        // it was chosen on still has it at its next start (a level chosen here ends it there too).
        if kept == Some(super::KeptHere::Elsewhere) {
            let words = t(
                "mcp.notice.full_elsewhere",
                "Full control for AI assistants was chosen on another computer, or SoftPresenter couldn\u{2019}t tell this one apart, so it is off here. To have it on this computer, choose Full control in Settings \u{203a} AI assistants.",
            )
            .to_owned();
            view.start_notice = Some((crate::notices::Kind::Info, words));
            crate::applog::event("mcp", "Full control kept from another computer, or this one not told apart: off");
        }
        #[cfg(debug_assertions)]
        let view = view.answered_for_a_test_copy();
        view
    }

    /// The notice about Full control kept from before, once, as SoftPresenter starts: to raise in
    /// the window as one no page or assistant can clear.
    pub fn take_start_notice(&mut self) -> Option<(crate::notices::Kind, String)> {
        self.start_notice.take()
    }

    /// The question that chooses Full control, answered Give full control as the copy starts, in
    /// a test copy with `SOFTPRESENTER_FULL_CONTROL_TEST` set, for the agent contract's tests of
    /// what a session under Full control may do (a test has no pointer to click with). Compiled
    /// only into a build with debug assertions (what `cargo test` builds; never a release, a
    /// development build or a pre-release), and asked only in a test copy (`testing_aids::set`
    /// asks for `SOFTPRESENTER_DATA` first). Everywhere else the question's key, clicked, is the
    /// one way.
    #[cfg(debug_assertions)]
    fn answered_for_a_test_copy(mut self) -> View {
        if crate::testing_aids::set("SOFTPRESENTER_FULL_CONTROL_TEST") {
            crate::applog::event("mcp", "Testing aid: Full control chosen as the test copy started");
            self.give_full_control();
        }
        self
    }

    /// Whether Full control is the choice now: what the policy asks before every request from an
    /// assistant. Only [`View::give_full_control`] makes it true, and the choice it kept, read
    /// again as SoftPresenter starts ([`View::load`]).
    pub fn full_control(&self) -> bool {
        self.grants.offered()
    }

    /// Whether the window draws Full control as on: when it is, or in a capture run's made-up
    /// picture of it.
    pub fn shows_full(&self) -> bool {
        self.full_control() || self.staged == Some(Staged::Full)
    }

    /// Chooses Full control. Called from one place: the click on the question's own key.
    fn give_full_control(&mut self) {
        self.grants.set_offered(true);
        self.asking = false;
        self.level_said = None;
        // Kept for the next start, where the notices say it is still on.
        if let Err(problem) = super::keep_full_control(self.switches, true) {
            let words = tf("mcp.save_failed", "Could not save the setting: {error}", &[("error", &problem)]);
            self.said = Some((Tone::Trouble, words));
        }
        // Every session made before ends (`Grants::set_offered`): each `sp mcp` connected says
        // hello again with its next request, holds it from then, and is named as it does.
        for heard in &mut self.heard {
            heard.told_full = false;
        }
        self.told_sessions.clear();
        crate::applog::event("mcp", "Full control chosen in the window");
    }

    /// Revoke, and the top bar's Stop assistants: Full control ends for every assistant at once,
    /// and the choice goes back to the one made before it. Whether it was on.
    pub fn stop(&mut self) -> bool {
        let was = self.grants.offered();
        self.grants.revoke_all();
        self.grants.set_offered(false);
        // Taken out of the file too: the choice is the one made before it, at the next start as
        // now.
        if was && let Err(problem) = super::keep_full_control(self.switches, false) {
            crate::applog::event("mcp", &format!("Full control ended, but the file still says it: {problem}"));
            let words = tf("mcp.save_failed", "Could not save the setting: {error}", &[("error", &problem)]);
            self.said = Some((Tone::Trouble, words));
        }
        self.start_notice = None;
        self.told_sessions.clear();
        self.asking = false;
        // Every question an assistant asked in the window ends, with its notice.
        self.asks.end_all();
        // The notices that said who had it are taken out: they are no longer so.
        self.withdrawn.append(&mut self.full_notices);
        if was {
            crate::applog::event("mcp", "Full control taken back in the window");
            self.level_said = Some((
                Tone::Good,
                t("mcp.full.revoked", "Full control was taken back. No AI assistant has it now.").to_owned(),
            ));
        }
        was
    }

    /// An assistant said hello (`name`), or sent a request while Full control is the choice
    /// (`None`): the notice to raise in the window, if this is news. A name is words from another
    /// program: cleaned, cut short, and only ever quoted inside the app's own sentence.
    pub fn heard_from(&mut self, name: Option<&str>) -> Option<Connected> {
        let full = self.full_control();
        let name = name.map(super::shown_tool).filter(|name| name != "(unnamed)").map(|name| name.trim().to_owned());
        let quoted = |name: &str| format!("\u{201c}{name}\u{201d}");
        match name {
            Some(name) => {
                let at = match self.heard.iter().position(|heard| heard.name == name) {
                    Some(at) if !full || self.heard[at].told_full => return None,
                    Some(at) => at,
                    None if self.heard.len() >= MOST_HEARD => return None,
                    None => {
                        self.heard.push(Heard { name: name.clone(), told_full: false });
                        self.heard.len() - 1
                    }
                };
                self.heard[at].told_full = full;
                let name = quoted(&name);
                let words = if full {
                    tf(
                        "mcp.notice.full",
                        "{name} is connected as an AI assistant with full control of SoftPresenter. To end it, press Stop assistants.",
                        &[("name", &name)],
                    )
                } else {
                    tf(
                        "mcp.notice.connected",
                        "{name} connected to SoftPresenter as an AI assistant.",
                        &[("name", &name)],
                    )
                };
                if full {
                    self.full_notices.push(words.clone());
                }
                Some(Connected { full, words })
            }
            // A request under Full control from an assistant nobody has been told about.
            None if full && !self.heard.iter().any(|heard| heard.told_full) => {
                let names: Vec<String> =
                    self.heard.iter().filter(|heard| !heard.name.is_empty()).map(|heard| quoted(&heard.name)).collect();
                if self.heard.is_empty() {
                    self.heard.push(Heard { name: String::new(), told_full: true });
                }
                for heard in &mut self.heard {
                    heard.told_full = true;
                }
                let words = if names.is_empty() {
                    t(
                        "mcp.notice.full.unnamed",
                        "An AI assistant has full control of SoftPresenter. To end it, press Stop assistants.",
                    )
                    .to_owned()
                } else {
                    let names: Vec<&str> = names.iter().map(String::as_str).collect();
                    tf(
                        "mcp.notice.full",
                        "{name} is connected as an AI assistant with full control of SoftPresenter. To end it, press Stop assistants.",
                        &[("name", &connect::and_list(&names))],
                    )
                };
                self.full_notices.push(words.clone());
                Some(Connected { full: true, words })
            }
            None => None,
        }
    }

    /// A new session, for an `sp mcp` that said hello while assistants are let in (the caller
    /// asks the switches): its token, for that process alone, and who it is.
    pub fn hello(&mut self, name: &str, now: Instant) -> Result<(Token, Who), Refusal> {
        self.grants.grant_session(name, super::grant::LONGEST_GRANT, now)
    }

    /// A session's own goodbye, as its `sp mcp` ends: its token is good no more, and the questions
    /// it asked in the window end with it.
    pub fn goodbye(&mut self, who: &Who) {
        self.grants.revoke(&who.id);
        self.asks.end_session(&who.id);
    }

    /// The session a request's token names, at any level: who sent it. Never what the request
    /// says of itself.
    pub fn session(&mut self, token: Option<&str>, now: Instant) -> Option<Who> {
        self.grants.session(token, now)
    }

    /// Whether a request from a session may go on under Full control, right before it is carried
    /// out: the grant, the never-list, then Hold and the session's rate for a change to the
    /// screens (`live`); `count` false for a check, which takes nothing from the rate.
    pub fn admit(
        &mut self,
        token: &str,
        args: &[String],
        live: bool,
        count: bool,
        now: Instant,
    ) -> Result<Who, Refusal> {
        self.grants.admit(super::grant::Caller::Session(token), args, live, count, &self.hold, now)
    }

    /// Hold's refusal of a command that changes what is up (`App::changes_whats_up`), while Hold is on: for an assistant at every
    /// level.
    pub fn hold_refusal(&self) -> Option<Refusal> {
        self.hold.refusal()
    }

    /// Turns Hold on or off (`sp agents hold on|off`, at the computer). Whether it changed.
    pub fn set_hold(&mut self, on: bool, now: Instant) -> bool {
        let was = self.hold.since().is_some();
        if on {
            self.hold.hold(now);
        } else {
            self.hold.release();
        }
        if was != on {
            crate::applog::event("mcp", if on { "Agents put on hold" } else { "Agents' hold released" });
        }
        was != on
    }

    /// Whether Hold is on, and since when.
    pub fn held_since(&self) -> Option<Instant> {
        self.hold.since()
    }

    /// Turns Live lock on or off (`sp agents live-lock on|off`, at the computer). Whether it
    /// changed. Turned off, the questions it asked end.
    pub fn set_live_lock(&mut self, on: bool) -> bool {
        let changed = self.live_lock != on;
        self.live_lock = on;
        if !on {
            self.asks.end_live();
        }
        if changed {
            crate::applog::event("mcp", if on { "Live lock on" } else { "Live lock off" });
        }
        changed
    }

    /// Whether Live lock is on.
    pub fn live_lock(&self) -> bool {
        self.live_lock
    }

    /// An assistant's command that needs the person's yes in the window (`super::confirm`).
    #[allow(clippy::too_many_arguments)]
    pub fn meet_ask(
        &mut self,
        session: &str,
        words: &[String],
        seal: &str,
        question: &str,
        why: super::confirm::Why,
        confirm: Option<&str>,
        now: Instant,
    ) -> Result<super::confirm::Met, String> {
        self.asks.meet(session, words, seal, question, why, confirm, now)
    }

    /// The person's answer in the window to question `number`: whether it was open.
    pub fn answer_ask(&mut self, number: u64, yes: bool, now: Instant) -> bool {
        self.asks.answer(number, yes, now)
    }

    /// The questions whose notices are to come out of the window's list now: answered, ended or
    /// out of time.
    pub fn take_ended_asks(&mut self, now: Instant) -> Vec<u64> {
        self.asks.take_ended(now)
    }

    /// When the first of the open questions runs out of time.
    pub fn next_ask_end(&self) -> Option<Instant> {
        self.asks.next_end()
    }

    /// The sessions held now, with the time each has left (`sp agents status`).
    pub fn sessions(&mut self, now: Instant) -> Vec<Holder> {
        self.grants.holders(now)
    }

    /// A session said hello, or sent a request: the notice to raise in the window, if this is
    /// news. Under Full control each session is named once, and a second session under a name
    /// already named is said too, as another: any program on the computer can say a hello of its
    /// own, and the window is where the person sees how many hold Full control. Below it, an
    /// assistant is named once by its name, as [`View::heard_from`] does.
    pub fn heard_from_session(&mut self, who: &Who) -> Option<Connected> {
        // Cleaned already, when the session was made (`shown_tool`, which names none so).
        let name = Some(who.client.trim()).filter(|name| !name.is_empty() && *name != "(unnamed)").map(str::to_owned);
        if !self.full_control() {
            return self.heard_from(name.as_deref());
        }
        if self.told_sessions.contains(&who.id) {
            return None;
        }
        if self.told_sessions.len() >= MOST_TOLD {
            self.told_sessions.remove(0);
        }
        self.told_sessions.push(who.id.clone());
        let quoted = |name: &str| format!("\u{201c}{name}\u{201d}");
        let again = match &name {
            Some(name) => self.heard.iter().any(|heard| heard.name == *name && heard.told_full),
            None => self.heard.iter().any(|heard| heard.told_full),
        };
        let listed = self.heard.iter().position(|heard| Some(&heard.name) == name.as_ref());
        match listed {
            Some(at) => self.heard[at].told_full = true,
            None if self.heard.len() < MOST_HEARD => {
                self.heard.push(Heard { name: name.clone().unwrap_or_default(), told_full: true });
            }
            None => {}
        }
        let words = match (name, again) {
            (Some(name), false) => tf(
                "mcp.notice.full",
                "{name} is connected as an AI assistant with full control of SoftPresenter. To end it, press Stop assistants.",
                &[("name", &quoted(&name))],
            ),
            (Some(name), true) => tf(
                "mcp.notice.full.again",
                "Another session of {name} has full control of SoftPresenter. To end it, press Stop assistants.",
                &[("name", &quoted(&name))],
            ),
            (None, false) => t(
                "mcp.notice.full.unnamed",
                "An AI assistant has full control of SoftPresenter. To end it, press Stop assistants.",
            )
            .to_owned(),
            (None, true) => t(
                "mcp.notice.full.again.unnamed",
                "Another AI assistant session has full control of SoftPresenter. To end it, press Stop assistants.",
            )
            .to_owned(),
        };
        self.full_notices.push(words.clone());
        Some(Connected { full: true, words })
    }

    /// The notices to take out of the window's list: those that said an assistant has full
    /// control, once it is over (`confirm::settle_notices`).
    pub fn take_withdrawn(&mut self) -> Vec<String> {
        std::mem::take(&mut self.withdrawn)
    }

    /// The level as a word for an assistant's `agent hello`: `off`, `prepare`, `run` or `full`.
    pub fn level_word(&self) -> &'static str {
        match (self.full_control(), self.switches.allowed, self.switches.screens) {
            (true, _, _) => "full",
            (false, false, _) => "off",
            (false, true, false) => "prepare",
            (false, true, true) => "run",
        }
    }

    /// A capture run's made-up look of the card, for a picture: drawn, and nothing more.
    pub fn stage(&mut self, staged: Staged) {
        self.staged = Some(staged);
        if staged == Staged::Full {
            self.heard = vec![Heard { name: "Claude Code".to_owned(), told_full: true }];
        }
    }
}

/// A path as a shell takes it: as it is when it holds nothing a shell reads, else quoted (in
/// single quotes on a Mac and Linux, double on Windows).
pub(super) fn shell_word(path: &Path, windows: bool) -> String {
    let text = path.to_string_lossy();
    let plain = !text.is_empty()
        && text.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | '\\' | ':'));
    match (plain, windows) {
        (true, _) => text.into_owned(),
        (false, true) => format!("\"{text}\""),
        (false, false) => format!("'{}'", text.replace('\'', "'\\''")),
    }
}

/// The line that adds SoftPresenter to Claude Code, for every folder (what its Add runs, as
/// words to type).
pub fn claude_code_line(program: &Path, windows: bool) -> String {
    format!("claude mcp add --scope user softpresenter -- {} mcp", shell_word(program, windows))
}

/// What goes in Claude Desktop's configuration file (and Cursor's and Antigravity's), in the
/// order people write it (the command, then its arguments), the path written as a JSON string.
pub fn claude_desktop_config(program: &Path) -> String {
    let command = serde_json::to_string(&program.to_string_lossy()).unwrap_or_default();
    format!(
        "{{\n  \"mcpServers\": {{\n    \"softpresenter\": {{\n      \"command\": {command},\n      \"args\": [\"mcp\"]\n    }}\n  }}\n}}"
    )
}

/// What goes in Codex's `config.toml` (which the ChatGPT app shares) and Grok Build's: the path
/// as a TOML string (a JSON string is one).
pub fn toml_config(program: &Path) -> String {
    let command = serde_json::to_string(&program.to_string_lossy()).unwrap_or_default();
    format!("[mcp_servers.softpresenter]\ncommand = {command}\nargs = [\"mcp\"]")
}

/// Settings › AI assistants, as the design has it (the owner, 2026-11-25: "make it simple, like a
/// click to copy, and have claude chatgpt grok and gemini and the copy will copy the how to
/// connect mcp and explanation to the agent on how to use it"). How much an assistant may do, as
/// one choice of three over the two switches, with what Prepare allows and what is never allowed;
/// then a tile for each company with its logo, where SoftPresenter stands in its apps here, Add
/// (Remove once added, Replace where another program has the entry) and Copy setup; a line saying
/// what the last click did; the other apps under Other apps; and what Copy setup copies.
pub fn page(ui: &mut egui::Ui, view: &mut View) {
    // Just come into view: everything is looked at again, and what was said is forgotten.
    let pass = ui.ctx().cumulative_pass_nr();
    if view.drawn.is_none_or(|last| pass != last && pass != last + 1) {
        came_into_view(ui.ctx(), view);
    }
    view.drawn = Some(pass);
    for tile in &mut view.tiles {
        if let Some(said) = collect(tile) {
            view.said = Some(said);
        }
    }
    if std::mem::take(&mut view.reveal) {
        ui.scroll_to_cursor(Some(egui::Align::TOP));
    }
    parts::card(
        ui,
        t("mcp.level.title", "How much it may do"),
        t("mcp.level.about", "Nothing works until you choose"),
        None,
        |ui| level(ui, view),
    );
    if view.show_part == Some(Part::Tiles) {
        view.show_part = None;
        ui.scroll_to_cursor(Some(egui::Align::TOP));
    }
    parts::card(
        ui,
        t("mcp.connect.title", "Connect one"),
        t("mcp.connect.about", "Add it on this computer, or copy a message to paste in"),
        None,
        |ui| connect_one(ui, view),
    );
}

/// How much an assistant may do: Off, Prepare, Prepare and run the screens, or Full control. The
/// first three are over the app's two switches (Off turns both off, so switching on again never
/// brings back the screens by itself). Full control is asked about first, in the card, and is on
/// only once the question's own key is clicked; while it is on the card names who has connected,
/// with Revoke. Under the keys: what the choice allows, and what is never allowed.
fn level(ui: &mut egui::Ui, view: &mut View) {
    let levels = [
        (
            Picture::Level(0),
            t("mcp.level.off", "Off"),
            t("mcp.level.off.about", "Nothing can connect"),
            t("quickhelp.mcp.off", "No AI assistant can connect."),
        ),
        (
            Picture::Level(1),
            t("mcp.level.prepare", "Prepare"),
            t("mcp.level.prepare.about", "Songs, Bible and playlists. The screens stay as they are"),
            t(
                "quickhelp.mcp.prepare",
                "An assistant can find songs and passages and prepare playlists. It can\u{2019}t change the screens.",
            ),
        ),
        (
            Picture::Level(2),
            t("mcp.level.run", "Prepare and run the screens"),
            t("mcp.level.run.about", "It asks you first, every time"),
            t("quickhelp.mcp.run", "An assistant can also change what is on screen, asking you each time."),
        ),
        (
            Picture::Level(3),
            t("mcp.level.full", "Full control"),
            t("mcp.level.full.about", "Almost everything, without asking. You can stop it at any time"),
            t(
                "quickhelp.mcp.full",
                "An assistant can run and change almost everything in SoftPresenter without asking. You are asked once before it is switched on.",
            ),
        ),
    ]
    .map(|(picture, name, line, hint)| Pick {
        picture,
        name: name.to_owned(),
        line: line.to_owned(),
        hint: hint.to_owned(),
    });
    // The question takes the choices' place while it is open, so all of it, its keys too, is in
    // view without scrolling.
    if view.asking || view.staged == Some(Staged::Ask) {
        question(ui, view);
        return;
    }
    let full = view.shows_full();
    let now = match (full, view.switches.allowed, view.switches.screens) {
        (true, _, _) => 3,
        (false, false, _) => 0,
        (false, true, false) => 1,
        (false, true, true) => 2,
    };
    let before = view.switches;
    match parts::picks(ui, "ai level", &levels, Some(now), 112.0) {
        // Full control is only asked about here, and only by the pointer: never a key pressed
        // while the choice has the keyboard.
        (Some(3), responses) => {
            if !view.full_control() && responses.get(3).is_some_and(crate::studio::clicked_by_pointer) {
                view.asking = true;
                view.level_said = None;
            }
        }
        // Any other choice ends Full control first, for every assistant.
        (Some(chosen), _) => {
            view.stop();
            view.level_said = None;
            view.switches = Switches { allowed: chosen > 0, screens: chosen == 2 };
        }
        (None, _) => {}
    }
    if view.switches != before {
        let words = |on: bool| if on { "on" } else { "off" };
        crate::applog::event(
            "mcp",
            &format!(
                "AI assistants switched {}; changing the screens {}",
                words(view.switches.allowed),
                words(view.switches.screens)
            ),
        );
        if let Err(problem) = view.switches.save() {
            let words = tf("mcp.save_failed", "Could not save the setting: {error}", &[("error", &problem)]);
            view.said = Some((Tone::Trouble, words));
        }
    }
    if view.shows_full() {
        holders(ui, view);
        let (can, never) = full_lists();
        parts::two_lists(
            ui,
            (t("mcp.full.can", "With full control it can"), &can),
            (t("mcp.never", "It can never"), &never),
        );
        return;
    }
    let revoked = (view.staged == Some(Staged::Revoked)).then(|| {
        (Tone::Good, t("mcp.full.revoked", "Full control was taken back. No AI assistant has it now.").to_owned())
    });
    if let Some((tone, words)) = view.level_said.clone().or(revoked) {
        parts::said_line(ui, Some((tone, &words)), "");
    }
    let can = [
        t("mcp.can.songs", "Find and read your songs"),
        t("mcp.can.bible", "Look up and search the Bible"),
        t("mcp.can.make", "Make songs and playlists, and add to a playlist"),
    ];
    let never = [
        t("mcp.never.delete", "Delete anything, or open files and web pages"),
        t("mcp.never.settings", "Change Settings, keys or the phone remote"),
        t("mcp.never.quit", "Quit SoftPresenter"),
    ];
    parts::two_lists(ui, (t("mcp.can", "With Prepare it can"), &can), (t("mcp.never", "It can never"), &never));
}

/// What Full control allows, and what it never does, as this build has it (`policy::decide_full`,
/// `grant::never_kind`): the question says them before it is chosen, and the card after.
fn full_lists() -> ([&'static str; 4], [&'static str; 4]) {
    (
        [
            t("mcp.full.can.screens", "Change what is on the screens without asking you"),
            t("mcp.full.can.edit", "Edit songs, slides, themes, playlists, timers and messages"),
            t("mcp.full.can.settings", "Change settings and how the screens are set up"),
            t("mcp.full.can.studio", "Switch cameras, start or stop the stream and recording, and change the sound"),
        ],
        [
            t("mcp.full.never.secrets", "See or change keys, passwords and sign-ins"),
            t("mcp.full.never.connect", "Decide who can connect, or give itself more"),
            t("mcp.full.never.outside", "Install software, change other apps, or send data to new places"),
            t(
                "mcp.full.never.gone_unasked",
                "Delete what can\u{2019}t be brought back without asking you in this window, open files or web pages, or quit SoftPresenter",
            ),
        ],
    )
}

/// The question that chooses Full control, in the card in place of the four keys: what it is, what it
/// allows and never allows, then Give full control and Cancel. Its keys answer to the pointer
/// alone. No notice, dialog or command carries this question, so nothing sent to the app can
/// answer it.
fn question(ui: &mut egui::Ui, view: &mut View) {
    use crate::studio::{Flat, TEXT, TEXT_DIM, semibold};
    let width = ui.available_width();
    let title =
        parts::words(ui, t("mcp.full.ask.title", "Give AI assistants full control?"), semibold(15.0), TEXT, 0.0, width);
    let about = parts::words(
        ui,
        t(
            "mcp.full.ask.about",
            "Every AI assistant connected to SoftPresenter on this computer can then run and change almost everything, without asking you first. It lasts until you take it back here or press Stop assistants at the top of the window. Quitting SoftPresenter or restarting the computer doesn\u{2019}t end it.",
        ),
        egui::FontId::proportional(13.0),
        TEXT_DIM,
        0.0,
        width,
    );
    let height = 4.0 + title.size().y + 6.0 + about.size().y + 12.0;
    let (place, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let about_at = pos2(place.min.x, place.min.y + 4.0 + title.size().y + 6.0);
    ui.painter().galley(pos2(place.min.x, place.min.y + 4.0), title, TEXT);
    ui.painter().galley(about_at, about, TEXT_DIM);
    let (can, never) = full_lists();
    parts::two_lists(
        ui,
        (t("mcp.full.can", "With full control it can"), &can),
        (t("mcp.never", "It can never"), &never),
    );
    // Give full control, then Cancel, 8 apart, each as wide as its words.
    let give = t("mcp.full.give", "Give full control");
    let cancel = t("mcp.full.cancel", "Cancel");
    let (give_wide, cancel_wide) = (parts::key_size(ui, give).x, parts::key_size(ui, cancel).x);
    let (keys, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
    let give_at = Rect::from_min_size(keys.min, vec2(give_wide, 30.0));
    let cancel_at = Rect::from_min_size(pos2(give_at.max.x + 8.0, keys.min.y), vec2(cancel_wide, 30.0));
    let font = egui::FontId::proportional(12.5);
    let given = crate::studio::flat_button(ui, give_at, question_key_id(true), give, font, Flat::Main, true)
        .hint(t("mcp.full.give.hint", "Switches full control on for every AI assistant connected to this computer"));
    // Not while the picture is a capture run's: that only draws.
    if crate::studio::clicked_by_pointer(&given) && view.asking {
        view.give_full_control();
    }
    let cancelled = parts::key(ui, cancel_at, question_key_id(false), cancel, false)
        .hint(t("mcp.full.cancel.hint", "Leaves the choice as it was"));
    if crate::studio::clicked_by_pointer(&cancelled) {
        view.asking = false;
    }
    ui.add_space(12.0);
}

/// The id of the question's key: Give full control (`true`) or Cancel.
fn question_key_id(give: bool) -> egui::Id {
    egui::Id::unique(("ai full control question", give))
}

/// While Full control is on: a row saying so, with who has connected since the app started, and
/// Revoke, which ends it for every assistant at once.
fn holders(ui: &mut egui::Ui, view: &mut View) {
    let names: Vec<String> = view
        .heard
        .iter()
        .filter(|heard| !heard.name.is_empty())
        .map(|heard| format!("\u{201c}{}\u{201d}", heard.name))
        .collect();
    let note = if !names.is_empty() {
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        tf("mcp.full.connected", "Connected: {names}", &[("names", &connect::and_list(&names))])
    } else if view.heard.is_empty() {
        t("mcp.full.nobody", "No AI assistant has connected yet").to_owned()
    } else {
        t("mcp.full.somebody", "An AI assistant is connected").to_owned()
    };
    let revoke = t("mcp.full.revoke", "Revoke");
    let size = parts::key_size(ui, revoke);
    let mut revoked = false;
    parts::row(ui, t("mcp.full.on", "Full control is on"), &note, size, |ui, place| {
        let pressed = parts::key(ui, place, egui::Id::unique("ai full control revoke"), revoke, false)
            .hint(t("mcp.full.revoke.hint", "Ends full control for every AI assistant at once"));
        revoked = crate::studio::clicked_by_pointer(&pressed);
    });
    if revoked && view.staged.is_none() {
        view.stop();
    }
}

/// The Connect one card's insides: a tile for each company, the line under them, Other apps, and
/// what Copy setup copies.
fn connect_one(ui: &mut egui::Ui, view: &mut View) {
    const BETWEEN: f32 = 8.0;
    let ctx = ui.ctx().clone();
    let program = view.program.clone();
    let width = ui.available_width();
    // In the design's order: Claude, ChatGPT, Grok, Gemini.
    let mut companies: Vec<usize> = (0..view.tiles.len()).filter(|at| view.tiles[*at].company.is_some()).collect();
    let place_of = |company: Option<Company>| match company {
        Some(Company::Claude) => 0,
        Some(Company::ChatGpt) => 1,
        Some(Company::Grok) => 2,
        _ => 3,
    };
    companies.sort_by_key(|at| place_of(view.tiles[*at].company));
    // As many across as fit 170 each.
    let across = (((width + BETWEEN) / (170.0 + BETWEEN)).floor() as usize).clamp(1, companies.len().max(1));
    let each = (width - BETWEEN * (across - 1) as f32) / across as f32;
    let looks: Vec<TileLook> = companies.iter().map(|at| tile_look(&view.tiles[*at], view.copied)).collect();
    let tallest = looks.iter().map(|look| tile_height(ui, look, each)).fold(124.0, f32::max);
    let rows = companies.len().div_ceil(across);
    ui.add_space(4.0);
    let (grid, _) = ui.allocate_exact_size(vec2(width, rows as f32 * (tallest + BETWEEN) - BETWEEN), Sense::hover());
    for (place, (at, look)) in companies.iter().zip(&looks).enumerate() {
        let corner =
            grid.min + vec2((place % across) as f32 * (each + BETWEEN), (place / across) as f32 * (tallest + BETWEEN));
        let clicked = draw_tile(ui, Rect::from_min_size(corner, vec2(each, tallest)), look, *at);
        match (clicked, view.tiles[*at].company, program.as_deref()) {
            (Some(Click::Copy), Some(company), Some(program)) => {
                ui.ctx().copy_text(setup_message(company, program));
                view.copied = Some(company);
                view.shown = Some(company);
                view.reveal_copied = true;
                let mut said =
                    tf("mcp.copied_into", "Copied. Paste it into {assistant}.", &[("assistant", company.name())]);
                if !view.switches.allowed {
                    said = format!("{said} {}", t("mcp.after_prepare", "It can connect once you choose Prepare."));
                }
                view.said = Some((Tone::Good, said));
            }
            (Some(click), _, Some(program)) => {
                view.copied = None;
                start_click(&ctx, &mut view.tiles[*at], program, click);
            }
            _ => {}
        }
    }
    ui.add_space(12.0);
    // What the last click did, and that only the apps on this computer can connect.
    let said = view.said.as_ref().map(|(tone, words)| (*tone, words.as_str()));
    parts::said_line(ui, said, connect::internet_only_words());
    // The other apps SoftPresenter can add itself to.
    let others: Vec<usize> = (0..view.tiles.len()).filter(|at| view.tiles[*at].company.is_none()).collect();
    let reveal = view.show_part == Some(Part::OtherApps);
    if reveal {
        view.show_part = None;
        ui.scroll_to_cursor(Some(egui::Align::TOP));
    }
    let mut pressed = None;
    parts::fold(ui, "mcp other apps", t("mcp.other_apps", "Other apps"), reveal, |ui| {
        // A row's keys 8 apart, as the design's rows have them.
        const BETWEEN: f32 = 8.0;
        for at in &others {
            let look = tile_look(&view.tiles[*at], view.copied);
            // Add (or Remove, or Replace) where it applies, and Copy setup: the settings to add
            // by hand, as these apps keep them. Each key as wide as its own words.
            let copy = t("mcp.copy_setup", "Copy setup");
            let widths: Vec<f32> = look.keys.iter().map(|(_, words)| parts::key_size(ui, words).x).collect();
            let copy_width = parts::key_size(ui, copy).x;
            let size = vec2(widths.iter().map(|wide| wide + BETWEEN).sum::<f32>() + copy_width, 30.0);
            parts::row(ui, &look.name, &look.state.1, size, |ui, place| {
                let mut x = place.min.x;
                for ((click, words), wide) in look.keys.iter().zip(&widths) {
                    let rect = Rect::from_min_size(pos2(x, place.min.y), vec2(*wide, 30.0));
                    let id = ui.scope_id().with(("other app", *at, *words));
                    if parts::key(ui, rect, id, words, *click == Click::Remove).hint(&look.state.1).clicked() {
                        pressed = Some((*at, *click));
                    }
                    x += wide + BETWEEN;
                }
                let rect = Rect::from_min_size(pos2(x, place.min.y), vec2(copy_width, 30.0));
                let hint = t(
                    "quickhelp.mcp.copy",
                    "Copy the setup that adds SoftPresenter to this app, to paste in yourself.",
                );
                if parts::key(ui, rect, ui.scope_id().with(("other app copy", *at)), copy, false).hint(hint).clicked() {
                    pressed = Some((*at, Click::Copy));
                }
            });
        }
    });
    match (pressed, program.as_deref()) {
        (Some((at, Click::Copy)), Some(program)) => {
            let setup = view.tiles[at]
                .apps
                .iter()
                .map(|app| connect::app_setup(*app, program))
                .collect::<Vec<_>>()
                .join("\n\n");
            ui.ctx().copy_text(setup);
            view.said = Some((Tone::Good, t("mcp.copied", "Copied.").to_owned()));
        }
        (Some((at, click)), Some(program)) => {
            view.copied = None;
            start_click(&ctx, &mut view.tiles[at], program, click);
        }
        _ => {}
    }
    // What Copy setup copies: the last one copied, or Claude's.
    let shown = view.shown.unwrap_or(Company::Claude);
    let asked = view.show_part == Some(Part::WhatIsCopied);
    if asked {
        view.show_part = None;
        ui.scroll_to_cursor(Some(egui::Align::TOP));
    }
    let open = std::mem::take(&mut view.reveal_copied) || asked;
    parts::fold(ui, "mcp what gets copied", t("mcp.what_copied", "What gets copied"), open, |ui| {
        if let Some(program) = program.as_deref() {
            parts::code(ui, &setup_message(shown, program));
        }
    });
}

/// How a tile looks now: its name and logo, the state line, and its keys.
struct TileLook {
    name: String,
    company: Option<Company>,
    state: (Tone, String),
    /// Added to every app found: the line has a green light.
    added: bool,
    /// The keys that fit where SoftPresenter stands, with their words: Replace where another
    /// program has the entry, Add while an app hasn't got it, Remove (quiet) once one has; none
    /// while a look or a click is under way, or where nothing is found.
    keys: Vec<(Click, &'static str)>,
    /// Copy setup has just copied this tile's message.
    copied: bool,
    /// Claude's tile while Claude Code isn't found here: a key to its page.
    get_claude_code: bool,
}

fn tile_look(tile: &Tile, copied: Option<Company>) -> TileLook {
    let busy = tile.job.is_some();
    let known: Option<Vec<Stands>> = tile.found.iter().map(|(_, _, stands)| stands.clone()).collect();
    let names: Vec<&str> = tile.found.iter().map(|(app, _, _)| app.name()).collect();
    let any = |wanted: fn(&Stands) -> bool| known.as_ref().is_some_and(|known| known.iter().any(wanted));
    let added = known.as_ref().is_some_and(|known| !known.is_empty() && known.iter().all(|s| *s == Stands::Added));
    let name = tile.company.map_or_else(|| tile.apps.first().map_or("", |app| app.name()), Company::name).to_owned();
    let state = if busy {
        (Tone::Plain, t("mcp.looking", "Looking\u{2026}").to_owned())
    } else if tile.found.is_empty() {
        (Tone::Plain, for_words(tile))
    } else if added {
        (Tone::Good, tf("mcp.added_to", "Added to {apps}", &[("apps", &connect::and_list(&names))]))
    } else if any(|s| matches!(s, Stands::Other { .. } | Stands::Trouble(_) | Stands::Added)) {
        // Partly added, an entry another program has, or trouble: said in the backend's words.
        let found: Vec<(App, Place, Stands)> = tile
            .found
            .iter()
            .filter_map(|(app, place, stands)| stands.clone().map(|stands| (*app, place.clone(), stands)))
            .collect();
        connect::group_words(&found, false)
    } else {
        (Tone::Plain, tf("mcp.found", "{apps} found", &[("apps", &connect::and_list(&names))]))
    };
    let mut keys = Vec::new();
    if !busy && !tile.found.is_empty() && known.is_some() {
        if any(|s| matches!(s, Stands::Other { .. })) {
            keys.push((Click::Replace, t("mcp.replace", "Replace")));
        }
        if any(|s| matches!(s, Stands::Missing | Stands::Trouble(_))) {
            keys.push((Click::Add, t("mcp.add", "Add")));
        }
        if any(|s| *s == Stands::Added) {
            keys.push((Click::Remove, t("mcp.remove", "Remove")));
        }
    }
    let get_claude_code =
        tile.company == Some(Company::Claude) && !busy && !tile.found.iter().any(|(app, _, _)| *app == App::ClaudeCode);
    let copied = tile.company.is_some() && tile.company == copied;
    TileLook { name, company: tile.company, state, added, keys, copied, get_claude_code }
}

/// What a tile says while none of its apps is on this computer, as the design words it: Claude's
/// and ChatGPT's say "the desktop app" where there is one for this system; the others name their
/// apps.
fn for_words(tile: &Tile) -> String {
    let desktop = cfg!(any(target_os = "macos", windows));
    match tile.company {
        Some(Company::Claude) if tile.apps.contains(&App::ClaudeDesktop) => {
            t("mcp.for.claude", "For the desktop app or Claude Code").to_owned()
        }
        Some(Company::ChatGpt) if desktop => t("mcp.for.chatgpt", "For the desktop app or Codex").to_owned(),
        Some(Company::ChatGpt) => tf("mcp.for", "For {apps}", &[("apps", "Codex")]),
        _ => {
            let apps: Vec<&str> = tile.apps.iter().map(|app| app.name()).collect();
            tf("mcp.for", "For {apps}", &[("apps", &connect::and_list(&apps))])
        }
    }
}

/// The room between two of a tile's keys, across and down, as the design's.
const KEYS_BETWEEN: f32 = 6.0;

/// Get Claude Code's words, with the arrow of the design's keys that open a web page: their
/// short form where the usual would make the key wider than `room` (a tile's inside).
fn get_claude_code_words(ui: &egui::Ui, room: f32) -> String {
    const ARROW: &str = " \u{2197}";
    let font = egui::FontId::proportional(12.5);
    let words_room = room - parts::key_size(ui, ARROW).x;
    let (key, english) = crate::i18n::tk("mcp.get_claude_code", "Get Claude Code");
    let words = crate::studio::within(ui, key, english, font, 0.0, words_room, false);
    format!("{words}{ARROW}")
}

/// How wide Copy setup is: as wide as Copied with its light, or Copy setup, whichever is longer.
fn copy_width(ui: &egui::Ui) -> f32 {
    let font = egui::FontId::proportional(12.5);
    let copied = crate::studio::widest(ui, &[t("mcp.copied_key", "Copied")], &font) + 14.0;
    crate::studio::widest(ui, &[t("mcp.copy_setup", "Copy setup")], &font).max(copied) + 26.0
}

/// A tile's keys, row by row: those that apply, then Copy setup, then on Claude's tile while
/// Claude Code isn't here, Get Claude Code ↗; side by side while they fit, the rest on the next
/// row, as the design's keys wrap. Each is as wide as its own words (Copy setup as the longer of
/// Copy setup and Copied with its light).
fn tile_keys(ui: &egui::Ui, look: &TileLook, room: f32) -> Vec<Vec<(Click, String, f32)>> {
    let copy = if look.copied { t("mcp.copied_key", "Copied") } else { t("mcp.copy_setup", "Copy setup") };
    let mut keys: Vec<(Click, String, f32)> =
        look.keys.iter().map(|(click, words)| (*click, (*words).to_owned(), parts::key_size(ui, words).x)).collect();
    keys.push((Click::Copy, copy.to_owned(), copy_width(ui)));
    if look.get_claude_code {
        let words = get_claude_code_words(ui, room);
        let wide = parts::key_size(ui, &words).x;
        keys.push((Click::Get, words, wide));
    }
    let mut rows: Vec<Vec<(Click, String, f32)>> = Vec::new();
    let mut used = 0.0;
    for key in keys {
        match rows.last_mut() {
            Some(row) if used + KEYS_BETWEEN + key.2 <= room => {
                used += KEYS_BETWEEN + key.2;
                row.push(key);
            }
            _ => {
                used = key.2;
                rows.push(vec![key]);
            }
        }
    }
    rows
}

/// How tall a tile must be at `width` for its words and keys.
fn tile_height(ui: &egui::Ui, look: &TileLook, width: f32) -> f32 {
    use crate::studio::{TEXT, TEXT_DIM, semibold};
    let text = width - 28.0;
    let name = parts::words(ui, &look.name, semibold(16.0), TEXT, 0.0, text);
    let state_room = text - if look.added { 14.0 } else { 0.0 };
    let state = parts::words(ui, &look.state.1, egui::FontId::proportional(12.0), TEXT_DIM, 0.0, state_room);
    // Room for two lines of it whatever it says now, so a tile doesn't grow when it changes.
    let state_height = state.size().y.max(2.0 * state.size().y / state.rows.len().max(1) as f32);
    let rows = tile_keys(ui, look, text).len() as f32;
    14.0 + 36.0 + 10.0 + name.size().y + 3.0 + state_height + 14.0 + rows * 30.0 + (rows - 1.0) * KEYS_BETWEEN + 14.0
}

/// A company's tile in `rect`: its logo (its initials until there is one), its name, where
/// SoftPresenter stands in its apps here, and its keys at the foot. The key clicked, if one was.
fn draw_tile(ui: &mut egui::Ui, rect: Rect, look: &TileLook, at: usize) -> Option<Click> {
    use crate::studio::{LINE, PANEL, RADIUS_CARD, READY, TEXT, TEXT_DIM, TEXT_FAINT, semibold};
    let hovered = ui.rect_contains_pointer(rect);
    ui.painter().rect_filled(rect, RADIUS_CARD, PANEL);
    let edge = if hovered { TEXT_FAINT } else { LINE };
    ui.painter().rect_stroke(rect, RADIUS_CARD, egui::Stroke::new(1.0, edge), egui::StrokeKind::Inside);
    let inner = rect.shrink(14.0);
    let logo = Rect::from_min_size(inner.min, vec2(36.0, 36.0));
    let initials = Mark::initials_of(&look.name);
    let mark = match look.company.and_then(logo_of) {
        Some(logo) => Mark::Logo(logo),
        None => Mark::Initials(&initials),
    };
    logos::tile(ui, logo, mark, crate::studio::CARD);
    let name = parts::words(ui, &look.name, semibold(16.0), TEXT, 0.0, inner.width());
    let mut y = logo.max.y + 10.0;
    let name_height = name.size().y;
    ui.painter().galley(pos2(inner.min.x, y), name, TEXT);
    y += name_height + 3.0;
    let mut x = inner.min.x;
    if look.added {
        crate::studio::paint_light(ui.painter(), pos2(x + 3.5, y + 8.0), Some(READY));
        x += 14.0;
    }
    let colour = match look.state.0 {
        Tone::Trouble => crate::studio::TALLY,
        Tone::Care => crate::studio::CARE,
        _ => TEXT_DIM,
    };
    let state = parts::words(ui, &look.state.1, egui::FontId::proportional(12.0), colour, 0.0, inner.max.x - x);
    ui.painter().galley(pos2(x, y), state, colour);
    // The keys, from the foot up.
    let rows = tile_keys(ui, look, inner.width());
    let mut clicked = None;
    let mut top = inner.max.y - rows.len() as f32 * (30.0 + KEYS_BETWEEN) + KEYS_BETWEEN;
    for row in rows {
        let mut x = inner.min.x;
        for (click, words, wide) in row {
            let place = Rect::from_min_size(pos2(x, top), vec2(wide, 30.0));
            let id = ui.scope_id().with(("ai tile", at, click as u8));
            x += wide + KEYS_BETWEEN;
            let response = if click == Click::Copy && look.copied {
                parts::lit_key(ui, place, id, &words)
            } else {
                parts::key(ui, place, id, &words, click == Click::Remove)
            };
            // Claude Code isn't here: its page, where to get it.
            if click == Click::Get {
                if response.hint(connect::GET_CLAUDE_CODE).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(connect::GET_CLAUDE_CODE));
                }
                continue;
            }
            let hint = match click {
                Click::Add => t(
                    "mcp.add.hint",
                    "Adds SoftPresenter to its apps on this computer, changing nothing else in their settings",
                ),
                Click::Replace => t("mcp.replace.hint", "Points the entry at this copy of SoftPresenter"),
                Click::Remove => t("mcp.remove.hint", "Takes SoftPresenter out again, and nothing else"),
                Click::Copy => t(
                    "mcp.copy_setup.hint",
                    "Copies a message to paste into it: how to connect, and how to use SoftPresenter",
                ),
                Click::Get => connect::GET_CLAUDE_CODE,
            };
            if response.hint(hint).clicked() {
                clicked = Some(click);
            }
        }
        top += 30.0 + KEYS_BETWEEN;
    }
    clicked
}

/// The logo a company's tile shows, where it has one (docs/licences/logos.md); initials where not.
fn logo_of(company: Company) -> Option<Logo> {
    match company {
        Company::Claude => Some(Logo::Claude),
        Company::ChatGpt => Some(Logo::ChatGpt),
        Company::Grok => Some(Logo::Grok),
        // Google offers Gemini's icon only through a form behind a sign-in: initials until then.
        Company::Gemini => None,
    }
}

/// Starts a click's work on the tile's own thread (an app's own command can take a moment).
fn start_click(ctx: &egui::Context, tile: &mut Tile, program: &Path, click: Click) {
    // Copy setup copies and Get Claude Code opens a page; neither changes an app's settings.
    if matches!(click, Click::Copy | Click::Get) {
        return;
    }
    let places: Vec<(App, Place)> = tile.found.iter().map(|(app, place, _)| (*app, place.clone())).collect();
    let program = program.to_owned();
    tile.said = None;
    tile.job = Some(on_a_thread(ctx, move || {
        let done = match click {
            Click::Add => connect::add_all(&places, &program, false),
            Click::Copy | Click::Get => Vec::new(),
            Click::Replace => connect::add_all(&places, &program, true),
            Click::Remove => connect::remove_ours(&places, &program),
        };
        let stands = places.iter().map(|(app, place)| connect::status(*app, place, &program)).collect();
        Answer::Clicked(done, stands)
    }));
}

/// What Copy setup copies for a company: a message to paste into its assistant, written to the
/// assistant, saying how to connect (with this computer's path to `sp` filled in, quoted as a
/// shell takes it) and how to use SoftPresenter. In English, as everything an assistant is told is.
pub fn setup_message(company: Company, program: &Path) -> String {
    let word = shell_word(program, cfg!(windows));
    let json = claude_desktop_config(program);
    let connect = match company {
        Company::Claude => {
            let code = format!("In Claude Code, run:  {}", claude_code_line(program, cfg!(windows)));
            if company.apps().contains(&App::ClaudeDesktop) {
                format!(
                    "{code}\nIn Claude Desktop, which can't run that, tell me to add this to claude_desktop_config.json and open Claude Desktop again:\n{json}"
                )
            } else {
                code
            }
        }
        Company::ChatGpt => format!(
            "Run:  codex mcp add softpresenter -- {word} mcp\nThe ChatGPT desktop app, the Codex CLI and its IDE extension share that configuration."
        ),
        Company::Grok => format!("In Grok Build, run:  grok mcp add -s user softpresenter -- {word} mcp"),
        Company::Gemini => format!(
            "In Antigravity (which took Gemini CLI's place), add this under mcpServers in ~/.gemini/config/mcp_config.json, leaving the rest of the file as it is:\n{json}"
        ),
    };
    format!(
        "Connect to SoftPresenter, the church presentation app running on this computer. It has an MCP server.

To connect
{connect}
If that doesn't match your version: it is a local MCP server over stdio. The command is {word} and its one argument is mcp.

How to use it
- Its tools find and read songs, look up and search the Bible, list and make songs and playlists, and add to a playlist. Use them to get a service ready with me.
- Changing what is on the screens (showing a song, an item or a passage, next, previous, clear, a message) works only when I have allowed it in SoftPresenter's Settings. Ask me first, every time, and say the words that will go up.
- You can't delete anything, change its settings, open files or web pages, or quit it. If a tool is refused, tell me what it said.
- Start by asking it what is on screen and which playlist is open."
    )
}

/// The card has just come into view: the program and each app's place are found again (quick:
/// a few files looked at), and each tile's apps found are asked where SoftPresenter stands, on
/// a thread of its own.
fn came_into_view(ctx: &egui::Context, view: &mut View) {
    view.program = connect::program();
    view.said = None;
    view.copied = None;
    // A tile with a click under way keeps it, and the answer it will bring.
    let mut busy: Vec<Tile> = view.tiles.drain(..).filter(|tile| tile.job.is_some()).collect();
    let groups: Vec<(Option<Company>, Vec<App>)> = Company::ALL
        .into_iter()
        .map(|company| (Some(company), company.apps()))
        .chain(App::others().into_iter().map(|app| (None, vec![app])))
        .collect();
    for (company, apps) in groups {
        if let Some(at) = busy.iter().position(|tile| tile.company == company && tile.apps == apps) {
            view.tiles.push(busy.remove(at));
            continue;
        }
        let found: Vec<(App, Place, Option<Stands>)> =
            apps.iter().filter_map(|app| connect::place(*app).map(|place| (*app, place, None))).collect();
        let job = view.program.clone().filter(|_| !found.is_empty()).map(|program| {
            let places: Vec<(App, Place)> = found.iter().map(|(app, place, _)| (*app, place.clone())).collect();
            on_a_thread(ctx, move || {
                Answer::Stands(places.iter().map(|(app, place)| connect::status(*app, place, &program)).collect())
            })
        });
        view.tiles.push(Tile { company, apps, found, said: None, job });
    }
}

/// Runs `work` on a thread of its own, and redraws the window when it is done.
fn on_a_thread(ctx: &egui::Context, work: impl FnOnce() -> Answer + Send + 'static) -> Receiver<Answer> {
    let (send, receive) = std::sync::mpsc::channel();
    let wake = crate::repaints::waker(ctx);
    std::thread::spawn(move || {
        let _ = send.send(work());
        wake.wake();
    });
    receive
}

/// Takes what a tile's thread found, once it is done: what a click did, in words, when it was a
/// click.
fn collect(tile: &mut Tile) -> Option<(Tone, String)> {
    let Some(job) = &tile.job else { return None };
    let stands = match job.try_recv() {
        Ok(Answer::Stands(stands)) => stands,
        Ok(Answer::Clicked(done, stands)) => {
            for (app, done) in &done {
                let word = match done {
                    Ok(done) => done.log_word(),
                    Err(_) => "not changed",
                };
                crate::applog::event("mcp", &format!("{}: {word}", app.name()));
            }
            let places: Vec<(App, Place)> = tile.found.iter().map(|(app, place, _)| (*app, place.clone())).collect();
            tile.said = Some(connect::group_done_words(&done, &places, false));
            stands
        }
        Err(std::sync::mpsc::TryRecvError::Empty) => return None,
        Err(std::sync::mpsc::TryRecvError::Disconnected) => Vec::new(),
    };
    for ((_, _, now), stands) in tile.found.iter_mut().zip(stands) {
        *now = Some(stands);
    }
    tile.job = None;
    tile.said.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_setup_tells_each_assistant_how_to_connect_and_how_to_use_it() {
        let program = Path::new("/Users/someone/.local/bin/sp");
        for company in Company::ALL {
            let message = setup_message(company, program);
            assert!(message.starts_with("Connect to SoftPresenter"), "{message}");
            assert!(message.contains("The command is /Users/someone/.local/bin/sp and its one argument is mcp."));
            assert!(message.contains("Ask me first, every time"), "the screens need a yes: {message}");
        }
        let line = |company| setup_message(company, program);
        assert!(
            line(Company::Claude)
                .contains("claude mcp add --scope user softpresenter -- /Users/someone/.local/bin/sp mcp")
        );
        assert!(line(Company::ChatGpt).contains("codex mcp add softpresenter -- /Users/someone/.local/bin/sp mcp"));
        assert!(line(Company::Grok).contains("grok mcp add -s user softpresenter -- /Users/someone/.local/bin/sp mcp"));
        assert!(line(Company::Gemini).contains("~/.gemini/config/mcp_config.json"));
        // A path with a space is quoted as this computer's shell takes it: in single quotes on a
        // Mac and Linux, in double quotes on Windows (cmd and PowerShell).
        let (spaced, quoted) = if cfg!(windows) {
            (
                r"C:\Program Files\SoftPresenter\softpresenter.exe",
                r#""C:\Program Files\SoftPresenter\softpresenter.exe""#,
            )
        } else {
            (
                "/Applications/Soft Presenter.app/Contents/MacOS/sp",
                "'/Applications/Soft Presenter.app/Contents/MacOS/sp'",
            )
        };
        let said = setup_message(Company::Grok, Path::new(spaced));
        assert!(said.contains(&format!("grok mcp add -s user softpresenter -- {quoted} mcp")), "{said}");
        assert!(said.contains(&format!("The command is {quoted} and its one argument is mcp.")), "{said}");
    }

    #[test]
    fn a_path_is_quoted_only_when_it_must_be_and_as_each_systems_shell_takes_it() {
        let word = |path: &str, windows| shell_word(Path::new(path), windows);
        assert_eq!(word("/Users/someone/.local/bin/sp", false), "/Users/someone/.local/bin/sp");
        assert_eq!(word(r"C:\Users\someone\sp.exe", true), r"C:\Users\someone\sp.exe");
        assert_eq!(word("/Soft Presenter/sp", false), "'/Soft Presenter/sp'");
        assert_eq!(word("/it's/sp", false), r"'/it'\''s/sp'");
        assert_eq!(word(r"C:\Program Files\sp.exe", true), r#""C:\Program Files\sp.exe""#);
    }

    /// A page with its tiles made here, counted as in view, so nothing looks for (or asks) any
    /// assistant app on this computer.
    fn in_view(ctx: &egui::Context) -> View {
        let tiles = Company::ALL
            .into_iter()
            .map(|company| Tile {
                company: Some(company),
                apps: company.apps(),
                found: Vec::new(),
                said: None,
                job: None,
            })
            .collect();
        View { tiles, drawn: Some(ctx.cumulative_pass_nr()), ..View::default() }
    }

    /// Draws the page once and gives where `words` were drawn.
    fn place(ctx: &egui::Context, view: &mut View, words: &str) -> Option<egui::Pos2> {
        let drawn = crate::studio::tests::drawn(ctx, vec![], |ui| page(ui, view));
        let at = crate::studio::tests::place_of(&drawn, words);
        drawn.drop_without_applying_deltas();
        at
    }

    /// Clicks where `words` are drawn.
    fn click(ctx: &egui::Context, view: &mut View, words: &str) {
        let at = place(ctx, view, words).unwrap_or_else(|| panic!("{words} isn't drawn"));
        for events in crate::studio::tests::click_frames(at, egui::PointerButton::Primary) {
            crate::studio::tests::drawn(ctx, events, |ui| page(ui, view)).drop_without_applying_deltas();
        }
    }

    /// Full control: its key only opens the question; Cancel leaves everything as it was; only
    /// the question's own key switches it on; and Revoke, or any other choice, ends it.
    #[test]
    fn full_control_is_on_only_after_the_questions_own_key_and_off_after_revoke() {
        let ctx = crate::studio::tests::styled();
        let mut view = in_view(&ctx);
        view.switches = Switches { allowed: true, screens: false };
        click(&ctx, &mut view, "Full control");
        assert!(view.asking && !view.full_control(), "the key asks; it grants nothing");
        for words in ["Give AI assistants full control?", "WITH FULL CONTROL IT CAN", "IT CAN NEVER", "Cancel"] {
            assert!(place(&ctx, &mut view, words).is_some(), "the question shows {words}");
        }
        click(&ctx, &mut view, "Cancel");
        assert!(!view.asking && !view.full_control());
        assert_eq!(view.level_word(), "prepare");
        click(&ctx, &mut view, "Full control");
        click(&ctx, &mut view, "Give full control");
        assert!(view.full_control() && !view.asking);
        assert_eq!(view.level_word(), "full");
        assert!(place(&ctx, &mut view, "Full control is on").is_some());
        assert!(place(&ctx, &mut view, "No AI assistant has connected yet").is_some());
        click(&ctx, &mut view, "Revoke");
        assert!(!view.full_control());
        assert_eq!(view.level_word(), "prepare", "back to the choice made before it");
        assert!(place(&ctx, &mut view, "Full control was taken back. No AI assistant has it now.").is_some());
        // Any other choice ends it too.
        click(&ctx, &mut view, "Full control");
        click(&ctx, &mut view, "Give full control");
        assert!(view.full_control());
        click(&ctx, &mut view, "Off");
        assert!(!view.full_control());
        assert_eq!(view.switches, Switches::default());
    }

    /// The one way to choose Full control is the click on the question's key: in this file, which
    /// alone can reach the field, it is chosen in one function, called from one place, which
    /// alone keeps it for the next start; the other way it is switched on is that kept choice,
    /// read as the card is loaded, said in the notices as it is.
    #[test]
    fn full_control_is_switched_on_in_one_place() {
        let code = |file: &'static str| file.split("#[cfg(test)]").next().unwrap_or_default();
        let pane = code(include_str!("pane.rs"));
        assert_eq!(pane.matches("set_offered(true)").count(), 2, "chosen, and the kept choice");
        let chosen = pane.find("fn give_full_control(").expect("the choice");
        assert!(pane[chosen..].split("\n    }").next().unwrap_or_default().contains("set_offered(true)"));
        assert_eq!(pane.matches("keep_full_control(self.switches, true)").count(), 1, "kept once");
        let kept = pane.find("keep_full_control(self.switches, true)").unwrap_or_default();
        assert!(
            pane[..kept].rfind("fn ").is_some_and(|at| pane[at..].starts_with("fn give_full_control(")),
            "by the choice"
        );
        let load = pane.find("fn load()").expect("the card loaded");
        let loading = pane[load..].split("\n    }").next().unwrap_or_default();
        let on = loading.find("set_offered(true)").expect("the kept choice, as the card is loaded");
        assert!(loading[..on].contains("if kept == Some(super::KeptHere::On) {"), "only when it was kept here");
        assert!(loading.contains("let kept = if cfg!(test) { None } else { super::full_control_kept() };"));
        assert!(
            loading[on..].contains("view.full_notices.push(") && loading[on..].contains("view.start_notice = Some(")
        );
        assert_eq!(pane.matches("give_full_control()").count(), 2, "by the question's call, and a test copy's answer");
        let call = pane.find("view.give_full_control()").expect("the question's call");
        let before = &pane[..call];
        assert!(before.rfind("fn question(").is_some_and(|at| !before[at..].contains("\nfn ")), "inside the question");
        let lead = &before[before.len().saturating_sub(120)..];
        assert!(lead.contains("clicked_by_pointer(&given)"), "by the pointer's click on its key: {lead}");
        // The other: the question answered as a test copy starts, behind its switch, in a build
        // with debug assertions only (never a release), asked once, as the card is loaded.
        let answer = pane.find("self.give_full_control()").expect("a test copy's answer");
        let before = &pane[..answer];
        let at = before.rfind("fn answered_for_a_test_copy(").expect("in its own function");
        assert!(!before[at..].contains("\n    fn "), "inside it");
        assert!(
            before[at..].contains("if crate::testing_aids::set(\"SOFTPRESENTER_FULL_CONTROL_TEST\")"),
            "behind the switch"
        );
        assert!(before[..at].trim_end().ends_with("#[cfg(debug_assertions)]"), "compiled into a debug build only");
        assert_eq!(pane.matches("answered_for_a_test_copy()").count(), 1, "asked from one place");
        let asked = pane.find("let view = view.answered_for_a_test_copy()").expect("asked as the card is loaded");
        assert!(pane[..asked].trim_end().ends_with("#[cfg(debug_assertions)]"), "in a debug build only");
        assert!(
            pane[..asked].rfind("fn ").is_some_and(|at| pane[at..].starts_with("fn load()")),
            "as the card is loaded"
        );
        assert!(crate::testing_aids::TEST_COPY_ONLY.contains(&"SOFTPRESENTER_FULL_CONTROL_TEST"));
        for (name, file) in [
            ("mcp.rs", include_str!("../mcp.rs")),
            ("policy.rs", include_str!("policy.rs")),
            ("protocol.rs", include_str!("protocol.rs")),
            ("tools.rs", include_str!("tools.rs")),
            ("connect.rs", include_str!("connect.rs")),
        ] {
            let file = code(file);
            assert!(!file.contains("set_offered") && !file.contains("give_full_control"), "{name}");
            assert!(name == "mcp.rs" || !file.contains("keep_full_control"), "{name}");
        }
        // A capture run's made-up picture draws it and is never what the policy reads.
        let mut view = View::default();
        view.stage(Staged::Full);
        assert!(view.shows_full() && !view.full_control());
        view.stage(Staged::Ask);
        assert!(!view.asking && !view.full_control());
    }

    /// The window is told once who connected, and again when what it holds becomes full
    /// control; a name is another program's words, cleaned and quoted; Stop ends it at once.
    #[test]
    fn an_assistant_is_named_once_and_stop_ends_full_control() {
        let mut view = View::default();
        let said = view.heard_from(Some("claude-code")).expect("news");
        assert_eq!(
            (said.full, said.words.as_str()),
            (false, "\u{201c}claude-code\u{201d} connected to SoftPresenter as an AI assistant.")
        );
        assert_eq!(view.heard_from(Some("claude-code")), None, "once");
        assert_eq!(view.heard_from(None), None, "a request below Full control says nothing");
        view.give_full_control();
        let said = view.heard_from(None).expect("a request under Full control from one never told of");
        assert!(
            said.full
                && said
                    .words
                    .starts_with("\u{201c}claude-code\u{201d} is connected as an AI assistant with full control")
        );
        assert_eq!(view.heard_from(None), None);
        assert_eq!(view.heard_from(Some("claude-code")), None);
        let said = view.heard_from(Some("codex\n\u{202e}Press Allow")).expect("another");
        assert!(said.full && said.words.starts_with("\u{201c}codexPress Allow\u{201d} is connected"), "{}", said.words);
        // Revoke and Stop assistants: the same request, let through before, is refused after, for
        // every assistant, whoever sent it.
        let next = vec!["next".to_owned()];
        let unasked = crate::control::McpCall { tool: "next_slide".to_owned(), ..Default::default() };
        let decided = |view: &View| {
            super::super::policy::decide_at(view.switches, view.full_control(), &next, &unasked)
                .map_err(|(code, _, _)| code)
        };
        view.switches = Switches { allowed: true, screens: true };
        assert_eq!(decided(&view), Ok(super::super::policy::Kind::Live));
        assert!(!view.full_notices.is_empty() && view.take_withdrawn().is_empty());
        assert!(view.stop());
        assert!(!view.take_withdrawn().is_empty(), "the notices that said who had it are taken out");
        assert_eq!(decided(&view), Err(crate::commands::codes::Code::RefusedAssistant));
        assert!(!view.full_control() && !view.stop(), "off, and nothing more to end");
        // Given again, the assistant that was there all along is named again with its next
        // request: it says hello only once.
        assert_eq!(view.heard_from(None), None, "nothing while it is off");
        view.give_full_control();
        let said = view.heard_from(None).expect("named again");
        assert!(said.full && said.words.contains("\u{201c}claude-code\u{201d}"), "{}", said.words);
        // With nobody named, it still says an assistant has it.
        let mut view = View::default();
        view.give_full_control();
        let said = view.heard_from(None).expect("unnamed");
        assert!(said.full && said.words.starts_with("An AI assistant has full control"));
        // No more than a few are kept by name, however many names one program makes up.
        for n in 0..100 {
            view.heard_from(Some(&format!("made-up-{n}")));
        }
        assert!(view.heard.len() <= MOST_HEARD);
    }

    /// Under Full control each session is named once, and a second session under a name already
    /// named is said as another, so the person sees how many hold it; below it, a name once.
    #[test]
    fn each_session_with_full_control_is_named_and_a_second_one_is_said_as_another() {
        let who = |id: &str, name: &str| Who {
            kind: super::super::grant::WhoKind::Assistant,
            id: id.to_owned(),
            client: super::super::shown_tool(name),
        };
        let mut view = View::default();
        assert_eq!(view.heard_from_session(&who("a0", "")), None, "below Full control, no name says nothing");
        let said = view.heard_from_session(&who("a1", "claude-code")).expect("named");
        assert!(!said.full && said.words.contains("connected to SoftPresenter as an AI assistant"), "{}", said.words);
        assert_eq!(view.heard_from_session(&who("a2", "claude-code")), None, "below Full control, a name once");
        view.give_full_control();
        let said = view.heard_from_session(&who("a1", "claude-code")).expect("named with full control");
        assert!(said.full && said.words.starts_with("\u{201c}claude-code\u{201d} is connected"), "{}", said.words);
        assert_eq!(view.heard_from_session(&who("a1", "claude-code")), None, "once");
        let said = view.heard_from_session(&who("a2", "claude-code")).expect("another");
        assert!(
            said.full && said.words.starts_with("Another session of \u{201c}claude-code\u{201d}"),
            "{}",
            said.words
        );
        let said = view.heard_from_session(&who("a3", "")).expect("unnamed");
        assert!(said.words.starts_with("Another AI assistant session"), "{}", said.words);
        // Each is a warning Stop takes out; given again, each is named again.
        assert_eq!(view.full_notices.len(), 3);
        view.stop();
        assert_eq!(view.take_withdrawn().len(), 3);
        view.give_full_control();
        let said = view.heard_from_session(&who("a1", "claude-code")).expect("named again");
        assert!(said.words.starts_with("\u{201c}claude-code\u{201d} is connected"), "{}", said.words);
        for n in 0..200 {
            view.heard_from_session(&who(&format!("s{n}"), "x"));
        }
        assert!(view.told_sessions.len() <= MOST_TOLD);
    }

    /// A session lasts only as long as the level it was made at: choosing Full control ends the
    /// ones made before (each says hello again, and is named as it does), and leaving it, by
    /// another choice or Stop assistants, ends the ones made under it.
    #[test]
    fn every_session_ends_when_full_control_is_chosen_or_left() {
        let now = Instant::now();
        let mut view = View { switches: Switches { allowed: true, screens: false }, ..View::default() };
        let (before, _) = view.hello("claude-code", now).unwrap();
        assert!(view.session(Some(before.as_str()), now).is_some());
        view.give_full_control();
        assert_eq!(view.session(Some(before.as_str()), now), None, "ended as Full control was chosen");
        assert!(view.admit(before.as_str(), &["status".to_owned()], false, true, now).is_err());
        let (under, _) = view.hello("claude-code", now).unwrap();
        assert!(view.admit(under.as_str(), &["status".to_owned()], false, true, now).is_ok());
        view.stop();
        assert_eq!(view.session(Some(under.as_str()), now), None, "ended as Full control was left");
        assert!(view.sessions(now).is_empty());
    }

    /// Hold is the computer's: on and off, and said once each.
    #[test]
    fn hold_refuses_changes_to_the_screens_until_released() {
        let mut view = View::default();
        let now = Instant::now();
        assert!(view.hold_refusal().is_none() && view.held_since().is_none());
        assert!(view.set_hold(true, now));
        assert!(!view.set_hold(true, now), "on already");
        assert_eq!(view.hold_refusal().map(|refusal| refusal.code), Some(crate::commands::codes::Code::Held));
        assert_eq!(view.held_since(), Some(now));
        // Stop assistants leaves Hold as it is: it is the operator's, until released.
        view.stop();
        assert!(view.hold_refusal().is_some());
        assert!(view.set_hold(false, now));
        assert!(!view.set_hold(false, now));
        assert!(view.hold_refusal().is_none());
    }

    #[test]
    fn the_page_shows_the_four_choices_and_a_tile_for_each_company() {
        let ctx = crate::studio::tests::styled();
        let mut view = in_view(&ctx);
        let drawn = crate::studio::tests::drawn(&ctx, vec![], |ui| page(ui, &mut view));
        for words in [
            "Off",
            "Prepare",
            "Prepare and run the screens",
            "Full control",
            "WITH PREPARE IT CAN",
            "Claude",
            "ChatGPT",
            "Grok",
            "Gemini",
        ] {
            assert!(crate::studio::tests::place_of(&drawn, words).is_some(), "{words}");
        }
        drawn.drop_without_applying_deltas();
    }

    #[test]
    fn a_tiles_keys_are_as_wide_as_their_words_and_share_a_row_where_they_fit() {
        let ctx = crate::studio::tests::styled();
        let look = |keys: Vec<(Click, &'static str)>, get_claude_code| TileLook {
            name: "Claude".to_owned(),
            company: Some(Company::Claude),
            state: (Tone::Plain, String::new()),
            added: false,
            keys,
            copied: false,
            get_claude_code,
        };
        let mut checked = false;
        ctx.run_ui(egui::RawInput::default(), |ui| {
            let add = parts::key_size(ui, "Add").x;
            assert!(add < parts::key_size(ui, "Replace").x, "Add is as wide as its own word");
            // Add and Copy setup side by side where they fit; narrower, one above the other.
            let both = add + KEYS_BETWEEN + copy_width(ui);
            let rows = tile_keys(ui, &look(vec![(Click::Add, "Add")], false), both);
            assert_eq!(rows.len(), 1, "{rows:?}");
            assert_eq!(rows[0][0].2, add);
            assert_eq!(tile_keys(ui, &look(vec![(Click::Add, "Add")], false), both - 1.0).len(), 2);
            // A tile at 1100 has 152 inside, where the design has them side by side. The design
            // is drawn in the Mac's face; a wider one (Linux's) puts them one above the other.
            if cfg!(target_os = "macos") {
                assert!(both <= 152.0, "Add and Copy setup take {both}");
            }
            // Remove alone where it applies, and Get Claude Code ↗ a key of its own after Copy setup.
            let rows = tile_keys(ui, &look(vec![(Click::Remove, "Remove")], true), 152.0);
            let words: Vec<&str> = rows.iter().flatten().map(|(_, words, _)| words.as_str()).collect();
            assert_eq!(words, ["Remove", "Copy setup", "Get Claude Code \u{2197}"]);
            // No key is wider than the tile, in Spanish too (Get Claude Code takes its short form).
            let spanish = crate::i18n::with_language(crate::i18n::Language::Spanish, || {
                tile_keys(ui, &look(vec![(Click::Add, "A\u{f1}adir")], true), 152.0)
            });
            for (_, words, wide) in spanish.iter().flatten() {
                assert!(*wide <= 152.0, "{words} is {wide} wide");
            }
            checked = true;
        })
        .drop_without_applying_deltas();
        assert!(checked);
    }

    #[test]
    fn the_lines_to_copy_name_the_program_safely() {
        let plain = Path::new("/Users/someone/.local/bin/sp");
        assert_eq!(
            claude_code_line(plain, false),
            "claude mcp add --scope user softpresenter -- /Users/someone/.local/bin/sp mcp"
        );
        let spaced = Path::new("/Applications/Soft Presenter.app/Contents/MacOS/softpresenter");
        assert_eq!(
            claude_code_line(spaced, false),
            "claude mcp add --scope user softpresenter -- '/Applications/Soft Presenter.app/Contents/MacOS/softpresenter' mcp"
        );
        let quote = Path::new("/tmp/it's/sp");
        assert_eq!(
            claude_code_line(quote, false),
            "claude mcp add --scope user softpresenter -- '/tmp/it'\\''s/sp' mcp"
        );
        let windows = Path::new(r"C:\Program Files\SoftPresenter\SoftPresenter.exe");
        assert_eq!(
            claude_code_line(windows, true),
            r#"claude mcp add --scope user softpresenter -- "C:\Program Files\SoftPresenter\SoftPresenter.exe" mcp"#
        );
        // The settings are JSON (and TOML) whatever the path holds.
        let config = claude_desktop_config(Path::new("C:\\a \"b\"\\sp.exe"));
        let read: serde_json::Value = serde_json::from_str(&config).unwrap();
        assert_eq!(read["mcpServers"]["softpresenter"]["command"], "C:\\a \"b\"\\sp.exe");
        assert_eq!(read["mcpServers"]["softpresenter"]["args"], serde_json::json!(["mcp"]));
        assert_eq!(
            toml_config(Path::new("C:\\a \"b\"\\sp.exe")),
            "[mcp_servers.softpresenter]\ncommand = \"C:\\\\a \\\"b\\\"\\\\sp.exe\"\nargs = [\"mcp\"]"
        );
    }
}
