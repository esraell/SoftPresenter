//! The Bible's part of the find box in the bar along the top: a passage when what is typed is a
//! reference, and verses holding the words when it is not; and the Bible view's Search, which
//! lists verses holding the words as they are typed.
//!
//! Reading a Bible for the first time and searching all its verses take too long for the thread
//! that draws the window, so both are done on a thread of the find box's own ([`Asker`], which
//! the library and song catalog parts of the find box use too). The window asks with what is
//! typed and takes the answer when it comes. The reference is read,
//! and the verses searched, by `sp-bible`, as the Bible view does.

use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};

use sp_bible::Bible;

use crate::bible::{BibleReader, HeldReference, KeptIn, ReadFrom};
use crate::bible_language::Reading;
use crate::i18n::{t, tf};

/// How many verses a search for words lists.
pub const VERSES_LISTED: usize = 3;
/// The fewest letters typed before verses are searched for them.
const LEAST_LETTERS: usize = 3;

/// One Bible result: a passage, or a verse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BibleRow {
    /// The passage's or the verse's name as the operator reads it: the book in the language
    /// typed (for a verse, of the Bible it was found in), numbered as that language numbers.
    pub title: String,
    /// What it is, at the right of its row, in capitals: `BIBLE`, or `BIBLE · KJV`.
    pub tag: String,
    /// The words of its first verse, from the Bible the operator reads it in.
    pub line: String,
    /// What the Bible view looks up for it: its name as the first Bible writes and numbers it.
    pub lookup: String,
    /// What a playlist keeps for it, as the Bible view's own Add keeps a passage: named in the
    /// language it was typed in (a verse found, in its Bible's language) with that numbering;
    /// and what that is counted in.
    pub kept: String,
    pub kept_in: KeptIn,
    /// The language the operator reads it in (`en`, `ru`, `uk`…), for the Bible view to go on
    /// in when it is opened; `None` when the words said nothing of one.
    pub language: Option<String>,
    /// A passage named by a reference, not a verse found by its words.
    pub passage: bool,
}

/// True when what is typed could name a passage: a book, then a number. (`1 John` alone is a
/// book, and a word alone is searched for; neither is offered as a whole book.)
fn names_a_passage(typed: &str) -> bool {
    let letters = typed.find(char::is_alphabetic);
    letters.is_some_and(|at| typed[at..].contains(|c: char| c.is_ascii_digit()))
}

/// What the Bibles in use have for what is typed, in the order they are listed (`bibles` in
/// the translations' order, the first being the one the slides are numbered by). `reading` is
/// how the operator's language is decided: the session's when the words say nothing of one, or
/// the language chosen on the Bible page.
///
/// A reference gives its passage, read as the Bible view reads it (so it is the passage its
/// slides will be: its numbers in the numbering of the language typed), named in the language
/// it was typed in, numbered as it numbers, and quoted from the first Bible in use of that
/// language (the first Bible when that language has none). Anything else of three
/// letters or more is searched for as words in the Bibles written in their alphabet (all of
/// them, in order, when none is): the first verses holding them, from the first Bible that has
/// any, then the next, up to [`VERSES_LISTED`] in all. With a language chosen, each row is
/// named and quoted in it (and tagged with the Bible quoted), whatever Bible found it.
pub fn search_bibles(typed: &str, bibles: &[(String, Arc<Bible>)], reading: &Reading) -> Vec<BibleRow> {
    use crate::bible_language::{language_of, reading_typed, search_order};
    let session = reading.session.as_str();
    let typed = typed.trim();
    let Some((_, lead)) = bibles.first() else { return Vec::new() };
    let languages: Vec<String> = bibles.iter().map(|(_, bible)| language_of(&bible.info.language)).collect();
    let in_use: Vec<&Bible> = bibles.iter().map(|(_, bible)| bible.as_ref()).collect();
    if names_a_passage(typed)
        && let Ok(reference) = sp_bible::read_reference(typed, &lead.info.language)
    {
        // Read in the numbering of the language it was typed in, whatever the language chosen
        // (see `bible::numbering_of`), as the first Bible numbers it.
        let typed_in = crate::bible_language::typed_bible(&reference.languages, session, &languages).1;
        let by_lead = sp_bible::Counted::from(&**lead);
        let counted = typed_in.as_deref().map_or(by_lead, |in_| crate::bible::numbering_of(in_, &in_use));
        let range = match crate::bible::hold_reference(reference.range, counted) {
            HeldReference::Valid(range) | HeldReference::Shortened { range, .. } => range,
            HeldReference::MissingChapter { .. } => return Vec::new(),
        };
        let range = crate::bible::renumber(range, counted, by_lead);
        let verses = lead.verses(range);
        let (Some((first, words)), Some((last, _))) = (verses.first(), verses.last()) else { return Vec::new() };
        let (reader, language) = reading_typed(&reference.languages, reading, &languages);
        let reader_bible = &bibles[reader].1;
        // The operator's words: the same verse in their Bible, as the slides line it up.
        let there = sp_bible::convert(*first, &**lead, &**reader_bible);
        let line = reader_bible.verse(there).unwrap_or(words);
        let lookup = lead.label(*first, *last);
        let named = |language: &str, read: bool| crate::bible::named_in(&lookup, by_lead, language, &in_use, read);
        let kept = typed_in.as_deref().map_or_else(|| lookup.clone(), |in_| named(in_, false));
        return vec![BibleRow {
            title: named(&languages[reader], true),
            tag: t("notices.find.bible_tag", "BIBLE").to_owned(),
            line: line.to_owned(),
            kept,
            kept_in: counted.into(),
            lookup,
            language,
            passage: true,
        }];
    }
    let mut rows = Vec::new();
    if typed.chars().count() < LEAST_LETTERS {
        return rows;
    }
    let order = search_order(typed, session, &languages).unwrap_or_else(|| (0..bibles.len()).collect());
    for at in order {
        let (short, bible) = &bibles[at];
        for (place, words) in verses_holding(bible, typed, VERSES_LISTED - rows.len()) {
            // Opened as the first Bible numbers it, which the slides follow.
            let there = sp_bible::convert(place, &**bible, &**lead);
            let (quoted, (short, line)) = in_chosen(reading, &languages, bibles, there, at, (short, words));
            // Named as the Bible quoted numbers it (the verse found, as it is there); kept as the
            // Bible it was found in has it.
            let named = if quoted == at { place } else { sp_bible::convert(there, &**lead, &*bibles[quoted].1) };
            rows.push(BibleRow {
                title: sp_bible::reading_label(&languages[quoted], named, named),
                tag: tf("notices.find.bible_tag.from", "BIBLE \u{b7} {bible}", &[("bible", &short.to_uppercase())]),
                line: line.to_owned(),
                lookup: lead.label(there, there),
                kept: sp_bible::label_in(&languages[at], place, place),
                kept_in: sp_bible::Counted::from(&**bible).into(),
                language: Some(languages[at].clone()).filter(|language| !language.is_empty()),
                passage: false,
            });
        }
        if rows.len() >= VERSES_LISTED {
            break;
        }
    }
    rows
}

/// The first verses of a Bible that hold every one of the words typed, compared as the library's
/// search compares words (`catalog::fold_for_search`: case, ё and е, accents, stress marks and
/// punctuation make no difference): those holding the words together as typed come first, then
/// those holding each of them somewhere, each in Bible order.
pub fn verses_holding<'a>(bible: &'a Bible, typed: &str, limit: usize) -> Vec<(sp_bible::VerseRef, &'a str)> {
    let phrase = crate::catalog::fold_for_search(typed);
    if phrase.is_empty() {
        return Vec::new();
    }
    let wanted: Vec<&str> = phrase.split(' ').collect();
    let (mut together, mut apart) = (Vec::new(), Vec::new());
    for (place, text) in bible.all() {
        let folded = crate::catalog::fold_for_search(text);
        if folded.contains(&phrase) {
            together.push((place, text));
        } else if wanted.len() > 1 && apart.len() < limit && wanted.iter().all(|word| folded.contains(word)) {
            apart.push((place, text));
        }
        if together.len() >= limit {
            break;
        }
    }
    together.extend(apart);
    together.truncate(limit);
    together
}

/// How many verses the Bible view's Search lists.
pub const PAGE_VERSES: usize = 60;

/// What the Bible view's Search finds for some words: the verses, and what to say when there
/// are none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageFound {
    pub verses: Vec<crate::bible::FoundVerse>,
    pub message: Option<String>,
}

/// The verse found in the Bible at `found`, as the operator reads it: from the Bible in use of the
/// language chosen, when one is (its place, its short name and its words for the verse, `there`
/// in the first Bible's numbers), else as found.
fn in_chosen<'a>(
    reading: &Reading,
    languages: &[String],
    bibles: &'a [(String, Arc<Bible>)],
    there: sp_bible::VerseRef,
    found: usize,
    as_found: (&'a str, &'a str),
) -> (usize, (&'a str, &'a str)) {
    let Some(chosen) = reading.chosen_in(languages).filter(|chosen| *chosen != found) else { return (found, as_found) };
    let ((short, bible), lead) = (&bibles[chosen], &bibles[0].1);
    let place = sp_bible::convert(there, &**lead, &**bible);
    match bible.verse(place) {
        Some(words) => (chosen, (short.as_str(), words)),
        None => (found, as_found),
    }
}

/// The verses holding the words typed in the Bible view (`bibles` in the translations' order,
/// the first numbering the slides; `reading` how the operator's language is decided): in the Bibles
/// in use written in the words' alphabet (the session's language first), or, with none, in the
/// first translation, up to [`PAGE_VERSES`]. Each verse is named in the language of the Bible
/// it was found in (or in the language chosen, quoted from its Bible), with the numbers of the
/// Bible quoted; it is opened as the first translation numbers it. Where the words typed stand
/// in the words quoted goes with each (`FoundVerse::matched`), for the list to draw them lighter.
pub fn search_page(typed: &str, bibles: &[(String, Arc<Bible>)], reading: &Reading) -> PageFound {
    use crate::bible_language::{language_of, search_order};
    let session = reading.session.as_str();
    let mut found = PageFound::default();
    let typed = typed.trim();
    let Some((_, lead)) = bibles.first() else { return found };
    if typed.is_empty() {
        return found;
    }
    let languages: Vec<String> = bibles.iter().map(|(_, bible)| language_of(&bible.info.language)).collect();
    let order = search_order(typed, session, &languages).unwrap_or_else(|| vec![0]);
    let mut searched = Vec::new();
    for at in order {
        if found.verses.len() >= PAGE_VERSES {
            break;
        }
        let (_, bible) = &bibles[at];
        searched.push(bible.info.name.clone());
        let language = &languages[at];
        for (place, words) in verses_holding(bible, typed, PAGE_VERSES - found.verses.len()) {
            // The verse as the first translation numbers it, which the slides follow.
            let there = sp_bible::convert(place, &**bible, &**lead);
            let as_found = (bible.info.short.as_str(), words);
            let (quoted, (short, words)) = in_chosen(reading, &languages, bibles, there, at, as_found);
            // Named as the Bible quoted numbers it: the verse found, as it is there.
            let named = &languages[quoted];
            let at_quoted = if quoted == at { place } else { sp_bible::convert(there, &**lead, &*bibles[quoted].1) };
            found.verses.push(crate::bible::FoundVerse {
                reference: sp_bible::reading_label(named, at_quoted, at_quoted),
                chapter: format!("{} {}", sp_bible::reading_book_name(at_quoted.book, named, true), at_quoted.chapter),
                matched: crate::catalog::found_in(words, typed),
                words: words.to_owned(),
                bible: short.to_owned(),
                language: language.clone(),
                kept: lead.label(there, there),
                kept_chapter: format!("{} {}", lead.book_name(there.book), there.chapter),
            });
        }
    }
    if found.verses.is_empty() {
        found.message = Some(match searched.as_slice() {
            [one] => tf("notices.find.nothing_in", "Nothing in the {bible} has those words.", &[("bible", one)]),
            _ => t("notices.find.nothing", "None of the Bibles in use has those words.").to_owned(),
        });
    }
    found
}

/// What was asked: the words typed, which Bibles (by their ids, in order), and how the
/// operator's language is decided (the session's, and a language chosen).
type Asked = (String, Vec<String>, Reading);

/// How a finder answers: what is typed, in the Bibles read, in the operator's language.
type Search<T> = fn(&str, &[(String, Arc<Bible>)], &Reading) -> T;

/// An answer from a finder's thread.
struct Answer<T> {
    rows: T,
    /// Bibles read for the first time on the way, for the shelf to keep.
    read: Vec<(ReadFrom, Arc<Bible>)>,
}

struct Job<T> {
    asked: Asked,
    bibles: Vec<BibleReader>,
    search: Search<T>,
}

/// Reads the Bibles a job names and searches them.
fn answer<T>(job: Job<T>) -> Answer<T> {
    let mut read = Vec::new();
    let mut bibles = Vec::new();
    for reader in job.bibles {
        let (from, short, fresh) = (reader.read_from(), reader.short.clone(), reader.loaded.is_none());
        if let Ok(bible) = reader.read() {
            if fresh {
                read.push((from, bible.clone()));
            }
            bibles.push((short, bible));
        }
    }
    Answer { rows: (job.search)(&job.asked.0, &bibles, &job.asked.2), read }
}

/// Bible results found on a thread of their own, asked for as the words change and taken when
/// they come: the find box's (by default), or the Bible view's Search's (`Finder::new` with
/// [`search_page`]).
pub struct Finder<T = Vec<BibleRow>> {
    asker: Asker<Asked, Answer<T>>,
    search: Search<T>,
}

impl Default for Finder {
    fn default() -> Finder {
        Finder::new(search_bibles)
    }
}

impl Finder {
    /// The find box's Bible results for what is typed (see [`Finder::answer`]).
    pub fn rows(
        &mut self,
        typed: &str,
        in_use: &[String],
        reading: &Reading,
        bibles: impl FnOnce() -> Vec<BibleReader>,
        wake: &egui::Context,
    ) -> Result<Option<&[BibleRow]>, SearchFailed> {
        self.answer(typed, in_use, reading, bibles, wake).map(|rows| rows.map(Vec::as_slice))
    }
}

impl<T: Send + 'static> Finder<T> {
    /// A finder that answers with `search`.
    pub fn new(search: Search<T>) -> Finder<T> {
        Finder { asker: Asker::new("find"), search }
    }

    /// The results for what is typed, `Ok(None)` while still looking, or `Err` on failure. Asks for
    /// them when the words, the Bibles in use or the operator's language have changed (`bibles`
    /// is called only then). Never waits.
    pub fn answer(
        &mut self,
        typed: &str,
        in_use: &[String],
        reading: &Reading,
        bibles: impl FnOnce() -> Vec<BibleReader>,
        wake: &egui::Context,
    ) -> Result<Option<&T>, SearchFailed> {
        let current = |asked: &Asked| asked.0 == typed && asked.1 == in_use && asked.2 == *reading;
        let search = self.search;
        let ask = || {
            let asked: Asked = (typed.to_owned(), in_use.to_vec(), reading.clone());
            let job = Job { asked: asked.clone(), bibles: bibles(), search };
            (asked, Box::new(move || answer(job)) as Work<Answer<T>>)
        };
        self.asker.answer(current, ask, wake).map(|answer| answer.map(|answer| &answer.rows))
    }

    /// The Bibles read for the first time by the last answer, for the shelf to keep so they are
    /// not read again.
    pub fn take_read(&mut self) -> Vec<(ReadFrom, Arc<Bible>)> {
        self.asker.have.as_mut().map(|answer| std::mem::take(&mut answer.read)).unwrap_or_default()
    }
}

#[cfg(test)]
impl<T: Send + 'static> Finder<T> {
    pub(crate) fn hold_worker(&mut self) -> impl FnMut() + use<T> {
        let mut reply = self.asker.hold_worker();
        move || reply(None)
    }
}

/// What works out a question's answer, on the asker's thread.
pub type Work<T> = Box<dyn FnOnce() -> T + Send>;

type Reply<T> = (u64, Option<T>);

#[derive(Debug)]
pub struct SearchFailed;

/// A question for an asker's thread: what is asked, the work that answers it, and the window
/// to wake when it is answered.
struct Question<T> {
    number: u64,
    work: Work<T>,
    wake: crate::repaints::WakeLoop,
}

impl<T> Question<T> {
    fn run(self, arrived: &Mutex<Option<Reply<T>>>) {
        let Self { number, work, wake } = self;
        let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).ok();
        if let Ok(mut arrived) = arrived.lock() {
            *arrived = Some((number, found));
        }
        wake.wake();
    }
}

/// Answers worked out on a thread of their own, for a window that must never wait: asked for
/// when the question changes and taken when they come. The thread sleeps between questions,
/// answers only the newest of those waiting, and ends when the window does.
pub struct Asker<Q, T> {
    /// The thread's name.
    name: &'static str,
    /// What was last asked.
    asked: Option<Q>,
    /// When it was asked, until its answer has been taken.
    asked_at: Option<std::time::Instant>,
    number: u64,
    /// The current question's answer, once the window has taken it.
    have: Option<T>,
    failed: bool,
    arrived: Arc<Mutex<Option<Reply<T>>>>,
    questions: Option<Sender<Question<T>>>,
    #[cfg(test)]
    inline: bool,
}

impl<Q, T: Send + 'static> Asker<Q, T> {
    /// An asker whose thread, once started, is named `name`.
    pub fn new(name: &'static str) -> Asker<Q, T> {
        Asker {
            name,
            asked: None,
            asked_at: None,
            number: 0,
            have: None,
            failed: false,
            arrived: Arc::new(Mutex::new(None)),
            questions: None,
            #[cfg(test)]
            inline: true,
        }
    }

    #[cfg(test)]
    pub(crate) fn use_worker(&mut self) {
        self.inline = false;
    }

    #[cfg(test)]
    pub(crate) fn hold_worker(&mut self) -> impl FnMut(Option<Work<T>>) + use<Q, T> {
        self.use_worker();
        let (questions, waiting) = channel::<Question<T>>();
        self.questions = Some(questions);
        let arrived = self.arrived.clone();
        move |work| {
            let mut question = waiting.try_recv().expect("a question is waiting");
            if let Some(work) = work {
                question.work = work;
            }
            question.run(&arrived);
        }
    }

    /// Forget the current question so asking it again requires a fresh reply.
    pub fn clear(&mut self) {
        self.asked = None;
        self.have = None;
        self.failed = false;
    }

    /// The answer to the question `current` recognises, `Ok(None)` while still looking, or
    /// `Err` on failure. When the question last asked is another, `ask` gives this one and the
    /// work that answers it (it is called only then). Never waits.
    pub fn answer(
        &mut self,
        current: impl Fn(&Q) -> bool,
        ask: impl FnOnce() -> (Q, Work<T>),
        ctx: &egui::Context,
    ) -> Result<Option<&mut T>, SearchFailed> {
        if !self.asked.as_ref().is_some_and(&current) {
            let (asked, work) = ask();
            self.asked = Some(asked);
            self.number += 1;
            self.have = None;
            self.failed = false;
            #[cfg(test)]
            if self.inline {
                // Window tests have their answer at once by default.
                self.have = Some(work());
                return Ok(self.have.as_mut());
            }
            self.asked_at = Some(std::time::Instant::now());
            self.failed = !self.send(Question { number: self.number, work, wake: crate::repaints::waker(ctx) });
        }
        if let Some((number, answer)) = self.arrived.lock().ok().and_then(|mut arrived| arrived.take())
            && number == self.number
        {
            self.failed = answer.is_none();
            self.have = answer;
            // Testing aid: SOFTPRESENTER_LOG_KEYS (see `log_keys`): from the words typed to what
            // they find, taken by the window for the frame it is drawing.
            if let Some(asked_at) = self.asked_at.take().filter(|_| crate::log_keys()) {
                let took = asked_at.elapsed().as_millis();
                crate::applog::event("keys", &format!("{}: answered {took} ms after it was asked", self.name));
            }
        }
        if self.failed { Err(SearchFailed) } else { Ok(self.have.as_mut()) }
    }

    /// Hands a question to the thread, starting it when needed. Says whether it was sent.
    fn send(&mut self, question: Question<T>) -> bool {
        if self.questions.is_none() {
            let (questions, waiting) = channel::<Question<T>>();
            let arrived = self.arrived.clone();
            let spawned = std::thread::Builder::new().name(self.name.to_owned()).spawn(move || {
                while let Ok(mut question) = waiting.recv() {
                    // What was asked since is all that matters.
                    while let Ok(newer) = waiting.try_recv() {
                        question = newer;
                    }
                    question.run(&arrived);
                }
            });
            if spawned.is_ok() {
                self.questions = Some(questions);
            }
        }
        if self.questions.as_ref().is_some_and(|questions| questions.send(question).is_ok()) {
            true
        } else {
            self.questions = None;
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_reply_never_replaces_the_current_reply() {
        let ctx = egui::Context::default();
        let mut asker = Asker::new("test find");
        asker.use_worker();
        // Control the order in which the window sees replies without scheduling a thread.
        let (questions, waiting) = channel();
        asker.questions = Some(questions);
        let ask = |typed| (typed, Box::new(|| "unused") as Work<&str>);
        assert_eq!(asker.answer(|typed| *typed == "a", || ask("a"), &ctx).unwrap(), None);
        let first = waiting.try_recv().unwrap().number;
        assert_eq!(asker.answer(|typed| *typed == "ab", || ask("ab"), &ctx).unwrap(), None);
        let second = waiting.try_recv().unwrap().number;
        *asker.arrived.lock().unwrap() = Some((first, Some("first")));
        assert_eq!(asker.answer(|typed| *typed == "ab", || panic!("already asked"), &ctx).unwrap(), None);
        *asker.arrived.lock().unwrap() = Some((second, Some("second")));
        assert_eq!(
            asker.answer(|typed| *typed == "ab", || panic!("already asked"), &ctx).unwrap().copied(),
            Some("second")
        );
        *asker.arrived.lock().unwrap() = Some((first, Some("first")));
        assert_eq!(
            asker.answer(|typed| *typed == "ab", || panic!("already asked"), &ctx).unwrap().copied(),
            Some("second")
        );
        // Backspacing to an earlier query still calls for a fresh reply.
        *asker.arrived.lock().unwrap() = Some((first, Some("first")));
        assert_eq!(asker.answer(|typed| *typed == "a", || ask("a"), &ctx).unwrap(), None);
    }

    #[test]
    fn a_failed_answer_stops_waiting_and_the_next_question_can_succeed() {
        let ctx = egui::Context::default();
        let mut asker = Asker::new("test find");
        let mut reply = asker.hold_worker();
        let ask = |typed| (typed, Box::new(|| "found") as Work<&str>);
        assert!(matches!(asker.answer(|typed| *typed == "a", || ask("a"), &ctx), Ok(None)));
        reply(Some(Box::new(|| panic!("search failed"))));
        assert!(matches!(asker.answer(|typed| *typed == "a", || panic!("already asked"), &ctx), Err(SearchFailed)));
        assert!(matches!(asker.answer(|typed| *typed == "ab", || ask("ab"), &ctx), Ok(None)));
        reply(None);
        assert_eq!(
            asker.answer(|typed| *typed == "ab", || panic!("already asked"), &ctx).unwrap().copied(),
            Some("found")
        );
    }

    /// The Bibles that come with the app, read.
    fn shipped() -> Vec<(String, Arc<Bible>)> {
        let mut shelf = crate::bible::Shelf::shipped();
        (0..shelf.bibles.len())
            .map(|at| (shelf.bibles[at].short.clone(), shelf.get(at).expect("a shipped Bible reads")))
            .collect()
    }

    /// The shipped Bibles named, in that order.
    fn these(names: &[&str]) -> Vec<(String, Arc<Bible>)> {
        let all = shipped();
        names.iter().map(|name| all.iter().find(|(short, _)| short == name).expect("shipped").clone()).collect()
    }

    /// A Bible made for a test, with words written for it.
    fn made(short: &str, language: &str, lines: &str) -> (String, Arc<Bible>) {
        let info = sp_bible::Info {
            id: short.to_lowercase(),
            name: format!("Test {short}"),
            short: short.to_owned(),
            language: language.to_owned(),
            terms: "Written for a test".to_owned(),
            credit: String::new(),
            source: "a test".to_owned(),
            numbering: sp_bible::Numbering::English,
            loose: false,
        };
        (short.to_owned(), Arc::new(Bible::from_verse_lines(info, lines, str::to_owned)))
    }

    #[test]
    fn a_reference_gives_its_passage_named_in_the_language_typed() {
        // The King James Version first, as the shipped Bibles are listed.
        let bibles = shipped();
        for typed in ["John 3:16-18", "jn 3:16-18"] {
            let rows = search_bibles(typed, &bibles, &Reading::auto("en"));
            assert_eq!(rows.len(), 1, "{typed}");
            assert_eq!((rows[0].title.as_str(), rows[0].tag.as_str()), ("John 3:16-18", "BIBLE"), "{typed}");
            assert_eq!((rows[0].lookup.as_str(), rows[0].language.as_deref()), ("John 3:16-18", Some("en")));
            assert!(rows[0].line.starts_with("For God so loved the world"), "{}", rows[0].line);
        }
        // Typed in Russian: named and quoted in Russian; looked up as the first Bible names it.
        let russian = search_bibles("Ин 3:16-18", &bibles, &Reading::auto("en"));
        assert_eq!((russian[0].title.as_str(), russian[0].lookup.as_str()), ("От Иоанна 3:16-18", "John 3:16-18"));
        assert!(russian[0].line.starts_with("Ибо так возлюбил"), "{}", russian[0].line);
        assert_eq!(russian[0].language.as_deref(), Some("ru"));
        // Typed in Ukrainian with no Ukrainian Bible in use: the first Bible.
        let ukrainian = search_bibles("Ів 3:16-18", &bibles, &Reading::auto("en"));
        assert_eq!(ukrainian[0].title, "John 3:16-18");
        assert!(ukrainian[0].line.starts_with("For God so loved"));
        // A chapter alone is the whole chapter.
        let psalm = search_bibles("ps 23", &bibles, &Reading::auto("en"));
        assert_eq!(psalm.len(), 1);
        assert!(psalm[0].title.ends_with("23:1-6"), "{}", psalm[0].title);
        // A book alone, or a book that is a number and a name, is not offered whole.
        assert!(search_bibles("john", &bibles, &Reading::auto("en")).iter().all(|row| !row.passage));
        assert!(search_bibles("1 john", &bibles, &Reading::auto("en")).iter().all(|row| !row.passage));
    }

    #[test]
    fn a_single_verse_is_looked_up_alone_found_by_a_reference_or_by_its_words() {
        // The Bible page then makes its slides its chapter's (see `bible::page_deck`); what is
        // looked up, and what a playlist keeps, is the verse.
        let bibles = these(&["KJV", "SYN"]);
        let verse = &search_bibles("gen 1 4", &bibles, &Reading::auto("en"))[0];
        assert_eq!(verse.lookup, "Genesis 1:4");
        assert_eq!(search_bibles("jn 3:16-18", &bibles, &Reading::auto("en"))[0].lookup, "John 3:16-18");
        // A verse found by its words: as the first Bible numbers it.
        let found = search_bibles("valley of the shadow of death", &bibles, &Reading::auto("en"));
        assert!(found.iter().any(|row| row.lookup == "Psalms 23:4" && !row.passage), "{found:?}");
        // With the Synodal first, its numbers and names.
        let russian_first = these(&["SYN", "KJV"]);
        assert_eq!(search_bibles("Быт 1 4", &russian_first, &Reading::auto("ru"))[0].lookup, "Бытие 1:4");
    }

    #[test]
    fn with_russian_first_an_english_reference_is_read_in_english() {
        let bibles = these(&["SYN", "KJV"]);
        let genesis = search_bibles("gen 1 1", &bibles, &Reading::auto("ru"));
        assert_eq!((genesis[0].title.as_str(), genesis[0].lookup.as_str()), ("Genesis 1:1", "Бытие 1:1"));
        assert!(genesis[0].line.starts_with("In the beginning"), "{}", genesis[0].line);
        let russian = search_bibles("Быт 1 1", &bibles, &Reading::auto("en"));
        assert_eq!((russian[0].title.as_str(), russian[0].lookup.as_str()), ("Бытие 1:1", "Бытие 1:1"));
        assert!(russian[0].line.starts_with("В начале"));
        // Numbers follow the language typed: "Psalm 23" in English is the English 23rd psalm,
        // the Synodal 22nd, kept as it was typed with the English numbering beside it.
        let psalm = search_bibles("Psalm 23:1", &bibles, &Reading::auto("en"));
        assert_eq!((psalm[0].title.as_str(), psalm[0].lookup.as_str()), ("Psalm 23:1", "Псалтирь 22:1"));
        assert!(psalm[0].line.contains("The LORD is my shepherd"), "{}", psalm[0].line);
        let kjv = KeptIn { numbering: sp_bible::Numbering::English, bible: Some("kjv".to_owned()) };
        assert_eq!((psalm[0].kept.as_str(), &psalm[0].kept_in), ("Psalms 23:1", &kjv));
        // Typed in Russian: the Synodal's numbers, the same verse.
        let russian = search_bibles("Пс 22:1", &bibles, &Reading::auto("ru"));
        assert_eq!((russian[0].title.as_str(), russian[0].lookup.as_str()), ("Псалом 22:1", "Псалтирь 22:1"));
    }

    #[test]
    fn the_passage_row_holds_a_verse_to_its_chapter() {
        let bibles = these(&["SYN", "KJV"]);
        let reading = Reading::auto("en");
        let rows = search_bibles("Psalm 20:11", &bibles, &reading);
        let [row] = rows.as_slice() else { panic!("expected one passage, got {rows:?}") };
        assert!(row.passage);
        assert_eq!(
            (row.title.as_str(), row.lookup.as_str(), row.kept.as_str()),
            ("Psalm 20:9", "Псалтирь 19:10", "Psalms 20:9")
        );
        assert!(search_bibles("Psalm 151", &bibles, &reading).is_empty());
        // A chapter whose last verses are in another chapter of the first Bible.
        let romans = search_bibles("Romans 16", &bibles, &reading);
        assert_eq!(romans.len(), 1);
        assert!(romans[0].passage && romans[0].lookup.ends_with(" 16:1-24"), "{}", romans[0].lookup);
    }

    #[test]
    fn a_name_spelt_alike_in_russian_and_ukrainian_follows_the_session() {
        let russian = made("RT", "ru", "PSA 23:1 Слова русского теста\nJOH 3:16 Русский тест");
        let ukrainian = made("UT", "uk", "PSA 23:1 Слова українського тесту\nJOH 3:16 Український тест");
        let bibles = vec![russian, ukrainian];
        assert!(search_bibles("Пс 23:1", &bibles, &Reading::auto("uk"))[0].line.contains("українського"));
        assert!(search_bibles("Пс 23:1", &bibles, &Reading::auto("ru"))[0].line.contains("русского"));
        // Neither: the first in the translations; named in its language.
        let row = &search_bibles("Пс 23:1", &bibles, &Reading::auto("en"))[0];
        assert_eq!((row.title.as_str(), row.language.as_deref()), ("Псалом 23:1", Some("ru")));
        // Clearly Ukrainian: the Ukrainian Bible, whatever the session.
        let row = &search_bibles("Ів 3:16", &bibles, &Reading::auto("ru"))[0];
        assert_eq!((row.title.as_str(), row.line.as_str()), ("Від Івана 3:16", "Український тест"));
    }

    #[test]
    fn words_are_searched_for_in_the_bibles_of_their_alphabet() {
        // The Russian Synodal first: English words are looked for in the English Bible.
        let bibles = these(&["SYN", "KJV"]);
        let rows = search_bibles("valley of the shadow", &bibles, &Reading::auto("ru"));
        assert!(!rows.is_empty() && rows.len() <= VERSES_LISTED);
        assert!(rows.iter().all(|row| row.tag == "BIBLE \u{b7} KJV" && !row.passage), "{rows:?}");
        // Verses holding the words together come before those holding them apart.
        assert!(rows[0].line.to_lowercase().contains("valley of the shadow"), "{rows:?}");
        // Named in English with the numbers of the Bible it was found in, and opened as the first
        // Bible names it: the English 23rd psalm is the Synodal 22nd.
        let psalm = rows.iter().find(|row| row.line.contains("valley of the shadow of death")).expect("Psalm 23:4");
        assert_eq!((psalm.title.as_str(), psalm.lookup.as_str()), ("Psalm 23:4", "Псалтирь 22:4"));
        assert_eq!(psalm.language.as_deref(), Some("en"));
        // A verse whose words are the end of another of the Synodal's keeps its own number.
        let end = search_bibles("dismissed the assembly", &bibles, &Reading::auto("ru"));
        let end = end.iter().find(|row| row.line.contains("dismissed the assembly")).expect("Acts 19:41");
        assert!(end.title.ends_with(" 19:41") && end.lookup.ends_with(" 19:40"), "{end:?}");
        // Russian words, in the Russian Bible.
        let russian = search_bibles("долиною смертной тени", &bibles, &Reading::auto("en"));
        assert!(!russian.is_empty() && russian.iter().all(|row| row.tag == "BIBLE \u{b7} SYN"), "{russian:?}");
        assert_eq!(russian[0].language.as_deref(), Some("ru"));
        // Fewer than three letters, or nothing any Bible has, finds nothing.
        assert!(search_bibles("of", &bibles, &Reading::auto("en")).is_empty());
        assert!(search_bibles("zzzqqqxxx", &bibles, &Reading::auto("en")).is_empty());
        assert!(search_bibles("valley", &[], &Reading::auto("en")).is_empty());
    }

    #[test]
    fn cyrillic_words_are_looked_for_in_the_sessions_bible_first_and_then_the_other() {
        let russian = made("RT", "ru", "GEN 1:1 любов в начале\nGEN 1:2 любов вторая");
        let ukrainian = made("UT", "uk", "GEN 1:1 любов на початку\nGEN 1:2 любов друга");
        let english = made("ET", "en", "GEN 1:1 love at first");
        let bibles = vec![russian, english, ukrainian];
        let tags = |session: &str| -> Vec<String> {
            search_bibles("любов", &bibles, &Reading::auto(session)).into_iter().map(|row| row.tag).collect()
        };
        assert_eq!(tags("ru"), ["BIBLE \u{b7} RT", "BIBLE \u{b7} RT", "BIBLE \u{b7} UT"]);
        assert_eq!(tags("uk"), ["BIBLE \u{b7} UT", "BIBLE \u{b7} UT", "BIBLE \u{b7} RT"]);
        // No Bible in the words' alphabet: all of them, in the translations' order, as before.
        let only_russian = vec![made("RT", "ru", "GEN 1:1 Аминь, amen")];
        assert_eq!(search_bibles("amen", &only_russian, &Reading::auto("en")).len(), 1);
    }

    #[test]
    fn a_language_chosen_names_and_quotes_every_row_in_it() {
        let bibles = these(&["SYN", "KJV"]);
        let english = Reading { session: "ru".to_owned(), chosen: Some("en".to_owned()) };
        // A reference typed in Russian (the Synodal's numbers), read in English with the English
        // numbers: never a Russian number under an English name.
        let psalm = &search_bibles("Пс 22:1", &bibles, &english)[0];
        assert_eq!((psalm.title.as_str(), psalm.lookup.as_str()), ("Psalm 23:1", "Псалтирь 22:1"));
        assert!(psalm.line.contains("The LORD is my shepherd"), "{}", psalm.line);
        assert_eq!(psalm.language.as_deref(), Some("ru"), "the session goes on in what was typed");
        // Verses found by Russian words: named and quoted in English, tagged with the KJV.
        let rows = search_bibles("долиною смертной тени", &bibles, &english);
        assert!(!rows.is_empty() && rows.iter().all(|row| row.tag == "BIBLE \u{b7} KJV"), "{rows:?}");
        let found = rows.iter().find(|row| row.lookup == "Псалтирь 22:4").expect("the 22nd psalm's fourth verse");
        assert_eq!(found.title, "Psalm 23:4");
        assert!(found.line.contains("valley of the shadow of death"), "{}", found.line);
        // The Bible page's own list, the same way.
        let page = search_page("долиною смертной тени", &bibles, &english);
        let verse = page.verses.iter().find(|verse| verse.kept == "Псалтирь 22:4").expect("found");
        assert_eq!((verse.reference.as_str(), verse.bible.as_str()), ("Psalm 23:4", "KJV"));
        assert_eq!(verse.chapter, "Psalm 23");
        assert!(verse.words.contains("valley of the shadow of death"));
        // Auto as before.
        assert_eq!(search_page("долиною смертной тени", &bibles, &Reading::auto("en")).verses[0].bible, "SYN");
    }

    #[test]
    fn a_search_wants_every_word_whatever_the_case_the_accents_or_the_punctuation() {
        let (_, bible) = made(
            "T",
            "en",
            "GEN 1:1 The lamp was lit, and the room was bright\nGEN 1:2 Bright was the lamp; lit was the room\n\
             GEN 1:3 A room with no lamp\nGEN 1:4 Ещё светит свет\nGEN 1:5 La canción del niño",
        );
        let verses = |typed: &str, limit: usize| -> Vec<u16> {
            verses_holding(&bible, typed, limit).into_iter().map(|(place, _)| place.verse).collect()
        };
        assert_eq!(verses("LAMP room", 10), [1, 2, 3], "every word, whatever its case");
        assert_eq!(verses("lamp bright", 10), [1, 2]);
        // Words together as typed come before words that are only both there; punctuation
        // between them is no matter.
        assert_eq!(verses("lamp lit", 10), [2, 1]);
        assert_eq!(verses("lit and", 10), [1]);
        assert_eq!(verses("lamp", 1), [1]);
        assert_eq!(verses("lamp lit", 1), [2]);
        // ё typed as е, and accents typed or not.
        assert_eq!(verses("еще светит", 10), [4]);
        assert_eq!(verses("ЕЩЁ", 10), [4]);
        assert_eq!(verses("cancion del nino", 10), [5]);
        assert_eq!(verses("Canción", 10), [5]);
        assert!(verses("  ", 10).is_empty());
        assert!(verses("...", 10).is_empty());
    }

    #[test]
    fn the_pages_verses_say_where_the_words_typed_stand_in_them() {
        let english = made(
            "ET",
            "en",
            "GEN 1:1 At first, the lamp was lit\nGEN 1:2 The lamp was lit at first light\nGEN 1:3 First, at the door",
        );
        let russian = made("RT", "ru", "GEN 1:1 Ещё светит свет\nGEN 1:2 Свет ещё не погас\nGEN 1:3 Света еще нет");
        let spanish = made("ST", "es", "GEN 1:1 La canción del niño\nGEN 1:2 El niño canta");
        let bibles = vec![english, russian, spanish];
        // What of each verse is matched, in order, with the Bible quoted.
        let matched = |typed: &str, reading: &Reading| -> Vec<(String, Vec<String>)> {
            search_page(typed, &bibles, reading)
                .verses
                .into_iter()
                .map(|verse| {
                    let places = verse.matched.iter().map(|place| verse.words[place.clone()].to_owned()).collect();
                    (verse.bible, places)
                })
                .collect()
        };
        let from = |bible: &str, pieces: &[&str]| {
            (bible.to_owned(), pieces.iter().map(|piece| (*piece).to_owned()).collect::<Vec<_>>())
        };
        let auto = Reading::auto("en");
        // The phrase where a verse has it, punctuation and case no matter; else each word.
        assert_eq!(
            matched("at first the", &auto),
            [from("ET", &["At first, the"]), from("ET", &["The", "at", "first"]), from("ET", &["First", "at", "the"])]
        );
        // Russian: ё found by е, and е by ё.
        assert_eq!(matched("еще", &auto), [from("RT", &["Ещё"]), from("RT", &["ещё"]), from("RT", &["еще"])]);
        assert_eq!(matched("ещё", &auto)[2], from("RT", &["еще"]));
        // Spanish: accents typed or not.
        assert_eq!(matched("cancion del nino", &auto), [from("ST", &["canción del niño"])]);
        assert_eq!(matched("niño", &auto)[1], from("ST", &["niño"]));
        // Read in another language than the words were found in, the verse quoted does not have
        // them: nothing in it is matched.
        let in_english = Reading { session: "ru".to_owned(), chosen: Some("en".to_owned()) };
        assert_eq!(matched("светит свет", &in_english), [from("ET", &[])]);
    }

    /// Not a check: says how long a one-word search of the Bibles that come with the app takes.
    /// `cargo test --release -p sp-app find::tests::how_long -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement, not a check"]
    fn how_long_a_search_takes() {
        let started = std::time::Instant::now();
        let bibles = shipped();
        eprintln!("reading {} Bibles: {:?}", bibles.len(), started.elapsed());
        for typed in ["shepherd", "zzzqqqxxx", "the", "John 3:16"] {
            let started = std::time::Instant::now();
            let rows = search_bibles(typed, &bibles, &Reading::auto("en"));
            eprintln!("{typed:?}: {} rows in {:?}", rows.len(), started.elapsed());
        }
        // The Bible page's own list, with where the words stand in each verse; then the same in
        // a Bible whose every verse has a letter with an accent, which the search takes apart.
        let lines: String = bibles[0]
            .1
            .all()
            .take(60_000)
            .enumerate()
            .map(|(n, (_, words))| format!("GEN {}:1 é {words}\n", n + 1))
            .collect();
        let accented = vec![made("AT", "es", &lines)];
        for (said, bibles) in [("the page", &bibles), ("accents throughout", &accented)] {
            for typed in ["in the beginning", "zzzqqqxxx", "в начале"] {
                let started = std::time::Instant::now();
                let found = search_page(typed, bibles, &Reading::auto("en"));
                eprintln!("{said}, {typed:?}: {} verses in {:?}", found.verses.len(), started.elapsed());
            }
        }
    }
}
