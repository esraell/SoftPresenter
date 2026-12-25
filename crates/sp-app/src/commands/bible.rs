//! The Bible page's settings and the Bibles kept here, on plan and apply (`commands::perform`):
//! `bible rows`, `view`, `books` and `language` with what to set, `bible install` of a Bible
//! SoftPresenter offers, and `bible remove`. The passages, the page's options and installing
//! from a file aren't; `perform`'s table says why.
//!
//! Each plan reads its words as the command always did, with the same refusals, and changes
//! nothing: it reads the shelf's list (each Bible's names and language), never a Bible itself,
//! and starts no download. `bible install` is planned for a Bible offered, by its name alone, so
//! no file is ever looked for. Carrying it out is refused (`changed`) when a Bible it names
//! is no longer on the shelf. That a Bible's file can't be put in the
//! Trash is known only once it is tried.
//!
//! The words the handlers take besides a row's own (`bible books keys`, `bible language
//! english`) come through the same functions (`App::bible_look`).

use serde_json::{Value, json};

use super::codes::Code;
use super::perform::{Outcome, Plan, Refusal, Run, Step};
use super::resolve::Parsed;
use crate::bible::{OFFERED, Offered, language_name, offered_named};
use crate::control::{Reply, find};
use crate::home::{BiblePage, BibleView, BiblesRefused, BookPicker};
use crate::i18n::{t, tf};

/// The Bible rows' two halves.
pub const RUN: Run = Run { plan, apply };

/// A Bible row's plan. It names each Bible by its id: the shelf changes by itself, as a download
/// or an install ends, so where each is, and what is coming, is looked at again as the plan is
/// carried out.
#[derive(Clone, Debug)]
pub struct Planned(Change);

#[derive(Clone, Debug)]
enum Change {
    /// The Bibles the page shows, first to last: their ids, and short names.
    Rows {
        ids: Vec<String>,
        shorts: Vec<String>,
    },
    View(BibleView),
    Books(BookPicker),
    /// The language the operator reads the page in, or `None` for Auto.
    Language(Option<String>),
    /// A Bible offered, fetched in the background; `busy` when it is coming already.
    Install {
        bible: &'static Offered,
        busy: bool,
    },
    /// A Bible taken off the shelf, its file put in the Trash; done only with `--yes`.
    Remove {
        id: String,
        name: String,
        yes: bool,
    },
}

impl Planned {
    pub fn words(&self) -> String {
        match &self.0 {
            Change::Rows { shorts, .. } => tf(
                "control.plan.bible.rows",
                "Show these translations on the Bible page: {bibles}.",
                &[("bibles", &shorts.join(", "))],
            ),
            Change::View(BibleView::Page) => {
                t("control.plan.bible.view_page", "Show the chapter as a page on the Bible page.").to_owned()
            }
            Change::View(BibleView::Slides) => {
                t("control.plan.bible.view_slides", "Show the passage's slides on the Bible page.").to_owned()
            }
            Change::Books(BookPicker::Keypad) => {
                t("control.plan.bible.books_keypad", "Offer the books of the Bible as a keypad.").to_owned()
            }
            Change::Books(BookPicker::Lists) => {
                t("control.plan.bible.books_lists", "Offer the books of the Bible as lists.").to_owned()
            }
            Change::Language(Some(language)) => tf(
                "control.plan.bible.language",
                "Read the Bible page in {language}; the slides stay as they are.",
                &[("language", &language_name(language))],
            ),
            Change::Language(None) => t(
                "control.plan.bible.language_auto",
                "Read the Bible page in the language typed; the slides stay as they are.",
            )
            .to_owned(),
            Change::Install { bible, busy: false } => {
                tf("control.plan.bible.install", "Download and install the {bible}.", &[("bible", bible.name)])
            }
            Change::Install { bible, busy: true } => tf(
                "control.plan.bible.installing",
                "The {bible} is downloading already; change nothing.",
                &[("bible", bible.name)],
            ),
            Change::Remove { name, .. } => {
                tf("control.plan.bible.remove", "Remove the {bible}; its file goes to the Trash.", &[("bible", name)])
            }
        }
    }

    /// What is done (`does`), with what is set: the `bibles` shown, by their short names, the
    /// `view`, the `books`, or the `language` (null for Auto); or the `bible` installed or
    /// removed (its `name`, and `short` or `id`); for one to remove, whether `--yes` was given
    /// (`yes`), without which the real call refuses.
    pub fn data(&self) -> Value {
        match &self.0 {
            Change::Rows { shorts, .. } => json!({"does": "rows", "bibles": shorts}),
            Change::View(view) => {
                json!({"does": "view", "view": if *view == BibleView::Page { "page" } else { "slides" }})
            }
            Change::Books(books) => {
                json!({"does": "books", "books": if *books == BookPicker::Keypad { "keypad" } else { "lists" }})
            }
            Change::Language(language) => json!({"does": "language", "language": language}),
            Change::Install { bible, busy } => json!({
                "does": if *busy { "nothing" } else { "install" },
                "bible": {"name": bible.name, "short": bible.short},
            }),
            Change::Remove { id, name, yes } => {
                json!({"does": "remove", "bible": {"id": id, "name": name}, "yes": yes})
            }
        }
    }
}

/// `bible rows BIBLE…`: the translations shown, first to last, as choosing them on the page
/// does ([`BiblePage::set_bibles`]): four at most, each Bible once (`bad_request` otherwise, as
/// the page has no more rows and greys a Bible another row shows).
fn rows(page: &BiblePage, words: &[String]) -> Result<Change, String> {
    let shelf = &page.shelf.bibles;
    let names: Vec<String> = shelf.iter().map(|bible| bible.name.clone()).collect();
    let mut places = Vec::new();
    for typed in words {
        // By the short name (KJV) or the whole name.
        let at = shelf
            .iter()
            .position(|bible| bible.short.eq_ignore_ascii_case(typed))
            .map_or_else(|| find("Bible", &names, typed), Ok)?;
        places.push(at);
    }
    if let Err(refused) = BiblePage::may_set_bibles(&places) {
        let said = match refused {
            BiblesRefused::TooMany => {
                format!("The Bible page shows {} translations at most, not {}.", BiblePage::MAX_ROWS, places.len())
            }
            BiblesRefused::Twice(at) => {
                format!("{} is named twice; a Bible shows in one row.", shelf[at].short)
            }
        };
        crate::control::note_refusal(&said, Code::BadRequest, json!({}));
        return Err(said);
    }
    let shorts = places.iter().map(|at| shelf[*at].short.clone()).collect();
    let ids = places.iter().map(|at| shelf[*at].id.clone()).collect();
    Ok(Change::Rows { ids, shorts })
}

/// What `bible view`, `books` or `language` (`what`) sets the page to, by the word after it.
fn look(page: &BiblePage, what: &str, value: &str) -> Result<Change, String> {
    Ok(match (what, value.to_lowercase().as_str()) {
        ("view", "page") => Change::View(BibleView::Page),
        ("view", "slides") => Change::View(BibleView::Slides),
        ("view", other) => return Err(format!("The view is page or slides, not {other}.")),
        ("books", "keypad" | "keys") => Change::Books(BookPicker::Keypad),
        ("books", "lists" | "list") => Change::Books(BookPicker::Lists),
        ("books", other) => return Err(format!("The books are keypad or lists, not {other}.")),
        (_, said) => {
            let chosen = match said {
                "auto" => None,
                "en" | "english" => Some("en"),
                "ru" | "russian" | "русский" => Some("ru"),
                "uk" | "ukrainian" | "українська" => Some("uk"),
                "de" | "german" | "deutsch" => Some("de"),
                "es" | "spanish" | "español" | "espanol" => Some("es"),
                other => return Err(format!("The language is auto, en, ru, uk, de or es, not {other}.")),
            };
            if let Some(language) = chosen
                && !page.languages_in_use().iter().any(|have| have == language)
            {
                let name = language_name(language);
                return Err(format!("No Bible in use is in {name}: add one to the translations first."));
            }
            Change::Language(chosen.map(str::to_owned))
        }
    })
}

/// A Bible offered, to be downloaded.
fn install(page: &BiblePage, bible: &'static Offered) -> Result<Change, String> {
    if page.shelf.position(bible.id).is_some() {
        return Err(format!("The {} is installed already.", bible.name));
    }
    Ok(Change::Install { bible, busy: page.downloads.is_busy(bible.id) })
}

/// `bible remove BIBLE --yes`.
fn remove(page: &BiblePage, words: &[String]) -> Result<Change, String> {
    let yes = words.iter().any(|word| word == "--yes");
    let typed = words.iter().filter(|word| *word != "--yes").cloned().collect::<Vec<_>>().join(" ");
    let shelf = &page.shelf.bibles;
    let names: Vec<String> = shelf.iter().map(|bible| bible.name.clone()).collect();
    let at = shelf
        .iter()
        .position(|bible| bible.short.eq_ignore_ascii_case(&typed))
        .map_or_else(|| find("Bible", &names, &typed), Ok)?;
    let bible = &shelf[at];
    if bible.shipped {
        return Err(format!("The {} comes with the app and stays.", bible.name));
    }
    Ok(Change::Remove { id: bible.id.clone(), name: bible.name.clone(), yes })
}

/// What a Bible row's words would change, from the page as it is; or what to say instead.
fn read(page: &BiblePage, id: &str, words: &[String]) -> Result<Planned, String> {
    let first = words.first().map(String::as_str).unwrap_or_default();
    Ok(Planned(match id {
        "bible.rows-set" => rows(page, words)?,
        "bible.view-set" => look(page, "view", first)?,
        "bible.books-set" => look(page, "books", first)?,
        "bible.language-set" => look(page, "language", first)?,
        // The row is a Bible offered, by its name alone (`commands::resolve`): never a file.
        "bible.install" => {
            let names: Vec<String> = OFFERED.iter().map(|b| format!("{} ({})", b.name, b.short)).collect();
            let bible = offered_named(first)
                .ok_or_else(|| format!("No Bible offered is called {first}. Those offered: {}.", names.join(", ")))?;
            install(page, bible)?
        }
        "bible.remove" => remove(page, words)?,
        other => return Err(format!("{other} has no plan in the Bible's rows.")),
    }))
}

fn plan(app: &crate::App, parsed: &Parsed) -> Result<Plan, Refusal> {
    let refuse = |text: String| Refusal::of(text, "bible");
    let running = app.running.as_ref().ok_or_else(|| refuse("The app isn't ready.".to_owned()))?;
    let id = parsed.spec.id;
    let planned = read(&running.home_state.bible, id, parsed.rest()).map_err(refuse)?;
    Ok(Plan { id, step: Step::Bible(planned) })
}

fn apply(app: &mut crate::App, plan: Plan, _by: &crate::By) -> Outcome {
    let Step::Bible(planned) = plan.step else {
        return Err(Refusal(Reply::failed(format!("{} isn't a Bible row.", plan.id))));
    };
    let Some(running) = app.running.as_mut() else {
        return Err(Refusal::of("The app isn't ready.".to_owned(), "bible"));
    };
    match change(&mut running.home_state.bible, planned)? {
        Done::Said(reply) => Ok(reply),
        Done::Fetch(bible) => Ok(app.fetch_bible(bible)),
    }
}

/// A Bible offered, fetched as `bible install NAME` fetches it, however it was named (`bible
/// install`'s own words, which a file's name could be, come through `App::bible_install`).
pub(crate) fn install_offered(app: &mut crate::App, bible: &'static Offered) -> Result<Reply, String> {
    let page = &app.running.as_ref().ok_or("The app isn't ready.")?.home_state.bible;
    match install(page, bible)? {
        Change::Install { busy: false, .. } => Ok(app.fetch_bible(bible)),
        _ => Ok(downloading_already(bible)),
    }
}

/// `bible view|books|language VALUE` in any of the words the handler takes, set as its row sets
/// it.
pub(crate) fn set_look(page: &mut BiblePage, what: &str, value: &str) -> Result<(), String> {
    let change = look(page, what, value)?;
    look_like(page, change);
    Ok(())
}

fn downloading_already(bible: &Offered) -> Reply {
    Reply::done(format!("The {} is downloading already.", bible.name))
}

/// What carrying a plan out on the page leaves: its reply, or a Bible to fetch.
#[derive(Debug)]
enum Done {
    Said(Reply),
    Fetch(&'static Offered),
}

fn look_like(page: &mut BiblePage, change: Change) {
    match change {
        Change::View(view) => page.view = view,
        Change::Books(books) => page.books = books,
        Change::Language(chosen) => page.set_read_in(chosen),
        Change::Rows { .. } | Change::Install { .. } | Change::Remove { .. } => {}
    }
}

/// Changes the page and its shelf as planned.
fn change(page: &mut BiblePage, planned: Planned) -> Result<Done, Refusal> {
    let moved = || {
        Refusal::moved_as(
            "bibles",
            t(
                "control.plan.bibles_moved",
                "The Bibles here changed since this was planned, so nothing was done. Look again, then try once more.",
            )
            .to_owned(),
        )
    };
    let reply = match planned.0 {
        Change::Rows { ids, shorts } => {
            let places: Option<Vec<usize>> = ids.iter().map(|id| page.shelf.position(id)).collect();
            page.set_bibles(&places.ok_or_else(moved)?).map_err(|_| moved())?;
            Reply::done(format!("The Bible page shows {}.", shorts.join(", then ")))
        }
        change @ Change::View(_) => {
            look_like(page, change);
            Reply::done(look_said(page, "view"))
        }
        change @ Change::Books(_) => {
            look_like(page, change);
            Reply::done(look_said(page, "books"))
        }
        Change::Language(chosen) => {
            if chosen.as_ref().is_some_and(|chosen| !page.languages_in_use().contains(chosen)) {
                return Err(moved());
            }
            look_like(page, Change::Language(chosen));
            Reply::done(look_said(page, "language"))
        }
        Change::Install { bible, .. } => match install(page, bible).map_err(|text| Refusal::of(text, "bible"))? {
            Change::Install { busy: false, .. } => return Ok(Done::Fetch(bible)),
            _ => downloading_already(bible),
        },
        Change::Remove { name, yes: false, .. } => {
            let text = format!("This removes the {name} (its file goes to the Trash). Add --yes to do it.");
            return Err(Refusal::of(text, "bible"));
        }
        Change::Remove { id, name, .. } => {
            let at = page.shelf.position(&id).ok_or_else(moved)?;
            page.options.problem = None;
            let kept = page.remove_bible(at).is_some();
            if let Some(problem) = page.options.problem.take() {
                return Err(Refusal::of(problem, "bible"));
            }
            Reply::done(if kept {
                format!("Removed the {name}. The Trash wouldn't take its file: it is in the library's Removed folder.")
            } else {
                format!("Removed the {name}; its file is in the Trash.")
            })
        }
    };
    Ok(Done::Said(reply))
}

/// How the Bible page shows a passage (`view`), offers the books (`books`), or the language it
/// is read in, in words.
pub(crate) fn look_said(page: &BiblePage, what: &str) -> String {
    match what {
        "view" => match page.view {
            BibleView::Page => "The Bible page shows the chapter as a page.".to_owned(),
            BibleView::Slides => "The Bible page shows the slides, the passage's among its chapter's.".to_owned(),
        },
        "books" => match page.books {
            BookPicker::Keypad => "The books are a keypad.".to_owned(),
            BookPicker::Lists => "The books are lists.".to_owned(),
        },
        _ => {
            let in_use = page.languages_in_use();
            match page.read_in.as_deref().filter(|language| in_use.iter().any(|have| have == language)) {
                Some(language) => format!("The Bible page reads in {}.", language_name(language)),
                None => format!(
                    "The Bible page reads in the language typed (Auto: {} now).",
                    language_name(&page.auto_language())
                ),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::perform::tests_of::{area_on_plan, resolved};
    use crate::home::HomeState;

    const ROWS: &[(&str, &[&str], &str)] = &[
        ("bible.rows-set", &["bible", "rows", "SYN"], "Show these translations on the Bible page: SYN."),
        ("bible.view-set", &["bible", "view", "slides"], "Show the passage's slides on the Bible page."),
        ("bible.view-set", &["bible", "view", "page"], "Show the chapter as a page on the Bible page."),
        ("bible.books-set", &["bible", "books", "lists"], "Offer the books of the Bible as lists."),
        ("bible.books-set", &["bible", "books", "keypad"], "Offer the books of the Bible as a keypad."),
        ("bible.language-set", &["bible", "language", "en"], "Read the Bible page in English"),
        ("bible.language-set", &["bible", "language", "auto"], "Read the Bible page in the language typed"),
        ("bible.install", &["bible", "install", "BKR"], "Download and install the "),
        ("bible.remove", &["bible", "remove", "ASV", "--yes"], "Remove the American Standard Version"),
    ];

    /// The page with the Bibles that come with the app, and ASV, installed: its file has gone from its
    /// folder, so removing it moves nothing to the Trash.
    fn a_page() -> BiblePage {
        let mut page = HomeState::default().bible;
        let info = sp_bible::Info {
            id: "asv".to_owned(),
            name: "American Standard Version".to_owned(),
            short: "ASV".to_owned(),
            language: "en".to_owned(),
            terms: String::new(),
            credit: String::new(),
            source: String::new(),
            numbering: sp_bible::Numbering::English,
            loose: false,
        };
        let folder = crate::test_folder::folder().join("Bibles");
        std::fs::create_dir_all(&folder).unwrap();
        page.shelf.add_file(folder.join("asv.spbible"), info);
        page
    }

    fn seen(page: &BiblePage) -> String {
        let rows: Vec<_> = page.rows.iter().map(|row| row.bible).collect();
        let shelf: Vec<_> = page.shelf.bibles.iter().map(|bible| &bible.id).collect();
        format!(
            "{rows:?} {:?} {:?} {:?} {shelf:?} {}",
            page.view,
            page.books,
            page.read_in,
            page.downloads.is_busy("bkr")
        )
    }

    /// Each row's plan says what it would do and changes nothing: no Bible is loaded, and no
    /// download started. Carried out on the page, it is as it said; a Bible to install is handed
    /// back to be fetched.
    #[test]
    fn a_bible_row_is_planned_and_then_carried_out() {
        let mut tried = std::collections::BTreeSet::new();
        for (id, words, says) in ROWS {
            let mut page = a_page();
            let before = seen(&page);
            let parsed = resolved(words);
            assert_eq!(parsed.spec.id, *id, "{words:?}");
            let planned = read(&page, id, parsed.rest()).unwrap_or_else(|refused| panic!("{words:?}: {refused}"));
            assert!(planned.words().starts_with(says), "{words:?}: {}", planned.words());
            assert!(planned.data()["does"].is_string(), "{words:?}: {}", planned.data());
            assert_eq!(seen(&page), before, "{words:?}: a plan changes nothing");
            tried.insert(*id);
            match change(&mut page, planned).unwrap_or_else(|refused| panic!("{}", refused.0.text)) {
                Done::Fetch(bible) => assert_eq!((*id, bible.short), ("bible.install", "BKR")),
                Done::Said(reply) => assert!(reply.ok, "{words:?}: {}", reply.text),
            }
            if *id == "bible.remove" {
                assert!(page.shelf.position("asv").is_none(), "off the shelf (it has no file to put in the Trash)");
            }
        }
        assert_eq!(tried, area_on_plan("bible."), "each Bible row on plan and apply is tried here");
    }

    /// A plan is refused once a Bible it names has gone, and only then: the shelf changes by
    /// itself as a download ends, and the plan finds its Bibles where they are now.
    #[test]
    fn a_bible_plan_is_refused_only_once_its_bible_is_gone() {
        for (id, words) in
            [("bible.rows-set", &["bible", "rows", "ASV"][..]), ("bible.remove", &["bible", "remove", "ASV", "--yes"])]
        {
            let planned = |page: &BiblePage| read(page, id, resolved(words).rest()).expect("planned");
            let mut page = a_page();
            let stale = planned(&page);
            let asv = page.shelf.position("asv").expect("on the shelf");
            page.shelf.bibles.remove(asv);
            let now = seen(&page);
            let Err(Refusal(reply)) = change(&mut page, stale) else { panic!("{words:?}: done") };
            assert_eq!(reply.code.as_deref(), Some("changed"), "{words:?}: {}", reply.text);
            assert_eq!(seen(&page), now, "{words:?}: nothing done");

            let mut page = a_page();
            let good = planned(&page);
            page.shelf.bibles.rotate_right(1);
            let done = change(&mut page, good).unwrap_or_else(|refused| panic!("{words:?}: {}", refused.0.text));
            assert!(matches!(done, Done::Said(reply) if reply.ok), "{words:?}");
            let shown = page.rows[0].bible.map(|at| page.shelf.bibles[at].short.clone());
            assert_eq!(shown.as_deref() == Some("ASV"), id == "bible.rows-set", "{words:?}: {shown:?}");
            assert_eq!(page.shelf.position("asv").is_some(), id == "bible.rows-set", "{words:?}");
        }
    }

    /// Without `--yes` a Bible is planned but not removed; one the app comes with has no plan,
    /// nor has one installed already.
    #[test]
    fn a_bible_is_removed_only_with_yes() {
        let mut page = a_page();
        let planned = read(&page, "bible.remove", resolved(&["bible", "remove", "ASV"]).rest()).expect("planned");
        assert_eq!(planned.data()["yes"], false, "a dry run shows that the real call would refuse");
        let Err(Refusal(reply)) = change(&mut page, planned) else { panic!("removed") };
        assert!(reply.text.contains("Add --yes") && page.shelf.position("asv").is_some(), "{}", reply.text);
        assert!(read(&page, "bible.remove", resolved(&["bible", "remove", "KJV"]).rest()).is_err());
        let asv = page.shelf.position("asv").expect("still here");
        page.shelf.bibles[asv].id = "bkr".to_owned();
        assert!(read(&page, "bible.install", resolved(&["bible", "install", "BKR"]).rest()).is_err());
    }
}
