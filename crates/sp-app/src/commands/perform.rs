//! Commands carried out in two halves, which their row names (`Spec::run`): a plan, then that
//! plan carried out.
//!
//! The plan finds what the command would change, from the app as it is, and changes nothing:
//! which playlist, which items, where to. It says so in words for a person ([`Plan::words`])
//! and as data for a program ([`Plan::data`]), and keeps what it was found against. Carrying it
//! out ([`Run::apply`]) changes only what the plan found, and refuses it (`changed`) when any of
//! that has moved since, rather than changing whatever is at the same places now.
//!
//! [`App::perform`] is how a row on plan and apply is carried out, whoever sends it.
//! `control()`, which `sp`, the remote pages, the Stream Deck and the assistants all reach,
//! hands every such row to it ([`planned`]), and no handler of their words has an arm for it,
//! so it can't keep an old way as well. A dry run of such a row answers from its plan
//! (`control::dry`), with the refusals the real call gives.
//!
//! An area plugs in with a [`Run`] on each of its rows and a variant of [`Step`] for its plans.
//! The rows on plan and apply, and those not yet, are counted by the test below.

use serde_json::Value;

use super::resolve::{Parsed, resolve};
use crate::By;
use crate::control::Reply;

/// A row's two halves.
#[derive(Clone, Copy)]
pub struct Run {
    /// What the command would change, found from the app as it is; nothing is changed. A
    /// refusal is the one the command always gave, with its code.
    pub plan: fn(&crate::App, &Parsed) -> Result<Plan, Refusal>,
    /// The plan carried out, as sent by `By`, and its reply; refused when what it was found
    /// against has moved since.
    pub apply: fn(&mut crate::App, Plan, &By) -> Outcome,
}

impl std::fmt::Debug for Run {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Run")
    }
}

/// What a command would change, all of it found.
#[derive(Clone, Debug)]
pub struct Plan {
    /// The row it was made for.
    pub id: &'static str,
    /// The change, in its area's own terms.
    pub step: Step,
}

/// A plan's change, by area.
#[derive(Clone, Debug)]
pub enum Step {
    Playlist(super::playlists::Planned),
}

impl Plan {
    /// What it would do, in words for a person, in the language words are being made in (a
    /// page's; `sp` has them in English): "Remove 2 items from Sunday: Amazing Grace, How Great."
    pub fn words(&self) -> String {
        match &self.step {
            Step::Playlist(planned) => planned.words(),
        }
    }

    /// The same for a program: what it acts on, and in `changed` each thing it would make,
    /// change or remove, as the real call's reply names them.
    pub fn data(&self) -> Value {
        match &self.step {
            Step::Playlist(planned) => planned.data(),
        }
    }
}

/// A command refused with nothing changed: its reply, with its code (`not_found`, `ambiguous`,
/// `usage`, `changed`, `failed`), as the real call gives it.
#[derive(Clone, Debug)]
pub struct Refusal(pub Reply);

impl Refusal {
    /// A refusal in words, as a handler gives it: with the code its finding noted, else `usage`
    /// for the command's usage line, else `failed` (`control::refusal_of`).
    pub fn of(text: String, command: &str) -> Refusal {
        Refusal(crate::control::refusal_of(text, command))
    }
}

/// A plan carried out: its reply, or its refusal.
pub type Outcome = Result<Reply, Refusal>;

/// The row these words are, when it is on plan and apply, read as `control()` reads them: a
/// playlist order sent last (`--rev REV`, `control::playlist_order_words`), which `control()`
/// checks before it carries anything out, is taken off. `typed` keeps the words as sent.
pub(crate) fn planned(sent: &[String]) -> Option<Parsed> {
    let (words, _) = crate::control::playlist_order_words(sent);
    let mut parsed = resolve(words).filter(|parsed| parsed.spec.run.is_some())?;
    parsed.typed = sent.to_vec();
    Some(parsed)
}

impl crate::App {
    /// Carries out a row on plan and apply (`id`, its words in `parsed`): its plan, then that
    /// plan, as sent by `by`, which the history keeps with what it changes so it is undone as
    /// that sender's. Its reply, or the refusal of either half. `control()` calls it for every
    /// such row, with the sender its caller has set, and goes on to do what it does for every
    /// command: the revisions of what changed in the reply, and the window drawn again; its
    /// caller logs it, keeps what it took out in the history and tells the pages.
    pub(crate) fn perform(&mut self, id: &str, parsed: &Parsed, by: By) -> Reply {
        let Some(run) = parsed.spec.run.filter(|_| parsed.spec.id == id) else {
            return Reply::failed(format!("{id} isn't carried out by plan and apply."));
        };
        let plan = match (run.plan)(self, parsed) {
            Ok(plan) => plan,
            Err(Refusal(reply)) => return reply,
        };
        let sender = std::mem::replace(&mut self.history.by, by.clone());
        let outcome = (run.apply)(self, plan, &by);
        self.history.by = sender;
        outcome.unwrap_or_else(|Refusal(reply)| reply)
    }

    /// [`App::perform`] for the row `control()` found its words to be ([`planned`]), sent by
    /// whoever its caller has the history keep.
    pub(crate) fn perform_planned(&mut self, planned: Option<&Parsed>) -> Reply {
        match planned {
            Some(parsed) => self.perform(parsed.spec.id, parsed, self.history.by.clone()),
            None => Reply::failed("Nothing to carry out."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::catalog::{Access, Area, CATALOG};

    /// The rows on plan and apply, in the catalog's order.
    const ON_PLAN: &[&str] = &[
        "playlist.open",
        "playlist.add",
        "playlist.new",
        "playlist.rename",
        "playlist.delete",
        "playlist.remove",
        "playlist.move",
        "playlist.move-in-list",
        "playlist.header",
        "playlist.media",
        "playlist.media-playlist",
        "playlist.placeholder",
        "playlist.fill",
        "playlist.item-show-with",
    ];

    /// The rows that change something and aren't on plan and apply yet, by area. A row added
    /// that changes something, and isn't, raises its area's count: this test then fails until
    /// the count is raised by hand, so the gap can't grow unseen. Each area brought onto plan
    /// and apply lowers it. (Rows that only read have nothing to plan; they are counted, not
    /// held.)
    const NOT_YET: &[(Area, usize)] = &[
        (Area::Show, 29),
        (Area::Songs, 29),
        (Area::Slides, 36),
        // `playlist passage`: a passage is read through the Bible shelf, which loads each
        // Bible as it is first read (`&mut`), so a plan, which takes the app as it is, can't
        // read one yet.
        (Area::Playlists, 1),
        (Area::Media, 58),
        (Area::Themes, 18),
        (Area::Screens, 8),
        (Area::Timers, 7),
        (Area::Messages, 6),
        (Area::Props, 10),
        (Area::Macros, 8),
        (Area::Settings, 98),
        (Area::Stage, 10),
        (Area::Values, 25),
        (Area::Bible, 10),
        (Area::Import, 9),
        (Area::Updates, 5),
        (Area::Remote, 20),
    ];

    /// Which rows are on plan and apply and which aren't yet, area by area (`--nocapture`
    /// prints the table): the list above, and the counts of what isn't, held exactly.
    #[test]
    fn the_rows_on_plan_and_apply_and_those_not_yet() {
        let on: Vec<&str> = CATALOG.iter().filter(|spec| spec.run.is_some()).map(|spec| spec.id).collect();
        assert_eq!(on, ON_PLAN, "the rows on plan and apply");
        for spec in CATALOG.iter().filter(|spec| spec.run.is_some()) {
            assert_ne!(spec.access, Access::Read, "{}: a row that only reads has nothing to plan", spec.id);
        }
        let mut said = Vec::new();
        let mut table = String::from("area      on plan  not yet  reads\n");
        for (area, pinned) in NOT_YET {
            let rows: Vec<_> = CATALOG.iter().filter(|spec| spec.area == *area).collect();
            let planned = rows.iter().filter(|spec| spec.run.is_some()).count();
            let reads = rows.iter().filter(|spec| spec.access == Access::Read).count();
            let not_yet = rows.len() - planned - reads;
            table.push_str(&format!("{:<9} {planned:>7}  {not_yet:>7}  {reads:>5}\n", format!("{area:?}")));
            if not_yet != *pinned {
                said.push(format!("{area:?}: {not_yet} rows not on plan and apply, not {pinned}"));
            }
        }
        eprintln!("{table}");
        for spec in CATALOG {
            assert!(NOT_YET.iter().any(|(area, _)| *area == spec.area), "{:?} is counted", spec.area);
        }
        assert!(said.is_empty(), "{}", said.join("\n"));
    }
}
