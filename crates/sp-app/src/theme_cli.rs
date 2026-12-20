//! Command-line commands for the Bible page (search, translations shown, options, history,
//! installing and removing Bibles), themes (their templates and boxes, the main theme, copying,
//! renaming, deleting) and songs' arrangements. Each changes what the window changes, through
//! its requests where it has them, and says what it did.

use sp_model::{Arrangement, Role, Uuid};

use crate::commands::ids::find as find_by_id;
use crate::control::{Reply, find, numbered};

/// The Theme Editor's keys over a theme's templates, as `theme template VERB …` names them.
pub const TEMPLATE_VERBS: &[&str] = &["add", "duplicate", "delete", "rename", "move"];

/// The verb of `theme template VERB …`, when the words are that shape: not `theme template THEME
/// TEMPLATE for=…`, which always has its `for=` (so a theme called Add is still reached by it).
/// The handler and the remote pages' policy both read the shape here.
pub fn template_verb(args: &[String]) -> Option<&'static str> {
    let word = |at: usize| args.get(at).map(|w| w.to_lowercase()).unwrap_or_default();
    if word(0) != "theme" || word(1) != "template" {
        return None;
    }
    if args.iter().skip(3).any(|w| w.to_lowercase().starts_with("for=")) {
        return None;
    }
    let verb = word(2);
    TEMPLATE_VERBS.iter().copied().find(|have| *have == verb)
}

/// What `theme template VERB …` takes, after the verb.
fn template_usage(verb: &str) -> String {
    let rest = match verb {
        "add" => "THEME [after TEMPLATE] [in VERSION] [as NAME]",
        "duplicate" => "THEME TEMPLATE [in VERSION] [as NAME] | theme template duplicate THEME TEMPLATE to VERSION",
        "delete" => "THEME TEMPLATE [in VERSION]",
        "rename" => "THEME TEMPLATE [in VERSION] to NAME",
        _ => "THEME TEMPLATE [in VERSION] up|down|N",
    };
    format!("theme template {verb} {rest}")
}

/// The words of `theme template VERB …` after the verb, read: the theme, the template (all but
/// `add`), and what follows them.
#[derive(Debug, Default, PartialEq, Eq)]
struct TemplateWords {
    theme: String,
    template: Option<String>,
    /// `in VERSION`: one of the theme's versions, whose templates these are.
    version: Option<String>,
    /// `after TEMPLATE`, for `add`.
    after: Option<String>,
    /// `as NAME` (`add`, `duplicate`) or `to NAME` (`rename`).
    name: Option<String>,
    /// `to VERSION`, for `duplicate`: the version's Add a Copy Of.
    to_version: Option<String>,
    /// `up`, `down` or a number, for `move`.
    place: Option<String>,
}

fn template_words(verb: &str, words: &[String]) -> Result<TemplateWords, String> {
    let usage = || template_usage(verb);
    let (theme, mut rest) = words.split_first().ok_or_else(usage)?;
    let mut read = TemplateWords { theme: theme.clone(), ..TemplateWords::default() };
    if verb != "add" {
        let (template, more) = rest.split_first().ok_or_else(usage)?;
        read.template = Some(template.clone());
        rest = more;
    }
    while let Some((key, more)) = rest.split_first() {
        let next = more.first().cloned();
        match (key.to_lowercase().as_str(), next) {
            ("in", Some(version)) if read.version.is_none() => {
                read.version = Some(version);
                rest = &more[1..];
            }
            ("after", Some(template)) if verb == "add" && read.after.is_none() => {
                read.after = Some(template);
                rest = &more[1..];
            }
            ("as", Some(_)) if matches!(verb, "add" | "duplicate") => {
                read.name = Some(more.join(" "));
                rest = &[];
            }
            ("to", Some(_)) if verb == "rename" => {
                read.name = Some(more.join(" "));
                rest = &[];
            }
            ("to", Some(_)) if verb == "duplicate" => {
                read.to_version = Some(more.join(" "));
                rest = &[];
            }
            _ if verb == "move" && read.place.is_none() => {
                read.place = Some(key.to_lowercase());
                rest = more;
            }
            _ => return Err(usage()),
        }
    }
    let wanted = match verb {
        "rename" => read.name.is_some(),
        "move" => read.place.is_some(),
        "duplicate" => !(read.to_version.is_some() && (read.version.is_some() || read.name.is_some())),
        _ => true,
    };
    if !wanted || read.name.as_ref().is_some_and(|name| name.trim().is_empty()) {
        return Err(usage());
    }
    Ok(read)
}

/// Whether `theme template duplicate …` (`words` after `duplicate`) copies the template into one
/// of the theme's versions (`to VERSION`), read as the command reads it.
pub fn duplicates_to_a_version(words: &[String]) -> bool {
    template_words("duplicate", words).is_ok_and(|read| read.to_version.is_some())
}

fn on_off(value: &str) -> Result<bool, String> {
    match value.to_lowercase().as_str() {
        "on" | "yes" | "true" => Ok(true),
        "off" | "no" | "false" => Ok(false),
        other => Err(format!("Say on or off, not {other}.")),
    }
}

/// The lines of `bibles` for the Bibles to download (`offered`, as [`crate::bible::offered_in_order`]
/// orders them, each marked true in one of the person's languages): under "Your languages:" and
/// "Other languages:" when some are in the person's languages, as the Bibles window heads them;
/// as one list when none are. Nothing when there is none to download.
fn offered_lines(offered: &[(bool, &crate::bible::Offered)], busy: impl Fn(&str) -> bool) -> Vec<String> {
    if offered.is_empty() {
        return Vec::new();
    }
    let parted = offered.iter().any(|(yours, _)| *yours);
    let indent = if parted { "    " } else { "  " };
    let mut lines = vec!["To download (bible install NAME):".to_owned()];
    let mut part = None;
    for &(yours, bible) in offered {
        if parted && part != Some(yours) {
            part = Some(yours);
            lines.push(if yours { "  Your languages:" } else { "  Other languages:" }.to_owned());
        }
        let downloading = if busy(bible.id) { ", downloading" } else { "" };
        lines.push(format!("{indent}{} ({}, {}){downloading}", bible.name, bible.short, bible.language));
    }
    lines
}

impl crate::App {
    /// `bible text|search|rows|options|history|install|remove …` and `bibles`; `None` for a
    /// passage to look up.
    pub(crate) fn ctl_bible_more(&mut self, args: &[String]) -> Option<Result<Reply, String>> {
        let word = args.get(1)?.to_lowercase();
        let words = args.get(2..).unwrap_or_default();
        let result = match word.as_str() {
            "text" => self.bible_text(&words.join(" ")),
            "search" => self.bible_search(&words.join(" ")),
            "rows" => self.bible_rows(words),
            "options" => self.bible_options(words),
            "history" => self.bible_history(),
            "install" => self.bible_install(words),
            "remove" => self.bible_remove(words),
            "view" | "books" | "language" => self.bible_look(&word, words.first().map(String::as_str)),
            _ => return None,
        };
        Some(result)
    }

    /// `bible view [page|slides]`, `bible books [keypad|lists]`, `bible language
    /// [auto|en|ru|uk|de|es]`: how the Bible page shows a passage, how it offers the books, and the
    /// language the operator reads it in, as its switches set them (kept with the preferences).
    /// Without a value, says which. None of them changes the slides on screen.
    fn bible_look(&mut self, what: &str, value: Option<&str>) -> Result<Reply, String> {
        use crate::home::{BibleView, BookPicker};
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let page = &mut state.bible;
        let value = value.map(str::to_lowercase);
        match (what, value.as_deref()) {
            ("view", Some("page")) => page.view = BibleView::Page,
            ("view", Some("slides")) => page.view = BibleView::Slides,
            ("books", Some("keypad" | "keys")) => page.books = BookPicker::Keypad,
            ("books", Some("lists" | "list")) => page.books = BookPicker::Lists,
            ("language", Some(said)) => {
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
                    let name = crate::bible::language_name(language);
                    return Err(format!("No Bible in use is in {name}: add one to the translations first."));
                }
                page.set_read_in(chosen.map(str::to_owned));
            }
            ("view", Some(other)) => return Err(format!("The view is page or slides, not {other}.")),
            ("books", Some(other)) => return Err(format!("The books are keypad or lists, not {other}.")),
            _ => {}
        }
        let said = match what {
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
                    Some(language) => format!("The Bible page reads in {}.", crate::bible::language_name(language)),
                    None => format!(
                        "The Bible page reads in the language typed (Auto: {} now).",
                        crate::bible::language_name(&page.auto_language())
                    ),
                }
            }
        };
        Ok(Reply::done(said))
    }

    /// `bible text REFERENCE`: a passage's verses, made with the Bible page's translations and
    /// options as looking it up would make them, but leaving the page as it is (what it shows,
    /// what is typed, the view the window is in). Each slide's words, the translations' parted
    /// by " / " as `slides` parts them.
    fn bible_text(&mut self, typed: &str) -> Result<Reply, String> {
        let typed = typed.trim();
        if typed.is_empty() {
            return Err("bible text REFERENCE   (as typed on the Bible page: John 3:16-18, Psalm 23)".to_owned());
        }
        if let Some(problem) = self.bible_reference_problem(typed) {
            return Err(problem);
        }
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let (passage, saved) = state.bible.passage_typed(typed)?;
        let mut lines = vec![saved.lookup.clone()];
        let mut slides = Vec::new();
        for (index, (group, slide)) in passage.slides().enumerate() {
            let words =
                slide.texts().into_iter().map(|(_, text)| text.replace('\n', " / ")).collect::<Vec<_>>().join(" / ");
            let label = if group.name.is_empty() { String::new() } else { format!("[{}] ", group.name) };
            lines.push(format!("{:>3}. {label}{words}", index + 1));
            slides.push(serde_json::json!({"slide": index + 1, "group": group.name, "words": words}));
        }
        let bibles: Vec<String> = saved.rows.iter().map(|row| row.bible.clone()).collect();
        let data = serde_json::json!({"passage": saved.lookup, "bibles": bibles, "slides": slides});
        Ok(Reply::with(lines.join("\n"), data))
    }

    /// `bible search WORDS`: verses holding the words, found as the page's Search finds them,
    /// leaving the page's own search as it is.
    fn bible_search(&mut self, words: &str) -> Result<Reply, String> {
        if words.trim().is_empty() {
            return Err("bible search WORDS".to_owned());
        }
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let found = state.bible.verses_with(words.trim())?;
        // Found in more than one Bible: each line says which.
        let found = &found;
        let mixed = found.iter().any(|verse| verse.bible != found[0].bible);
        let lines: Vec<String> = found
            .iter()
            .map(|verse| match mixed {
                true => format!("{} ({}): {}", verse.reference, verse.bible, verse.words),
                false => format!("{}: {}", verse.reference, verse.words),
            })
            .collect();
        let data: Vec<serde_json::Value> = found
            .iter()
            .map(|verse| {
                serde_json::json!({"verse": verse.reference, "chapter": verse.chapter, "words": verse.words, "bible": verse.bible})
            })
            .collect();
        Ok(Reply::with(numbered(&lines), serde_json::json!(data)))
    }

    /// `bible rows BIBLE…`: the translations shown, first to last, as choosing them on the page
    /// does ([`crate::home::BiblePage::set_bibles`]): a row that stays keeps its boxes; four at
    /// most, each Bible once (`bad_request` otherwise, as the page has no more rows and greys a
    /// Bible another row shows).
    fn bible_rows(&mut self, words: &[String]) -> Result<Reply, String> {
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let shelf: Vec<String> = state.bible.shelf.bibles.iter().map(|b| b.short.clone()).collect();
        if words.is_empty() {
            let lines: Vec<String> = state
                .bible
                .rows
                .iter()
                .map(|row| {
                    let name = row.bible.and_then(|at| shelf.get(at)).cloned().unwrap_or_else(|| "(none)".to_owned());
                    let into =
                        row.verse.as_ref().map_or("not shown".to_owned(), |role| format!("words in {}", role.label()));
                    format!("{name}: {into}")
                })
                .collect();
            return Ok(Reply::with(numbered(&lines), serde_json::json!(lines)));
        }
        let names: Vec<String> = state.bible.shelf.bibles.iter().map(|b| b.name.clone()).collect();
        let mut chosen = Vec::new();
        for typed in words {
            // By the short name (KJV) or the whole name.
            let at = shelf
                .iter()
                .position(|short| short.eq_ignore_ascii_case(typed))
                .map_or_else(|| find("Bible", &names, typed), Ok)?;
            chosen.push(at);
        }
        if let Err(refused) = state.bible.set_bibles(&chosen) {
            let said = match refused {
                crate::home::BiblesRefused::TooMany => format!(
                    "The Bible page shows {} translations at most, not {}.",
                    crate::home::BiblePage::MAX_ROWS,
                    chosen.len()
                ),
                crate::home::BiblesRefused::Twice(at) => {
                    format!("{} is named twice; a Bible shows in one row.", shelf[at])
                }
            };
            crate::control::note_refusal(&said, crate::commands::codes::Code::BadRequest, serde_json::json!({}));
            return Err(said);
        }
        let said: Vec<&str> = chosen.iter().map(|at| shelf[*at].as_str()).collect();
        Ok(Reply::done(format!("The Bible page shows {}.", said.join(", then "))))
    }

    /// `bible options key=value…`: verses=on|off, break=on|off, translation=on|off,
    /// reference=verse|passage|last|none.
    fn bible_options(&mut self, words: &[String]) -> Result<Reply, String> {
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let options = &mut state.bible.options;
        let describe = |o: &crate::bible::BibleOptions| {
            let reference = match o.reference {
                crate::bible::ReferenceStyle::VerseReferences => "each slide names its verses",
                crate::bible::ReferenceStyle::PassageEach => "each slide names the passage",
                crate::bible::ReferenceStyle::PassageLast => "the last slide names the passage",
                crate::bible::ReferenceStyle::NoReference => "no reference",
            };
            format!(
                "verse numbers {}, a new slide for each verse {}, the translation's name {}, {reference}",
                if o.show_verse_numbers { "on" } else { "off" },
                if o.break_on_new_verse { "on" } else { "off" },
                if o.display_translation { "on" } else { "off" },
            )
        };
        if words.is_empty() {
            return Ok(Reply::done(describe(options)));
        }
        for setting in words {
            let (key, value) = setting.split_once('=').ok_or_else(|| format!("{setting} isn't key=value."))?;
            let switch = |value: &str| on_off(value).map_err(|_| format!("{key} is on or off, not {value}."));
            match key.to_lowercase().as_str() {
                "verses" | "numbers" | "verse_numbers" => options.show_verse_numbers = switch(value)?,
                "break" | "break_on_new_verse" => options.break_on_new_verse = switch(value)?,
                "translation" | "name" | "display_translation" => options.display_translation = switch(value)?,
                "reference" => {
                    options.reference = match value.to_lowercase().as_str() {
                        "verse" | "verses" => crate::bible::ReferenceStyle::VerseReferences,
                        "passage" | "each" => crate::bible::ReferenceStyle::PassageEach,
                        "last" => crate::bible::ReferenceStyle::PassageLast,
                        "none" | "off" => crate::bible::ReferenceStyle::NoReference,
                        other => return Err(format!("reference is verse, passage, last or none, not {other}.")),
                    }
                }
                other => return Err(format!("{other} isn't a Bible option: verses, break, translation, reference.")),
            }
        }
        state.bible.made_with.clear();
        Ok(Reply::done(format!("Bible options: {}.", describe(&state.bible.options))))
    }

    fn bible_history(&self) -> Result<Reply, String> {
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        let lines: Vec<String> =
            state.bible.history.iter().map(|entry| format!("{} ({})", entry.passage, entry.at)).collect();
        let data: Vec<serde_json::Value> = state
            .bible
            .history
            .iter()
            .map(|entry| serde_json::json!({"passage": entry.passage, "at": entry.at}))
            .collect();
        Ok(Reply::with(numbered(&lines), serde_json::json!(data)))
    }

    /// `bibles`: the Bibles installed, and those that can be downloaded, the person's languages
    /// first, as the Bibles window lists them.
    pub(crate) fn ctl_bibles(&self) -> Result<Reply, String> {
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        let shelf = &state.bible.shelf;
        let mut lines = vec!["Installed:".to_owned()];
        for bible in &shelf.bibles {
            lines.push(format!(
                "  {} ({}, {}){}",
                bible.name,
                bible.short,
                bible.language,
                if bible.shipped { ", comes with the app" } else { "" }
            ));
        }
        let yours = crate::bible::your_languages_now(shelf);
        let offered: Vec<(bool, &crate::bible::Offered)> = crate::bible::offered_in_order(&yours)
            .into_iter()
            .filter(|(_, b)| shelf.position(b.id).is_none())
            .collect();
        lines.extend(offered_lines(&offered, |id| state.bible.downloads.is_busy(id)));
        let data = serde_json::json!({
            "installed": shelf.bibles.iter().map(|b| serde_json::json!({"name": b.name, "short": b.short, "language": b.language, "shipped": b.shipped})).collect::<Vec<_>>(),
            "your_languages": yours,
            "offered": offered.iter().map(|(mine, b)| serde_json::json!({"name": b.name, "short": b.short, "language": b.language, "yours": mine, "downloading": state.bible.downloads.is_busy(b.id)})).collect::<Vec<_>>(),
        });
        Ok(Reply::with(lines.join("\n"), data))
    }

    /// `bible install NAME|FILE [--name NAME] [--short SHORT] [--language CODE]`: a Bible
    /// offered, downloaded in the background, or a Bible file (the app's own, or another
    /// program's: a file, a zip or a folder of books). The flags give what the file doesn't say
    /// (or say otherwise); one that says too little is refused with the flags it needs, as no
    /// sheet can ask.
    fn bible_install(&mut self, words: &[String]) -> Result<Reply, String> {
        let mut given = sp_bible::import::About::default();
        let mut rest: Vec<&str> = Vec::new();
        let mut at = 0;
        while at < words.len() {
            let field = match words[at].as_str() {
                "--name" => Some(&mut given.name),
                "--short" => Some(&mut given.short),
                "--language" => Some(&mut given.language),
                _ => None,
            };
            match field {
                Some(field) => {
                    let value = words.get(at + 1).ok_or_else(|| format!("{} needs a value after it.", words[at]))?;
                    value.clone_into(field);
                    at += 2;
                }
                None => {
                    rest.push(&words[at]);
                    at += 1;
                }
            }
        }
        let typed = rest.join(" ");
        let typed = typed.trim();
        if typed.is_empty() {
            return Err(
                "bible install NAME | FILE [--name NAME --short SHORT --language CODE]   (bibles lists those offered)"
                    .to_owned(),
            );
        }
        let path = std::path::Path::new(typed);
        // A Bible offered, named exactly, is meant even if a file of that name happens to be
        // there; any other path that is there is read by what it holds, whatever its ending.
        let offered_name = crate::bible::offered_named(typed).is_some();
        // From a remote page only a Bible offered is installed: the disk is never looked at.
        if !self.outside_call() && path.exists() && !offered_name {
            self.running.as_ref().ok_or("The app isn't ready.")?;
            // Read on a thread of its own, as a dropped file is. The command line waits for the
            // job (the reply asks it to), so it still answers with what came in.
            let job = self.start_job();
            let work = crate::bible_store::Work::Open { path: path.to_owned(), given, ask: false };
            let said = self.start_bible_work(work, Some(job));
            return Ok(Reply::with(said, serde_json::json!({"wait": true})));
        }
        let ctx = self.running.as_ref().ok_or("The app isn't ready.")?.egui_ctx.clone();
        let waker = self.waker.clone();
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let offered: Vec<&crate::bible::Offered> = crate::bible::OFFERED.iter().collect();
        let names: Vec<String> = offered.iter().map(|b| format!("{} ({})", b.name, b.short)).collect();
        let at = crate::bible::offered_named(typed)
            .and_then(|named| offered.iter().position(|b| b.id == named.id))
            .map_or_else(|| find("Bible offered", &names, typed), Ok)
            .map_err(|problem| format!("{problem} Those offered: {}.", names.join(", ")))?;
        let bible = offered[at];
        if state.bible.shelf.position(bible.id).is_some() {
            return Err(format!("The {} is installed already.", bible.name));
        }
        if state.bible.downloads.is_busy(bible.id) {
            return Ok(Reply::done(format!("The {} is downloading already.", bible.name)));
        }
        // Its end wakes the app's loop, as a songbook's does: the window's next drawing takes the
        // download in and the job ends then (`--wait`, `job N`). The toolkit alone wakes nothing
        // here, and a look at the job (which changes nothing shown) has the window drawn no more.
        state.bible.downloads.start(bible.id, bible.checksum, move || {
            ctx.request_repaint();
            if let Some(waker) = waker {
                let _ = waker.send_event(crate::AppEvent::BibleDownloaded);
            }
        });
        // A job number, so `--wait` and `job N` cover it as they cover song packs.
        let job = self.start_job();
        self.bible_jobs.push((job, bible.id.to_owned(), bible.name.to_owned()));
        Ok(Reply::done(format!("Downloading the {}; bibles lists it once it is installed.", bible.name)))
    }

    fn bible_remove(&mut self, words: &[String]) -> Result<Reply, String> {
        let yes = words.iter().any(|w| w == "--yes");
        let typed = words.iter().filter(|w| *w != "--yes").cloned().collect::<Vec<_>>().join(" ");
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let shelf = &state.bible.shelf;
        let names: Vec<String> = shelf.bibles.iter().map(|b| b.name.clone()).collect();
        let at = shelf
            .bibles
            .iter()
            .position(|b| b.short.eq_ignore_ascii_case(&typed))
            .map_or_else(|| find("Bible", &names, &typed), Ok)?;
        if shelf.bibles[at].shipped {
            return Err(format!("The {} comes with the app and stays.", names[at]));
        }
        if !yes {
            return Err(format!("This removes the {} (its file goes to the Trash). Add --yes to do it.", names[at]));
        }
        state.bible.options.problem = None;
        state.bible.remove_bible(at);
        if let Some(problem) = state.bible.options.problem.take() {
            return Err(problem);
        }
        Ok(Reply::done(format!("Removed the {}; its file is in the Trash.", names[at])))
    }

    /// `theme templates|main|duplicate|rename|delete|box|link|template …`.
    pub(crate) fn ctl_theme(&mut self, args: &[String]) -> Result<Reply, String> {
        let usage = "theme templates THEME | theme main THEME | theme duplicate THEME [as NAME] | theme rename THEME to NAME | \
                     theme delete THEME --yes | theme box THEME TEMPLATE BOX key=value… | theme template THEME TEMPLATE for=songs|bible|both|none | \
                     theme template add|duplicate|delete|rename|move THEME … | \
                     theme link THEME TEMPLATE OBJECT fields|picture|fill|show-when|off …";
        let word = args.get(1).map(|w| w.to_lowercase()).unwrap_or_default();
        let words = args.get(2..).unwrap_or_default();
        let names: Vec<String> = self.themes.iter().map(|t| t.name.clone()).collect();
        let ids: Vec<Uuid> = self.themes.iter().map(|t| t.id).collect();
        let theme_at = |typed: &str| find_by_id("theme", &names, &ids, typed);
        match word.as_str() {
            "templates" => {
                let at = theme_at(&words.join(" "))?;
                let theme = &self.themes[at];
                let mut lines = vec![theme.name.clone()];
                let mut data = Vec::new();
                let used_for = |template: &sp_model::ThemeTemplate| match (template.songs, template.bible) {
                    (true, true) => "songs and Bible",
                    (true, false) => "songs",
                    (false, true) => "Bible",
                    (false, false) => "neither",
                };
                for (number, template) in theme.templates.iter().enumerate() {
                    let used = used_for(template);
                    lines.push(format!("  {}. {} (for {used})", number + 1, template.name));
                    let mut boxes = Vec::new();
                    for (n, look) in template.boxes.iter().enumerate() {
                        let name = look.name.clone().unwrap_or_else(|| look.role.label());
                        lines.push(format!(
                            "       box {}: {name} — {} {}pt, at x={:.0} y={:.0} w={:.0} h={:.0}",
                            n + 1,
                            look.font_family,
                            look.size,
                            look.rect.x,
                            look.rect.y,
                            look.rect.w,
                            look.rect.h
                        ));
                        boxes.push(serde_json::json!({"name": name, "role": look.role.label(), "font": look.font_family, "size": look.size, "frame": look.rect}));
                    }
                    data.push(serde_json::json!({"id": template.id, "name": template.name, "songs": template.songs, "bible": template.bible, "boxes": boxes}));
                }
                // Each version's own templates, as the Theme Editor's switch shows them.
                let mut versions = Vec::new();
                for version in theme.versions.iter().filter(|version| !version.templates.is_empty()) {
                    lines.push(format!("  The version {}:", version.name));
                    let mut templates = Vec::new();
                    for (number, template) in version.templates.iter().enumerate() {
                        lines.push(format!("    {}. {} (for {})", number + 1, template.name, used_for(template)));
                        templates.push(serde_json::json!({"name": template.name, "songs": template.songs, "bible": template.bible}));
                    }
                    versions.push(serde_json::json!({"name": version.name, "templates": templates}));
                }
                Ok(Reply::with(
                    lines.join("\n"),
                    serde_json::json!({"theme": theme.name, "main": at == self.songs_theme, "templates": data, "versions": versions}),
                ))
            }
            "main" => {
                let at = theme_at(&words.join(" "))?;
                if at == self.songs_theme {
                    return Ok(Reply::done(format!("{} is the main theme already.", names[at])));
                }
                self.with_state(|state| state.theme_request = Some(crate::home::ThemeRequest::UseForSongs(at)));
                self.handle_themes();
                Ok(Reply::done(format!("{} is the main theme: songs that don't set their own use it.", names[at])))
            }
            "duplicate" => {
                let (from, as_name) = match words.iter().rposition(|w| w.eq_ignore_ascii_case("as")) {
                    Some(i) if i + 1 < words.len() => (words[..i].join(" "), Some(words[i + 1..].join(" "))),
                    _ => (words.join(" "), None),
                };
                let at = theme_at(&from)?;
                let mut copy = self.themes[at].clone();
                copy.id = Uuid::new_v4();
                let base = as_name.unwrap_or_else(|| format!("{} copy", copy.name));
                copy.name = base.clone();
                let mut n = 2;
                while self.themes.iter().any(|t| t.name == copy.name) {
                    copy.name = format!("{base} {n}");
                    n += 1;
                }
                let name = copy.name.clone();
                self.themes.push(copy);
                // Written by the library's writer; one that can't be is said in the notices.
                self.write_theme(self.themes.len() - 1, false);
                self.themes_changed();
                Ok(Reply::done(format!("Copied {} as {name}.", names[at])))
            }
            "rename" => {
                let (from, to) = match words.iter().rposition(|w| w.eq_ignore_ascii_case("to")) {
                    Some(i) if i + 1 < words.len() => (words[..i].join(" "), words[i + 1..].join(" ")),
                    _ => return Err("theme rename THEME to NAME".to_owned()),
                };
                let at = theme_at(&from)?;
                if self.themes.iter().enumerate().any(|(i, t)| i != at && t.name.eq_ignore_ascii_case(to.trim())) {
                    return Err(format!("There is a theme called {} already.", to.trim()));
                }
                self.themes[at].name = to.trim().to_owned();
                self.theme_saved_and_shown(at);
                Ok(Reply::done(format!("Renamed the theme {} to {}.", names[at], to.trim())))
            }
            "delete" => {
                let yes = words.iter().any(|w| w == "--yes");
                let at = theme_at(&words.iter().filter(|w| *w != "--yes").cloned().collect::<Vec<_>>().join(" "))?;
                if self.themes[at].id.is_nil() {
                    return Err("The Built-in theme stays; it can be changed but not deleted.".to_owned());
                }
                // The main theme may go, as the window's Delete lets it: presentations and Bible
                // slides use the built-in theme instead, as its question says.
                let main = at == self.songs_theme;
                if !yes {
                    let after = if main {
                        "it is the main theme: presentations and Bible slides will use the built-in theme instead"
                    } else {
                        "songs that use it go back to the main theme"
                    };
                    return Err(format!("This deletes the theme {} for good; {after}. Add --yes to do it.", names[at]));
                }
                self.with_state(|state| state.theme_request = Some(crate::home::ThemeRequest::Delete(at)));
                self.handle_themes();
                if main {
                    return Ok(Reply::done(format!(
                        "Deleted the theme {}; the built-in theme is the main theme now.",
                        names[at]
                    )));
                }
                Ok(Reply::done(format!("Deleted the theme {}.", names[at])))
            }
            "box" => self.theme_box(words),
            "link" => self.theme_link(words),
            "template" => match template_verb(args) {
                Some(verb) => self.template_change(verb, words.get(1..).unwrap_or_default()),
                None => self.theme_template(words),
            },
            _ => Err(usage.to_owned()),
        }
    }

    /// After a theme was changed here: saved (unless its file changed outside the app), and
    /// everything drawn with it brought up to date.
    fn theme_saved_and_shown(&mut self, at: usize) {
        if !self.themes_unsaved.contains(&at) {
            self.themes_unsaved.push(at);
        }
        self.themes_changed();
        self.refresh_output();
        self.save_unsaved();
    }

    /// The template of a theme a name (or number) stands for.
    pub(crate) fn template_of(&self, theme: usize, typed: &str) -> Result<usize, String> {
        let names: Vec<String> = self.themes[theme].templates.iter().map(|t| t.name.clone()).collect();
        let ids: Vec<Uuid> = self.themes[theme].templates.iter().map(|t| t.id).collect();
        find_by_id("template", &names, &ids, typed)
            .map_err(|problem| format!("{problem} {} has: {}.", self.themes[theme].name, names.join(", ")))
    }

    /// `theme box THEME TEMPLATE BOX key=value…`: a template box's look (the `slide style`
    /// keys) and place (x= y= w= h=). Theme, template and box are each one word, or quoted.
    fn theme_box(&mut self, words: &[String]) -> Result<Reply, String> {
        let usage =
            "theme box THEME TEMPLATE BOX key=value…   (quote names with spaces; keys as slide style, and x= y= w= h=)";
        let [theme, template, which, settings @ ..] = words else { return Err(usage.to_owned()) };
        if settings.is_empty() {
            return Err(usage.to_owned());
        }
        let names: Vec<String> = self.themes.iter().map(|t| t.name.clone()).collect();
        let ids: Vec<Uuid> = self.themes.iter().map(|t| t.id).collect();
        let at = find_by_id("theme", &names, &ids, theme)?;
        let t = self.template_of(at, template)?;
        let boxes = &self.themes[at].templates[t].boxes;
        let labels: Vec<String> = boxes.iter().map(|b| b.name.clone().unwrap_or_else(|| b.role.label())).collect();
        let b = labels
            .iter()
            .position(|label| label.eq_ignore_ascii_case(which))
            .or_else(|| boxes.iter().position(|look| look.role == Role(which.to_lowercase())))
            .map_or_else(|| find("box", &labels, which), Ok)
            .map_err(|problem| format!("{problem} The template's boxes: {}.", labels.join(", ")))?;
        let (place, look): (Vec<String>, Vec<String>) = settings.iter().cloned().partition(|s| {
            matches!(
                s.split('=').next().unwrap_or("").to_lowercase().as_str(),
                "x" | "y" | "w" | "h" | "width" | "height"
            )
        });
        let mut changed = self.themes[at].templates[t].boxes[b].clone();
        let mut said = Vec::new();
        if !look.is_empty() {
            let mut style = sp_model::TextStyle::default();
            said = crate::slide_cli::apply_settings(&mut style, &look)?;
            let rect = changed.rect;
            changed = style.over(&changed);
            changed.rect = rect;
        }
        if !place.is_empty() {
            changed.rect = crate::slide_cli::set_frame(changed.rect, &place)?;
            said.push(format!(
                "at x={:.0} y={:.0} w={:.0} h={:.0}",
                changed.rect.x, changed.rect.y, changed.rect.w, changed.rect.h
            ));
        }
        self.themes[at].templates[t].boxes[b] = changed;
        self.theme_saved_and_shown(at);
        let template_name = self.themes[at].templates[t].name.clone();
        Ok(Reply::done(format!("{}, {template_name}, {}: {}.", names[at], labels[b], said.join(", "))))
    }

    /// `theme link THEME TEMPLATE OBJECT fields | picture PATH | fill PATH [/ PATH] | show-when
    /// PATH | off [WHAT]`: what live values change on one of a template's layout objects (the
    /// shapes, pictures and text the layout puts behind or in front of a slide's words, not the
    /// boxes for those words), in the words and the one way `slide link` has
    /// (`slide_cli::Link`). Every slide drawn with the template shows it; saved as `theme box`'s
    /// changes are. Theme, template and object are each one word, or quoted; the object is named
    /// as `object … template THEME TEMPLATE` names it (`commands::objects::find`: its number
    /// among the boxes for words too, as the editor stacks them, its name, role or `#ID`).
    fn theme_link(&mut self, words: &[String]) -> Result<Reply, String> {
        let usage = format!("theme link THEME TEMPLATE OBJECT {}", crate::slide_cli::LINK_WORDS);
        let [theme, template, object, what, rest @ ..] = words else { return Err(usage) };
        let link = crate::slide_cli::Link::parse(what, rest, &usage)?;
        let opened = self.open_objects(crate::commands::objects::Target::Template {
            theme: theme.clone(),
            template: template.clone(),
        })?;
        let crate::object_cli::Place::Template { theme: at, template: t } = opened.place else {
            return Err("That template is gone.".to_owned());
        };
        let (theme_name, template_name) = (self.themes[at].name.clone(), self.themes[at].templates[t].name.clone());
        let kept = &self.themes[at].templates[t].objects;
        if kept.is_empty() {
            return Err(format!(
                "{theme_name}, {template_name}, has no objects of its own to link (its boxes for words take their words from each slide)."
            ));
        }
        let which = opened.find(object)?;
        let named = &opened.draft.slide.objects[which];
        let Some(own) = kept.iter().position(|kept| kept.id == named.id) else {
            return Err(format!(
                "{theme_name}, {template_name}: {} is a box for a slide's words, which takes its words from each slide; theme link changes the template's own objects (its shapes, pictures and text).",
                crate::slide_cli::object_name(named)
            ));
        };
        let mut changed = kept[own].clone();
        link.put_on(&mut changed)?;
        let said = crate::slide_cli::follows(
            &crate::slide_cli::object_name(&changed),
            &crate::slide_cli::link_words(&changed),
        );
        self.themes[at].templates[t].objects[own] = changed;
        self.theme_saved_and_shown(at);
        Ok(Reply::done(format!("{theme_name}, {template_name}: {said}")))
    }

    /// `theme template THEME TEMPLATE for=songs|bible|both|none`: what a template is for.
    fn theme_template(&mut self, words: &[String]) -> Result<Reply, String> {
        let usage = "theme template THEME TEMPLATE for=songs|bible|both|none";
        let [theme, template, setting] = words else { return Err(usage.to_owned()) };
        let names: Vec<String> = self.themes.iter().map(|t| t.name.clone()).collect();
        let ids: Vec<Uuid> = self.themes.iter().map(|t| t.id).collect();
        let at = find_by_id("theme", &names, &ids, theme)?;
        let t = self.template_of(at, template)?;
        let wanted = setting.strip_prefix("for=").ok_or(usage)?.to_lowercase();
        let (songs, bible) = match wanted.as_str() {
            "songs" => (true, false),
            "bible" => (false, true),
            "both" => (true, true),
            "none" | "neither" => (false, false),
            _ => return Err(usage.to_owned()),
        };
        let bible_template = |theme: &sp_model::Theme| theme.templates.get(theme.bible_template_index()).map(|t| t.id);
        let was = bible_template(&self.themes[at]);
        let theme_ref = &mut self.themes[at];
        theme_ref.templates[t].songs = songs;
        if bible {
            // One template of a theme is the one Bible slides use.
            theme_ref.set_bible_template(t);
        } else {
            theme_ref.templates[t].bible = false;
        }
        let name = theme_ref.templates[t].name.clone();
        let moved = at == self.songs_theme && bible_template(&self.themes[at]) != was;
        self.theme_saved_and_shown(at);
        // Another template for the main theme's Bible slides points the translations at its
        // boxes, as choosing one in Bible Options (or marking one in the Theme Editor) does.
        if moved {
            self.with_state(|state| state.bible.assign_boxes());
            self.refresh_output();
        }
        Ok(Reply::done(format!("{}, {name}: for {wanted}.", names[at])))
    }

    /// One of a theme's versions, by its name (or number among the theme's).
    fn version_in(&self, theme: usize, typed: &str) -> Result<Uuid, String> {
        let versions: Vec<&sp_model::ThemeVersion> =
            self.themes[theme].versions.iter().filter(|version| !version.templates.is_empty()).collect();
        let name = &self.themes[theme].name;
        if versions.is_empty() {
            return Err(format!("{name} has no versions (version add NAME to THEME gives it one)."));
        }
        let names: Vec<String> = versions.iter().map(|version| version.name.clone()).collect();
        let ids: Vec<Uuid> = versions.iter().map(|version| version.id).collect();
        let at = find_by_id("version", &names, &ids, typed)
            .map_err(|problem| format!("{problem} {name}'s versions: {}.", names.join(", ")))?;
        Ok(versions[at].id)
    }

    /// `theme template add|duplicate|delete|rename|move …`: the Theme Editor's keys over the
    /// templates shown (Add, Duplicate, Delete, ↑ and ↓, a drag, Rename…), on a theme's usual
    /// templates or, with `in VERSION`, a version's; and a version's Add a Copy Of (`duplicate …
    /// to VERSION`). Each through the editor's own steps: Delete at once, Undo putting it back,
    /// as the editor's; the others as the editor makes them, with nothing to undo. A Theme
    /// Editor open on the theme keeps its template open; while a slide is on screen, the
    /// screens show the change from the next slide shown.
    fn template_change(&mut self, verb: &str, words: &[String]) -> Result<Reply, String> {
        // The editor asks nothing before any of these: a `--yes` is let by.
        let words: Vec<String> = words.iter().filter(|w| *w != "--yes").cloned().collect();
        let read = template_words(verb, &words)?;
        let names: Vec<String> = self.themes.iter().map(|t| t.name.clone()).collect();
        let ids: Vec<Uuid> = self.themes.iter().map(|t| t.id).collect();
        let at = find_by_id("theme", &names, &ids, &read.theme)?;
        let set = read.version.as_deref().map(|typed| self.version_in(at, typed)).transpose()?;
        let in_version = set
            .and_then(|id| self.themes[at].versions.iter().find(|version| version.id == id))
            .map(|version| format!(" in the version {}", version.name))
            .unwrap_or_default();
        let shown: Vec<String> = self.themes[at].set(set).iter().map(|t| t.name.clone()).collect();
        let shown_ids: Vec<Uuid> = self.themes[at].set(set).iter().map(|t| t.id).collect();
        let template_at = |typed: &str| {
            find_by_id("template", &shown, &shown_ids, typed)
                .map_err(|problem| format!("{problem} {}{in_version} has: {}.", names[at], shown.join(", ")))
        };
        let template = read.template.as_deref().map(template_at).transpose()?;
        // A version's Add a Copy Of, as the version's sheet makes it.
        if let (Some(version), Some(from)) = (read.to_version.as_deref(), template) {
            let version = self.version_in(at, version)?;
            let said = self.version_ask(crate::versions::Ask::AddCopy { theme: at, version, from })?;
            let templates = self.template_names(at, Some(version));
            return Ok(Reply::with(said, serde_json::json!({"theme": names[at], "templates": templates})));
        }
        // What a Theme Editor open on this theme shows, to keep it open where it was.
        let open = self.running.as_ref().and_then(|running| running.home_state.theme_edit.as_ref()).and_then(|edit| {
            (edit.index == at).then(|| (edit.version, edit.open_template().map(|t| t.id), edit.template))
        });
        let bible_id = |theme: &sp_model::Theme| theme.templates.get(theme.bible_template_index()).map(|t| t.id);
        let bible_before = bible_id(&self.themes[at]);
        let theme = &mut self.themes[at];
        let (said, changed_at, live_matters) = match verb {
            "add" | "duplicate" => {
                let after = match read.after.as_deref() {
                    Some(typed) => template_at(typed)?,
                    None => template.unwrap_or(shown.len().saturating_sub(1)),
                };
                let added = crate::home::add_template_to(theme, set, after, verb == "duplicate")
                    .ok_or("That version is gone.")?;
                let template = &mut theme.set_mut(set).ok_or("That version is gone.")?[added];
                if let Some(name) = read.name.as_deref() {
                    template.name = name.trim().to_owned();
                }
                let made = if verb == "add" { "Added" } else { "Added a copy," };
                (format!("{made} the template {}{in_version}, number {}.", template.name, added + 1), Some(added), true)
            }
            "delete" => {
                let doomed = template.unwrap_or_default();
                let removed = crate::home::take_template_out(theme, set, doomed)
                    .ok_or_else(|| format!("{} has one usual template, which stays: a theme needs one.", names[at]))?;
                let version_gone = matches!(&removed, crate::removed::Removed::Template { version: Some(_), .. });
                self.with_state(|state| state.removed.push(removed));
                let gone =
                    if version_gone { " It was the version's last: the version is gone from the theme." } else { "" };
                (format!("Deleted the template {}{in_version}.{gone} Undo puts it back.", shown[doomed]), None, true)
            }
            "rename" => {
                let doomed = template.unwrap_or_default();
                let name = read.name.as_deref().unwrap_or_default().trim().to_owned();
                let renamed = &mut theme.set_mut(set).ok_or("That version is gone.")?[doomed];
                // A name retyped as the window shows it changes nothing (a built-in template keeps
                // the name the app gave it, shown in each language), as the editor's rename.
                if crate::theme_store::shown_name(renamed) == name {
                    return Ok(Reply::done(format!("The template is called {name} already.")));
                }
                renamed.name = name.clone();
                (format!("Renamed the template {}{in_version} to {name}.", shown[doomed]), Some(doomed), false)
            }
            _ => {
                let from = template.unwrap_or_default();
                let count = shown.len();
                let to = match read.place.as_deref().unwrap_or_default() {
                    "up" => from.checked_sub(1),
                    "down" => (from + 1 < count).then_some(from + 1),
                    number => match number.parse::<usize>() {
                        Ok(n) if (1..=count).contains(&n) => Some(n - 1),
                        _ => return Err(template_usage(verb)),
                    },
                };
                let Some(to) = to.filter(|to| *to != from) else {
                    return Ok(Reply::done(format!("{} is number {} of {count} already.", shown[from], from + 1)));
                };
                let templates = theme.set_mut(set).ok_or("That version is gone.")?;
                let moved = templates.remove(from);
                templates.insert(to, moved);
                (format!("{} is number {} of {count}{in_version} now.", shown[from], to + 1), Some(to), true)
            }
        };
        // The editor open on the theme keeps the template it had open, wherever it went; one
        // deleted, the one before it, as the editor's Delete.
        let show = open.map(|(version, id, was)| {
            let theme = &self.themes[at];
            let version = version.filter(|id| theme.has_version(*id));
            let templates = theme.set(version);
            let kept = id.and_then(|id| templates.iter().position(|t| t.id == id));
            (version, kept.unwrap_or(was.saturating_sub(1)).min(templates.len().saturating_sub(1)))
        });
        let live = live_matters && self.show.live().is_some();
        self.versions_saved(&[at], show);
        // In the main theme, another template for Bible slides points the translations at its
        // boxes, as when one is chosen (as the editor's changes do).
        if at == self.songs_theme
            && bible_id(&self.themes[at]) != bible_before
            && let Some(running) = self.running.as_mut()
        {
            running.home_state.bible.assign_boxes();
        }
        let mut text = said;
        if live {
            text.push_str(" A slide is on screen: the screens show the change from the next slide shown.");
        }
        let templates = self.template_names(at, set.filter(|id| self.themes[at].has_version(*id)));
        let template = changed_at.and_then(|place| {
            let found = self.themes[at].set(set).get(place)?;
            Some(serde_json::json!({"name": found.name, "number": place + 1, "id": found.id.to_string()}))
        });
        let version = set.filter(|id| self.themes[at].has_version(*id)).and_then(|id| {
            self.themes[at].versions.iter().find(|version| version.id == id).map(|version| version.name.clone())
        });
        Ok(Reply::with(
            text,
            serde_json::json!({"theme": names[at], "version": version, "template": template, "templates": templates}),
        ))
    }

    /// The names of one of a theme's sets of templates, in order.
    fn template_names(&self, theme: usize, set: Option<Uuid>) -> Vec<String> {
        self.themes[theme].set(set).iter().map(|t| t.name.clone()).collect()
    }

    /// `song arrangements SONG`, `song arrangement SONG use NAME|none`, `song arrangement SONG
    /// set NAME GROUP…`, `song arrangement SONG delete NAME`, `song arrangement SONG
    /// chorus-after`.
    pub(crate) fn ctl_song_arrangement(&mut self, args: &[String]) -> Option<Result<Reply, String>> {
        let word = args.get(1)?.to_lowercase();
        let result = match word.as_str() {
            "arrangements" => self.song_arrangements(&args.get(2..).unwrap_or_default().join(" ")),
            "arrangement" => self.song_arrangement(args.get(2..).unwrap_or_default()),
            _ => return None,
        };
        Some(result)
    }

    fn song_arrangements(&mut self, song: &str) -> Result<Reply, String> {
        let at = self.find_song(song)?;
        let presentation = self.show.presentations()[at].clone();
        let group_name =
            |id: &Uuid| presentation.groups.iter().find(|g| g.id == *id).map_or("?", |g| g.name.as_str()).to_owned();
        let mut lines = vec![format!(
            "{}: groups {}",
            presentation.title,
            presentation.groups.iter().map(|g| g.name.as_str()).collect::<Vec<_>>().join(", ")
        )];
        let mut data = Vec::new();
        for arrangement in &presentation.arrangements {
            let used = presentation.arrangement == Some(arrangement.id);
            let order: Vec<String> = arrangement.groups.iter().map(group_name).collect();
            // Made to sing the chorus after each verse, and changed by nobody since.
            let marks: Vec<&str> = [used.then_some("in use"), arrangement.auto.then_some("follows the song's parts")]
                .into_iter()
                .flatten()
                .collect();
            let marks = if marks.is_empty() { String::new() } else { format!(" ({})", marks.join(", ")) };
            lines.push(format!("  {}{marks}: {}", arrangement.name, order.join(", ")));
            data.push(serde_json::json!({
                "name": arrangement.name,
                "in_use": used,
                "auto": arrangement.auto,
                "groups": order,
            }));
        }
        if presentation.arrangements.is_empty() {
            lines.push("  no arrangements: the groups play in order".to_owned());
        }
        Ok(Reply::with(lines.join("\n"), serde_json::json!(data)))
    }

    fn song_arrangement(&mut self, words: &[String]) -> Result<Reply, String> {
        let usage = "song arrangement SONG use NAME|none | song arrangement SONG set NAME GROUP… | song arrangement SONG delete NAME | song arrangement SONG chorus-after";
        let [song, verb, rest @ ..] = words else { return Err(usage.to_owned()) };
        let at = self.find_song(song)?;
        let presentation = self.show.presentations()[at].clone();
        let mut changed = presentation.as_ref().clone();
        let names: Vec<String> = changed.arrangements.iter().map(|a| a.name.clone()).collect();
        let ids: Vec<Uuid> = changed.arrangements.iter().map(|a| a.id).collect();
        let said = match verb.to_lowercase().as_str() {
            "use" => {
                let typed = rest.join(" ");
                if typed.eq_ignore_ascii_case("none") {
                    changed.arrangement = None;
                    "plays its groups in order".to_owned()
                } else {
                    let which = find_by_id("arrangement", &names, &ids, &typed)?;
                    changed.arrangement = Some(changed.arrangements[which].id);
                    format!("uses the arrangement {}", names[which])
                }
            }
            "set" => {
                let [name, groups @ ..] = rest else { return Err(usage.to_owned()) };
                if groups.is_empty() {
                    return Err(usage.to_owned());
                }
                let group_names: Vec<String> = changed.groups.iter().map(|g| g.name.clone()).collect();
                let group_ids: Vec<Uuid> = changed.groups.iter().map(|g| g.id).collect();
                let mut order = Vec::new();
                for typed in groups {
                    // A name several groups have (a song with two Chorus groups) is the first of them.
                    let g = group_names
                        .iter()
                        .position(|name| name.eq_ignore_ascii_case(typed))
                        .map_or_else(|| find_by_id("group", &group_names, &group_ids, typed), Ok)
                        .map_err(|problem| {
                            format!("{problem} {}'s groups: {}.", changed.title, group_names.join(", "))
                        })?;
                    order.push(changed.groups[g].id);
                }
                match changed.arrangements.iter_mut().find(|a| a.name.eq_ignore_ascii_case(name)) {
                    // Set by hand, it no longer follows the song's parts.
                    Some(have) => {
                        have.groups = order;
                        have.auto = false;
                    }
                    None => {
                        let made = Arrangement { id: Uuid::new_v4(), name: name.clone(), groups: order, auto: false };
                        changed.arrangement = Some(made.id);
                        changed.arrangements.push(made);
                    }
                }
                format!("arrangement {name}: {}", groups.join(", "))
            }
            "delete" => {
                let which = find_by_id("arrangement", &names, &ids, &rest.join(" "))?;
                let gone = changed.arrangements.remove(which);
                if changed.arrangement == Some(gone.id) {
                    changed.arrangement = None;
                }
                format!("deleted the arrangement {}", gone.name)
            }
            // Chorus After Each Verse in the window's arrangement menu.
            "chorus-after" if rest.is_empty() => {
                if !changed.sing_chorus_after_each_verse(&crate::home::chorus_after_name()) {
                    return Err(format!(
                        "{} has no verse and chorus to sing that way (its groups: {}).",
                        presentation.title,
                        presentation.groups.iter().map(|g| g.name.as_str()).collect::<Vec<_>>().join(", ")
                    ));
                }
                let made = changed.active_arrangement().ok_or("The arrangement could not be made.")?;
                let group_name =
                    |id: &Uuid| changed.groups.iter().find(|g| g.id == *id).map_or("?", |g| g.name.as_str());
                let order: Vec<&str> = made.groups.iter().map(group_name).collect();
                format!("sings the chorus after each verse, in the arrangement {}: {}", made.name, order.join(", "))
            }
            _ => return Err(usage.to_owned()),
        };
        self.change_song(at, changed);
        Ok(Reply::done(format!("{}: {said}.", presentation.title)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bibles_lists_the_persons_languages_first_under_their_headings() {
        let offered = crate::bible::offered_in_order(&["ru", "uk"]);
        let lines = offered_lines(&offered, |id| id == "ukronpu");
        assert_eq!(lines[0], "To download (bible install NAME):");
        assert_eq!(lines[1], "  Your languages:");
        assert!(lines[2].starts_with("    ") && lines[2].ends_with(", Russian)"), "{}", lines[2]);
        let others = lines.iter().position(|line| line == "  Other languages:").expect("Other languages:");
        assert!(lines[2..others].iter().all(|line| line.contains(", Russian)") || line.contains(", Ukrainian)")));
        assert!(lines[2..others].iter().any(|line| line.ends_with(", Ukrainian), downloading")));
        assert!(lines[others + 1..].iter().all(|line| line.starts_with("    ") && !line.contains(", Russian)")));
        assert_eq!(lines.len(), crate::bible::OFFERED.len() + 3);
        // None in the person's languages: one list, as before, with no headings.
        let lines = offered_lines(&crate::bible::offered_in_order(&[]), |_| false);
        assert_eq!(lines.len(), crate::bible::OFFERED.len() + 1);
        assert!(lines[1..].iter().all(|line| line.starts_with("  ") && !line.starts_with("   ")));
        // Nothing to download: nothing said.
        assert!(offered_lines(&[], |_| false).is_empty());
    }

    fn words(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_owned).collect()
    }

    /// `theme template VERB …` is told from `theme template THEME TEMPLATE for=…` by its `for=`,
    /// so a theme called Add is still reached by the old shape; and its words are read as the
    /// usage says, a wrong shape refused with the usage.
    #[test]
    fn a_template_change_is_told_from_a_templates_use_and_read() {
        assert_eq!(template_verb(&words("theme template add Classic")), Some("add"));
        assert_eq!(template_verb(&words("THEME Template MOVE Classic Lyrics up")), Some("move"));
        assert_eq!(template_verb(&words("theme template Add Lyrics for=songs")), None);
        assert_eq!(template_verb(&words("theme template Classic Lyrics for=both")), None);
        assert_eq!(template_verb(&words("theme templates add")), None);
        let read = template_words("add", &words("Classic after Lyrics in Offering as Big words")).expect("add");
        assert_eq!(
            read,
            TemplateWords {
                theme: "Classic".into(),
                after: Some("Lyrics".into()),
                version: Some("Offering".into()),
                name: Some("Big words".into()),
                ..TemplateWords::default()
            }
        );
        let copy = template_words("duplicate", &words("Classic Lyrics to Offering")).expect("a copy to a version");
        assert_eq!(copy.to_version.as_deref(), Some("Offering"));
        assert_eq!(
            template_words("move", &words("Classic Lyrics in Offering 2")).expect("move").place.as_deref(),
            Some("2")
        );
        assert_eq!(
            template_words("rename", &words("Classic Lyrics to Words")).expect("rename").name.as_deref(),
            Some("Words")
        );
        for (verb, line) in [
            ("rename", "Classic Lyrics"),
            ("move", "Classic Lyrics"),
            ("move", "Classic Lyrics up down"),
            ("delete", "Classic"),
            ("delete", "Classic Lyrics extra"),
            ("add", "Classic after"),
            ("duplicate", "Classic Lyrics in Offering to Evening"),
        ] {
            let refused = template_words(verb, &words(line)).expect_err(line);
            assert!(refused.starts_with(&format!("theme template {verb} ")), "{verb} {line}: {refused}");
        }
    }
}
