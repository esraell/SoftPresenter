//! `sp agents …`: the AI assistants' own commands, at the computer only (reach `Computer` in the
//! catalog: no page, device or assistant may send them, at any level). What is going on
//! (`agents`, `agents status`), Hold (`agents hold on|off`), Live lock (`agents live-lock on|off`:
//! each change an assistant makes that Hold refuses waits on a yes in the window, `mcp::confirm`),
//! Stop assistants (`agents stop`), and undoing one assistant session's changes (`agents undo
//! SESSION`). `agents log` is answered by
//! `sp` itself, from the data folder, without the app (`mcp::audit`).
//!
//! Undo by session walks the one history (`ShowHistory`) newest first and takes back, as one
//! step, each change the session made, until it meets one that someone else changed the same
//! kind of thing after (a person, a page or another session): it stops there, so nothing they did
//! is undone or lost. Only what the history keeps can be taken back: songs, and what `removed`
//! keeps (deletions, objects, a prop's picture, the Backdrop). Settings, screen setup and new
//! things an assistant made aren't in it.

use std::time::Instant;

use serde_json::json;

use crate::commands::codes::Code;
use crate::control::Reply;

/// The words `agents` takes.
pub const USAGE: &str =
    "agents [status] | agents hold on|off | agents live-lock on|off | agents stop | agents undo SESSION | agents log";

/// The fewest characters of a session's id that name it in `agents undo`.
const SHORTEST_ID: usize = 4;

/// A refusal with data.
fn refused_with(code: Code, text: impl Into<String>, data: serde_json::Value) -> Reply {
    Reply { data, ..Reply::refused(code, text) }
}

impl crate::App {
    /// `agents …`, at the computer.
    pub(crate) fn ctl_agents(&mut self, args: &[String]) -> Result<Reply, String> {
        let word = args.get(1).map(|word| word.to_lowercase()).unwrap_or_default();
        let rest = args.get(2..).unwrap_or_default();
        match (word.as_str(), rest) {
            ("" | "status", []) => self.agents_status(),
            ("hold", [on]) if on.eq_ignore_ascii_case("on") || on.eq_ignore_ascii_case("off") => {
                self.agents_hold(on.eq_ignore_ascii_case("on"))
            }
            ("live-lock", [on]) if on.eq_ignore_ascii_case("on") || on.eq_ignore_ascii_case("off") => {
                self.agents_live_lock(on.eq_ignore_ascii_case("on"))
            }
            ("stop", []) => self.agents_stop(),
            ("undo", [session]) => self.agents_undo(session),
            ("log", _) => Err("sp agents log reads the assistants' log at the computer, without the app.".to_owned()),
            _ => Err(USAGE.to_owned()),
        }
    }

    /// `agents status`: the level, Hold, the sessions held now (each with the time it has left),
    /// and the sessions whose changes the history keeps, to undo.
    fn agents_status(&mut self) -> Result<Reply, String> {
        let now = Instant::now();
        let view = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state.mcp;
        let (level, held, sessions) = (view.level_word(), view.held_since().is_some(), view.sessions(now));
        let live_lock = view.live_lock();
        let kept = self.history.sessions();
        let mut lines = vec![
            format!("AI assistants: {}.", level_words(level)),
            if held {
                "Hold is on: AI assistants can't change anything people see, or delete anything (sp agents hold off)."
                    .to_owned()
            } else {
                "Hold is off.".to_owned()
            },
            if live_lock {
                "Live lock is on: each change an AI assistant makes to what is on the screens waits on a yes in the window (sp agents live-lock off).".to_owned()
            } else {
                "Live lock is off.".to_owned()
            },
        ];
        if sessions.is_empty() {
            lines.push("No assistant session now.".to_owned());
        } else {
            lines.push("Sessions now:".to_owned());
            for holder in &sessions {
                let minutes = holder.left.as_secs().div_ceil(60);
                lines.push(format!("  {}  {}  ({minutes} min left)", holder.who.id, holder.who.client));
            }
        }
        if !kept.is_empty() {
            lines.push("Changes in the history, by session (sp agents undo SESSION):".to_owned());
            for (id, name, steps) in &kept {
                let said = if *steps == 1 { "1 change".to_owned() } else { format!("{steps} changes") };
                lines.push(format!("  {id}  {name}  {said}"));
            }
        }
        let data = json!({
            "level": level,
            "hold": held,
            "live_lock": live_lock,
            "sessions": sessions.iter().map(|holder| json!({
                "id": holder.who.id,
                "kind": holder.who.kind,
                "name": holder.who.client,
                "left_s": holder.left.as_secs(),
            })).collect::<Vec<_>>(),
            "history": kept.iter().map(|(id, name, steps)| json!({"session": id, "name": name, "steps": steps})).collect::<Vec<_>>(),
        });
        Ok(Reply::with(lines.join("\n"), data))
    }

    /// `agents hold on|off`.
    fn agents_hold(&mut self, on: bool) -> Result<Reply, String> {
        let running = self.running.as_mut().ok_or("The app isn't ready.")?;
        let changed = running.home_state.mcp.set_hold(on, Instant::now());
        running.home_window.request_redraw();
        let text = match (on, changed) {
            (true, true) => {
                "AI assistants are on hold: they can't change anything people see, or delete anything, until sp agents hold off. Reading goes on, and so does editing what isn't on the screens."
            }
            (true, false) => "AI assistants are on hold already.",
            (false, true) => {
                "Hold is off: AI assistants may change what is on the screens again, as their level allows."
            }
            (false, false) => "AI assistants weren't on hold.",
        };
        Ok(Reply::with(text, json!({"hold": on, "changed": changed})))
    }

    /// `agents live-lock on|off`: whether each change an assistant makes that Hold refuses (to
    /// what is up, a deletion, a screen's setup) waits on the person's yes in the window. Turned
    /// off, the questions it asked end.
    fn agents_live_lock(&mut self, on: bool) -> Result<Reply, String> {
        let running = self.running.as_mut().ok_or("The app isn't ready.")?;
        let state = &mut running.home_state;
        let changed = state.mcp.set_live_lock(on);
        for number in state.mcp.take_ended_asks(Instant::now()) {
            state.notices.settle(crate::outside::Waiting::Agent(number));
        }
        running.home_window.request_redraw();
        let text = match (on, changed) {
            (true, true) => {
                "Live lock is on: each change an AI assistant makes to what is on the screens (go, next, clear, show, delete, a screen's setup) waits on a yes in SoftPresenter's window, until sp agents live-lock off."
            }
            (true, false) => "Live lock is on already.",
            (false, true) => "Live lock is off: AI assistants change what is on the screens as their level allows.",
            (false, false) => "Live lock wasn't on.",
        };
        Ok(Reply::with(text, json!({"live_lock": on, "changed": changed})))
    }

    /// `agents stop`: what the top bar's Stop assistants key does.
    fn agents_stop(&mut self) -> Result<Reply, String> {
        let running = self.running.as_mut().ok_or("The app isn't ready.")?;
        let state = &mut running.home_state;
        let ended = state.mcp.stop();
        // The questions assistants asked end with it, and come out of the window's list, with the
        // notices that said who had full control.
        for number in state.mcp.take_ended_asks(Instant::now()) {
            state.notices.settle(crate::outside::Waiting::Agent(number));
        }
        for words in state.mcp.take_withdrawn() {
            state.notices.withdraw_warning(&words);
        }
        running.home_window.request_redraw();
        let text = if ended {
            "Full control ended for every AI assistant; the level is back to the one chosen before it."
        } else {
            "No AI assistant had full control. Every assistant session was ended; each says hello again."
        };
        Ok(Reply::with(text, json!({"ended": ended})))
    }

    /// `agents undo SESSION`: takes back the session's changes, newest first, as far as nobody
    /// else changed the same things after them.
    fn agents_undo(&mut self, typed: &str) -> Result<Reply, String> {
        if self.song_editing() {
            return Ok(Reply::refused(
                Code::EditingAtComputer,
                "A song is open in the Edit view: close it, then undo the assistant's changes.",
            ));
        }
        self.keep_removed();
        let session = match pick_session(&self.history.sessions(), typed) {
            Picked::One(session) => session,
            Picked::None => {
                return Ok(Reply::refused(
                    Code::NotFound,
                    format!("The history keeps no change by an assistant session {typed}. See: sp agents status"),
                ));
            }
            Picked::Many(ids) => {
                let text = format!("More than one session's id starts {typed}: {}.", ids.join(", "));
                return Ok(refused_with(Code::Ambiguous, text, json!({"candidates": ids})));
            }
        };
        Ok(self.undo_session(&session, usize::MAX))
    }

    /// An AI assistant's own `undo` (under Full control, the one level that lets it send one):
    /// its session's newest change, by the rules of `agents undo` (none taken where someone else
    /// changed the same kind of thing after it), never the newest change whoever made it, as
    /// `sp undo` takes: a person's edit, or what the person undid, stays as it is. A request that
    /// names no session has no changes of its own to take back.
    pub(crate) fn assistant_undo(&mut self, session: Option<&str>) -> Reply {
        if self.song_editing() {
            return Reply::refused(
                Code::EditingAtComputer,
                "A song is open in the Edit view at the computer: Undo there is the person's.",
            );
        }
        self.keep_removed();
        match session.filter(|id| !id.is_empty()) {
            Some(session) => self.undo_session(session, 1),
            None => Reply::refused(Code::NothingDone, "Nothing undone: this request names no session of its own."),
        }
    }

    /// What an assistant's own `undo` would take back now, for its dry run: its newest change, or
    /// the refusal it would get. Nothing is taken back.
    pub(crate) fn assistant_undo_foreseen(&mut self, session: Option<&str>) -> Result<String, Reply> {
        if self.song_editing() {
            return Err(Reply::refused(
                Code::EditingAtComputer,
                "A song is open in the Edit view at the computer: Undo there is the person's.",
            ));
        }
        self.keep_removed();
        let presentations: Vec<_> = self.show.presentations().iter().map(|song| song.id).collect();
        let session = session.unwrap_or_default();
        let plan = self.history.plan_undo_by(session, |index| presentations.get(index).copied());
        let step = plan.take.first().and_then(|when| self.history.undo.iter().find(|(_, at, _)| at == when));
        if let Some((step, _, _)) = step {
            if let crate::ShowStep::Removed(removed) = step
                && let Err(why) = self.undo_leaves_open(removed, false)
            {
                return Err(Reply::refused(Code::EditingAtComputer, why));
            }
            return Ok(self.undo_label(step));
        }
        Err(Reply::refused(
            Code::NothingDone,
            match plan.stopped {
                Some(at) => format!(
                    "Undo would stop at {at}: someone else changed the same kind of thing since, so it and older changes stay."
                ),
                None => "There is nothing to undo: the history keeps no change by this session.".to_owned(),
            },
        ))
    }

    /// What an assistant's own `undo` would take back now, for the question Live lock asks: in the
    /// window's language, and which step of the history it is; or the refusal it would get.
    pub(crate) fn assistant_undo_asked(&self, session: Option<&str>) -> Result<(String, String), Reply> {
        let refused = |text: &str| Err(Reply::refused(Code::NothingDone, text));
        let presentations: Vec<_> = self.show.presentations().iter().map(|song| song.id).collect();
        let plan = self.history.plan_undo_by(session.unwrap_or_default(), |index| presentations.get(index).copied());
        let step = plan.take.first().and_then(|when| self.history.undo.iter().find(|(_, at, _)| at == when));
        let Some((step, when, _)) = step else {
            return refused(
                "There is nothing to undo: the history keeps no change by this session that is still its own to take back.",
            );
        };
        let what = match step {
            crate::ShowStep::Song(index, kept) => {
                let now = self.show.presentations().get(*index);
                let slides = now.map(|now| crate::control::changed_slides(now, kept)).unwrap_or_default();
                format!(
                    "{}{slides}",
                    crate::i18n::tf("notices.undo.song", "a change to {title}", &[("title", &kept.title)])
                )
            }
            crate::ShowStep::Removed(removed) => removed.label(),
        };
        Ok((what, format!("{when:?}")))
    }

    /// A step of the history as undoing it now says it, in English: the song and which of its
    /// slides go back ("a change to River, slide 2"), or what was deleted.
    fn undo_label(&self, step: &crate::ShowStep) -> String {
        let label = label_of(step);
        let crate::ShowStep::Song(index, kept) = step else { return label };
        let Some(now) = self.show.presentations().get(*index) else { return label };
        let slides =
            crate::i18n::with_language(crate::i18n::Language::English, || crate::control::changed_slides(now, kept));
        let title = crate::i18n::with_language(crate::i18n::Language::English, || {
            crate::i18n::tf("notices.undo.song", "a change to {title}", &[("title", &now.title)])
        });
        match (slides.is_empty(), now.title == kept.title) {
            (false, _) => format!("{title}{slides}"),
            (true, false) => format!("{title}, its title (\u{201c}{}\u{201d} again)", kept.title),
            (true, true) => format!("{title}, its settings"),
        }
    }

    /// Takes back at most `most` of `session`'s changes, newest first, and says which.
    fn undo_session(&mut self, session: &str, most: usize) -> Reply {
        let presentations: Vec<_> = self.show.presentations().iter().map(|song| song.id).collect();
        let mut plan = self.history.plan_undo_by(session, |index| presentations.get(index).copied());
        // Where the plan stopped is said only when it was reached.
        if plan.take.len() > most {
            plan.take.truncate(most);
            plan.stopped = None;
        }
        let mut undone = Vec::new();
        // Where it stopped, and why when the step itself couldn't be taken back (else: someone
        // else changed the same kind of thing after it).
        let (mut stopped, mut why) = (plan.stopped.clone(), None);
        let (mut taken, mut code) = (false, Code::NothingDone);
        for when in plan.take {
            let Some(back) = self.history.lift(when) else { break };
            let label = self.history.undo.last().map(|(step, _, _)| self.undo_label(step)).unwrap_or_default();
            // Not taken when it would delete what is open in the editor.
            if let Some(crate::ShowStep::Removed(step)) = self.history.undo.last().map(|(step, _, _)| step)
                && let Err(said) = self.undo_leaves_open(step, false)
            {
                self.history.put_back(back);
                (stopped, why, code) = (Some(label), Some(said), Code::EditingAtComputer);
                break;
            }
            match self.step_show(false, true) {
                Some(Ok(())) => {
                    taken = true;
                    undone.push(label);
                }
                // Taken all the same, as Undo takes a step it can't carry out.
                Some(Err(said)) => {
                    taken = true;
                    (stopped, why) = (Some(label), Some(said));
                    break;
                }
                None => {
                    self.history.put_back(back);
                    stopped = Some(label);
                    break;
                }
            }
        }
        // The history's order was changed under the steps taken; Redo would follow it no more.
        if taken {
            self.history.clear_redo();
            if let Some(running) = self.running.as_ref() {
                running.home_window.request_redraw();
            }
        }
        let reason = |at: &str| match &why {
            Some(said) => format!("{at}: {said}"),
            None => format!("{at}: someone else changed the same kind of thing since, so it and older changes stay."),
        };
        let data = json!({"session": session, "undone": undone, "stopped": stopped, "why": why});
        if undone.is_empty() {
            let text = match &stopped {
                Some(at) => format!("Nothing undone. Stopped at {}", reason(at)),
                None => "Nothing undone: the history keeps no change by that session.".to_owned(),
            };
            return refused_with(code, text, data);
        }
        let mut text = format!("Undid {} of session {session}: {}.", count(undone.len()), undone.join("; "));
        if let Some(at) = &stopped {
            text.push_str(&format!(" Stopped at {}", reason(at)));
        }
        Reply::with(text, data)
    }
}

fn level_words(level: &str) -> &'static str {
    match level {
        "full" => "full control",
        "run" => "prepare and run the screens",
        "prepare" => "prepare",
        _ => "off",
    }
}

fn count(changes: usize) -> String {
    if changes == 1 { "1 change".to_owned() } else { format!("{changes} changes") }
}

/// A session named in `agents undo`: by its whole id, or the start of one (at least
/// [`SHORTEST_ID`] characters) that names one alone.
#[derive(Debug, PartialEq, Eq)]
enum Picked {
    One(String),
    None,
    Many(Vec<String>),
}

fn pick_session(kept: &[(String, String, usize)], typed: &str) -> Picked {
    let typed = typed.trim().to_lowercase();
    if let Some((id, _, _)) = kept.iter().find(|(id, _, _)| *id == typed) {
        return Picked::One(id.clone());
    }
    if typed.chars().count() < SHORTEST_ID {
        return Picked::None;
    }
    let started: Vec<String> =
        kept.iter().filter(|(id, _, _)| id.starts_with(&typed)).map(|(id, _, _)| id.clone()).collect();
    match started.as_slice() {
        [] => Picked::None,
        [one] => Picked::One(one.clone()),
        _ => Picked::Many(started),
    }
}

/// What a step of the history changed, to tell whether a later step by someone else changed the
/// same: a song by its place, a kind of thing, or everything (an import).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Subject {
    Song(usize),
    Kind(&'static str),
    Everything,
}

impl Subject {
    fn of(step: &crate::ShowStep) -> Subject {
        match step {
            crate::ShowStep::Song(index, _) => Subject::Song(*index),
            crate::ShowStep::Removed(removed) => removed.subject().map_or(Subject::Everything, Subject::Kind),
        }
    }

    fn meets(&self, other: &Subject) -> bool {
        matches!(self, Subject::Everything) || matches!(other, Subject::Everything) || self == other
    }
}

/// The steps of one session to take back, newest first (each by when it was taken), and the
/// label of the step that stopped the walk, when one did.
#[derive(Debug, Default, PartialEq, Eq)]
struct UndoPlan {
    take: Vec<u64>,
    stopped: Option<String>,
}

/// A step lifted to the top of the history to be taken, with where it was, to put it back if it
/// isn't taken.
struct Lifted {
    at: usize,
}

impl crate::ShowHistory {
    /// The assistant sessions whose changes the history keeps: each id, the name its hello gave,
    /// and how many steps, the most recent first.
    fn sessions(&self) -> Vec<(String, String, usize)> {
        let mut kept: Vec<(String, String, usize)> = Vec::new();
        for (_, _, by) in self.undo.iter().rev() {
            let crate::By::Assistant { session, name } = by else { continue };
            if session.is_empty() {
                continue;
            }
            match kept.iter_mut().find(|(id, _, _)| id == session) {
                Some((_, _, steps)) => *steps += 1,
                None => kept.push((session.clone(), name.clone(), 1)),
            }
        }
        kept
    }

    /// Which of a session's steps to take back, newest first: each, until one whose thing
    /// someone else changed after it (or a song no longer at its place, `song_at`); the walk
    /// stops there, and that step and every older one of the session stay.
    fn plan_undo_by(&self, session: &str, song_at: impl Fn(usize) -> Option<sp_model::Uuid>) -> UndoPlan {
        let mut since: Vec<Subject> = Vec::new();
        let mut plan = UndoPlan::default();
        for (step, when, by) in self.undo.iter().rev() {
            let subject = Subject::of(step);
            if by.session() != Some(session) {
                since.push(subject);
                continue;
            }
            let moved = matches!(step, crate::ShowStep::Song(index, song) if song_at(*index) != Some(song.id));
            if moved || since.iter().any(|other| other.meets(&subject)) {
                plan.stopped = Some(label_of(step));
                break;
            }
            plan.take.push(*when);
        }
        plan
    }

    /// Lifts the step taken at `when` to the top of the history, to be undone next.
    fn lift(&mut self, when: u64) -> Option<Lifted> {
        let at = self.undo.iter().position(|(_, taken, _)| *taken == when)?;
        let step = self.undo.remove(at);
        self.undo.push(step);
        Some(Lifted { at })
    }

    /// Puts a lifted step that wasn't taken back where it was.
    fn put_back(&mut self, lifted: Lifted) {
        if let Some(step) = self.undo.pop() {
            self.undo.insert(lifted.at.min(self.undo.len()), step);
        }
    }
}

fn label_of(step: &crate::ShowStep) -> String {
    match step {
        crate::ShowStep::Song(_, song) => crate::i18n::with_language(crate::i18n::Language::English, || {
            crate::i18n::tf("notices.undo.song", "a change to {title}", &[("title", &song.title)])
        }),
        crate::ShowStep::Removed(removed) => {
            crate::i18n::with_language(crate::i18n::Language::English, || removed.label())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::removed::Removed;
    use crate::{By, ShowHistory, ShowStep};

    fn agent(session: &str) -> By {
        By::Assistant { session: session.to_owned(), name: "Claude Code".to_owned() }
    }

    fn song(title: &str) -> Arc<sp_model::Presentation> {
        Arc::new(crate::deck::presentation(title.to_owned(), Vec::new()))
    }

    fn timer(name: &str) -> Removed {
        Removed::Timer { at: 0, timer: crate::timers::Timer::new(name.to_owned()) }
    }

    fn message(name: &str) -> Removed {
        Removed::Message { at: 0, message: crate::messages::Message::new(name.to_owned()) }
    }

    /// A history with these steps, oldest first, each by its maker.
    fn history(steps: Vec<(ShowStep, By)>) -> ShowHistory {
        let mut history = ShowHistory::default();
        for (step, by) in steps {
            history.by = by;
            history.keep(step);
        }
        history.by = By::Computer;
        history
    }

    fn ids(songs: &[&Arc<sp_model::Presentation>]) -> impl Fn(usize) -> Option<sp_model::Uuid> {
        let ids: Vec<_> = songs.iter().map(|song| song.id).collect();
        move |index| ids.get(index).copied()
    }

    #[test]
    fn a_session_is_named_by_its_whole_id_or_a_start_that_names_it_alone() {
        let kept = vec![
            ("0a1b2c3d4e5f6071".to_owned(), "A".to_owned(), 2),
            ("0a1bffff00001111".to_owned(), "B".to_owned(), 1),
            ("9e8d7c6b5a493827".to_owned(), "C".to_owned(), 1),
        ];
        assert_eq!(pick_session(&kept, "0a1b2c3d4e5f6071"), Picked::One("0a1b2c3d4e5f6071".to_owned()));
        assert_eq!(pick_session(&kept, "9E8D"), Picked::One("9e8d7c6b5a493827".to_owned()));
        assert_eq!(pick_session(&kept, "0a1b2"), Picked::One("0a1b2c3d4e5f6071".to_owned()));
        assert!(matches!(pick_session(&kept, "0a1b"), Picked::Many(ids) if ids.len() == 2));
        assert_eq!(pick_session(&kept, "9e8"), Picked::None, "too short to name one");
        assert_eq!(pick_session(&kept, "ffff"), Picked::None);
    }

    /// Only the session's own steps are taken, newest first; a person's and another session's
    /// changes to other things stay, and the sessions are listed with their counts.
    #[test]
    fn only_the_sessions_own_steps_are_taken() {
        let (river, hymn) = (song("River"), song("Hymn"));
        let history = history(vec![
            (ShowStep::Song(0, river.clone()), agent("aaaa000000000001")),
            (ShowStep::Removed(Box::new(timer("Sermon"))), By::Computer),
            (ShowStep::Removed(Box::new(message("Parking"))), agent("aaaa000000000001")),
            (ShowStep::Song(1, hymn.clone()), agent("bbbb000000000002")),
            (ShowStep::Song(0, river.clone()), agent("aaaa000000000001")),
        ]);
        assert_eq!(
            history.sessions(),
            vec![
                ("aaaa000000000001".to_owned(), "Claude Code".to_owned(), 3),
                ("bbbb000000000002".to_owned(), "Claude Code".to_owned(), 1)
            ]
        );
        let plan = history.plan_undo_by("aaaa000000000001", ids(&[&river, &hymn]));
        assert_eq!(plan, UndoPlan { take: vec![4, 2, 0], stopped: None });
        let plan = history.plan_undo_by("bbbb000000000002", ids(&[&river, &hymn]));
        assert_eq!(plan, UndoPlan { take: vec![3], stopped: None });
        assert_eq!(history.plan_undo_by("cccc000000000003", ids(&[&river, &hymn])), UndoPlan::default());
    }

    /// The walk stops at the first of the session's steps whose thing someone else changed
    /// after it: that one and older ones stay.
    #[test]
    fn it_stops_where_someone_else_changed_the_same_thing_after() {
        let (river, hymn) = (song("River"), song("Hymn"));
        let history = history(vec![
            (ShowStep::Song(1, hymn.clone()), agent("aaaa000000000001")),
            (ShowStep::Song(0, river.clone()), agent("aaaa000000000001")),
            (ShowStep::Song(0, river.clone()), By::Page("Phone".to_owned())),
            (ShowStep::Removed(Box::new(timer("Sermon"))), agent("aaaa000000000001")),
        ]);
        let plan = history.plan_undo_by("aaaa000000000001", ids(&[&river, &hymn]));
        assert_eq!(plan.take, vec![3]);
        assert_eq!(plan.stopped.as_deref(), Some("a change to River"));
        // Another session is someone else too, and an import changes everything.
        let history = self::history(vec![
            (ShowStep::Removed(Box::new(timer("Walk-in"))), agent("aaaa000000000001")),
            (ShowStep::Removed(Box::new(timer("Sermon"))), agent("bbbb000000000002")),
        ]);
        let plan = history.plan_undo_by("aaaa000000000001", ids(&[]));
        assert!(plan.take.is_empty() && plan.stopped.is_some(), "{plan:?}");
        let history = self::history(vec![
            (ShowStep::Song(0, river.clone()), agent("aaaa000000000001")),
            (
                ShowStep::Removed(Box::new(Removed::Import(Box::new(crate::file_import::Added::AllSongs(vec![1]))))),
                By::Computer,
            ),
        ]);
        let plan = history.plan_undo_by("aaaa000000000001", ids(&[&river]));
        assert!(plan.take.is_empty() && plan.stopped.is_some(), "{plan:?}");
    }

    /// A song that is no longer at the place the step kept (deleted, and another in its place)
    /// stops the walk too: the step would change the wrong song.
    #[test]
    fn a_song_no_longer_at_its_place_stops_it() {
        let (river, hymn) = (song("River"), song("Hymn"));
        let history = history(vec![(ShowStep::Song(0, river.clone()), agent("aaaa000000000001"))]);
        let plan = history.plan_undo_by("aaaa000000000001", ids(&[&hymn]));
        assert!(plan.take.is_empty());
        assert_eq!(plan.stopped.as_deref(), Some("a change to River"));
    }

    /// A step lifted to the top to be taken, and not taken, goes back where it was.
    #[test]
    fn a_lifted_step_goes_back_where_it_was() {
        let mut history = history(vec![
            (ShowStep::Removed(Box::new(timer("A"))), agent("aaaa000000000001")),
            (ShowStep::Removed(Box::new(message("B"))), By::Computer),
        ]);
        let lifted = history.lift(0).expect("there");
        assert_eq!(history.undo.iter().map(|(_, when, _)| *when).collect::<Vec<_>>(), vec![1, 0]);
        history.put_back(lifted);
        assert_eq!(history.undo.iter().map(|(_, when, _)| *when).collect::<Vec<_>>(), vec![0, 1]);
        assert!(history.lift(7).is_none());
    }

    /// A change is folded into the step before it only when the same maker made that step: a
    /// person's drag never joins an assistant's step, to be undone with it.
    #[test]
    fn a_change_is_folded_only_into_its_own_makers_step() {
        let mut history = history(vec![(ShowStep::Song(0, song("River")), agent("aaaa000000000001"))]);
        assert_eq!(history.peek_own(), None, "the window's change is the computer's");
        history.by = agent("aaaa000000000001");
        assert_eq!(history.peek_own(), Some(0));
        history.by = agent("bbbb000000000002");
        assert_eq!(history.peek_own(), None, "another session's");
        let history = self::history(vec![(ShowStep::Removed(Box::new(timer("A"))), By::Computer)]);
        assert_eq!(history.peek_own(), None, "not a song's step");
    }

    /// A request that named no session is no session's: never listed, never undone by one.
    #[test]
    fn a_step_by_no_session_is_nobodys() {
        let history = history(vec![(ShowStep::Removed(Box::new(timer("A"))), agent(""))]);
        assert!(history.sessions().is_empty());
        assert_eq!(By::Assistant { session: String::new(), name: String::new() }.session(), None);
        assert_eq!(agent("aaaa000000000001").session(), Some("aaaa000000000001"));
    }
}
