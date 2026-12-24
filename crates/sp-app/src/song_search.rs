//! The one search for the library's songs: every word typed must be in the song, in any order
//! and over any line's or slide's end, and the best match comes first ([`Rank`]).
//!
//! Each song's title and words are kept folded ([`SongWords`]), made once for each version of the
//! song, so a letter typed folds nothing again. They are made and read on the searches' own
//! threads (`find::Asker`), never on the thread that draws the window.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use sp_engine::Show;
use sp_model::Presentation;

use crate::catalog::fold_for_search;
use crate::home::{HomeState, NumberPlace, NumberTyped, number_and_name};
use crate::kept::{ListKind, SongList, SongOrder, is_song};
use crate::libraries::Library;

/// How well a song matches what is typed: the best first.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rank {
    /// Its number is the one typed, or begins with it.
    Number(NumberPlace),
    /// Its title is what is typed, with or without the song's number in front.
    Exact,
    /// Its title starts with it, with or without the number.
    Starts,
    /// Its title has what is typed as it is typed, from the beginning of a word.
    Phrase,
    /// Its title has it as it is typed, from inside a word.
    Inside,
    /// Every word typed is in its title.
    Title,
    /// Its words have what is typed as it is typed, over a line's end too.
    Together,
    /// Every word typed is somewhere in its title or its words.
    Words,
}

impl Rank {
    /// Whether the song is found by its title (or its number), not by its words.
    pub fn by_title(&self) -> bool {
        !matches!(self, Rank::Together | Rank::Words)
    }
}

/// Every line of a song's words as written, each with its slide.
fn lines(song: &Presentation) -> impl Iterator<Item = (usize, &str)> {
    song.slides().enumerate().flat_map(|(at, (_, slide))| {
        slide.objects.iter().filter_map(sp_model::Object::as_text).flat_map(str::lines).map(move |line| (at, line))
    })
}

/// The first line of a song's words, to tell two songs of one title apart: empty with no words.
pub fn first_line(song: &Presentation) -> &str {
    lines(song).map(|(_, line)| line.trim()).find(|line| !line.is_empty()).unwrap_or_default()
}

/// Whether the operator is picking from a list drawn at `list` in this frame: the button down or
/// let go over it, or a key that moves in it or picks from it. A list still waiting for an
/// answer keeps its rows for that frame, so what is picked is what stood there when it was
/// pressed.
pub fn picking(ctx: &egui::Context, list: Option<egui::Rect>) -> bool {
    use egui::Key;
    ctx.input(|input| {
        let pointer = &input.pointer;
        let over = pointer.latest_pos().zip(list).is_some_and(|(at, list)| list.contains(at));
        (over && (pointer.primary_down() || pointer.primary_released()))
            || [Key::ArrowUp, Key::ArrowDown, Key::Enter].iter().any(|key| input.key_pressed(*key))
            || (input.modifiers.command && input.key_pressed(Key::A))
    })
}

/// A song's title and words folded as searches compare them ([`fold_for_search`]).
struct Folded {
    /// The version of the song they are from. The weak pointer keeps that version's place in
    /// memory taken, so a song at the same address is the same version.
    of: Weak<Presentation>,
    title: Box<str>,
    /// Where the title goes on after the song's number ([`number_and_name`]); 0 with none.
    name: usize,
    /// All its boxes' words, one space between two, so words run on over a line's end. Each box is
    /// folded whole, so whatever one box holds is found here too ([`SongWords::holding`]).
    words: Box<str>,
}

impl Folded {
    fn new(song: &Arc<Presentation>) -> Folded {
        let mut words = String::new();
        for text in song.slides().flat_map(|(_, slide)| slide.objects.iter().filter_map(sp_model::Object::as_text)) {
            let text = fold_for_search(text);
            if !text.is_empty() {
                if !words.is_empty() {
                    words.push(' ');
                }
                words.push_str(&text);
            }
        }
        let title = fold_for_search(&song.title);
        let name = number_and_name(&song.title).map(|(_, name)| fold_for_search(name));
        let name = name.and_then(|name| title.strip_suffix(name.as_str())).map_or(0, str::len);
        Folded { of: Arc::downgrade(song), title: title.into(), name, words: words.into() }
    }

    fn is_of(&self, song: &Arc<Presentation>) -> bool {
        std::ptr::eq(self.of.as_ptr(), Arc::as_ptr(song))
    }
}

/// What is typed to find songs by, made ready once for every song it is tried on.
pub struct Wanted {
    typed: String,
    folded: String,
    /// `folded` with the space before a word.
    word: String,
    number: Option<NumberTyped>,
}

impl Wanted {
    /// `None` when nothing is typed.
    pub fn new(typed: &str) -> Option<Wanted> {
        let typed = typed.trim().to_lowercase();
        let folded = fold_for_search(&typed);
        let word = format!(" {folded}");
        (!typed.is_empty()).then(|| Wanted { folded, word, number: NumberTyped::new(&typed), typed })
    }

    fn words(&self) -> impl Iterator<Item = &str> {
        self.folded.split(' ')
    }

    /// How well a song matches, if it does. What folds to nothing (only punctuation) is looked
    /// for as it was typed. `in_front`: the song is in the library in front, whose songs come
    /// first of those with the same number.
    fn rank(&self, song: &Presentation, folded: &Folded, in_front: bool) -> Option<Rank> {
        if let Some(place) = self.number.as_ref().and_then(|number| number.place(&song.title, in_front)) {
            return Some(Rank::Number(place));
        }
        if self.folded.is_empty() {
            let holds = |text: &str| text.to_lowercase().contains(&self.typed);
            return if holds(&song.title) {
                Some(Rank::Title)
            } else {
                lines(song).any(|(_, line)| holds(line)).then_some(Rank::Together)
            };
        }
        let (title, words) = (&*folded.title, &*folded.words);
        let name = &title[folded.name..];
        if title == self.folded || name == self.folded {
            Some(Rank::Exact)
        } else if title.starts_with(&self.folded) || name.starts_with(&self.folded) {
            Some(Rank::Starts)
        } else if title.contains(&self.word) {
            Some(Rank::Phrase)
        } else if title.contains(&self.folded) {
            Some(Rank::Inside)
        } else if self.words().all(|word| title.contains(word)) {
            Some(Rank::Title)
        } else if !self.words().all(|word| words.contains(word) || title.contains(word)) {
            None
        } else if words.contains(&self.folded) {
            Some(Rank::Together)
        } else {
            Some(Rank::Words)
        }
    }

    /// The line of a song's words, as written, that has the most of what is typed (the first of
    /// those with as many), and its slide.
    pub fn line<'a>(&self, song: &'a Presentation) -> Option<(usize, &'a str)> {
        let mut best = None;
        let mut most = 0;
        for (slide, line) in lines(song) {
            let has = if self.folded.is_empty() {
                usize::from(line.to_lowercase().contains(&self.typed))
            } else {
                let folded = fold_for_search(line);
                if folded.contains(&self.folded) {
                    usize::MAX
                } else {
                    self.words().filter(|word| folded.contains(*word)).count()
                }
            };
            if has > most {
                (best, most) = (Some((slide, line)), has);
            }
        }
        best
    }
}

/// Whether a song is found by what is typed (every song is, with nothing typed).
pub fn finds(typed: &str, song: &Arc<Presentation>) -> bool {
    Wanted::new(typed).is_none_or(|wanted| wanted.rank(song, &Folded::new(song), false).is_some())
}

/// A song found: its place, and where to open it: its first slide with no line when it was found
/// by its title or number, else the slide of the line shown with it.
pub type SongMatch = (usize, usize, Option<String>);
pub type SongMatches = Vec<SongMatch>;

/// A song that holds what is typed together as typed ([`SongWords::holding`]): its place, whether
/// its title (or its number) does, and the slides with a box that does, by their places.
pub type SongHolding = (usize, bool, Vec<usize>);

/// Whether a song holds what is typed together as typed, in its title or in one box of words;
/// what folds to nothing (only punctuation) is looked for as it was typed.
fn holding(song: &Presentation, wanted: &Wanted) -> Option<(bool, Vec<usize>)> {
    let holds = |text: &str| {
        if wanted.folded.is_empty() {
            text.to_lowercase().contains(&wanted.typed)
        } else {
            fold_for_search(text).contains(&wanted.folded)
        }
    };
    let its_number = wanted.number.as_ref().is_some_and(|number| number.place(&song.title, false).is_some());
    let in_title = its_number || holds(&song.title);
    let has = |slide: &sp_model::Slide| slide.objects.iter().filter_map(sp_model::Object::as_text).any(holds);
    let slides: Vec<usize> =
        song.slides().enumerate().filter(|(_, (_, slide))| has(slide)).map(|(index, _)| index).collect();
    (in_title || !slides.is_empty()).then_some((in_title, slides))
}

/// The songs' folded titles and words, by the songs' places, shared by every search of them.
///
/// A song's are made again when the song at its place is another version (edited, brought in
/// again, changed by another program or by sync, put back by Undo), told by the version itself
/// and not by who changed it; those of a song out of the library are let go.
#[derive(Default)]
pub struct SongWords {
    folded: Mutex<Vec<Option<Folded>>>,
    /// They have been asked for ahead of the first search.
    begun: AtomicBool,
}

impl SongWords {
    /// Makes the words ready ahead of the first search, once in a run, on a thread of its own: a
    /// search that comes meanwhile waits for them there, never the window. `left_out` gives the
    /// songs not in the library.
    pub fn prepare(self: &Arc<Self>, songs: &[Arc<Presentation>], left_out: impl FnOnce() -> HashSet<usize>) {
        if cfg!(test) || self.begun.swap(true, Ordering::Relaxed) {
            return;
        }
        let (words, songs, left_out) = (Arc::clone(self), songs.to_vec(), left_out());
        // With no thread to be had, the first search makes them.
        let _ = std::thread::Builder::new().name("song words".to_owned()).spawn(move || {
            drop(words.ready(&songs, |at| !left_out.contains(&at)));
        });
    }

    /// The folded words of these songs, made for those that lack them. `listed` says which are
    /// in the library at all.
    fn ready(
        &self,
        songs: &[Arc<Presentation>],
        listed: impl Fn(usize) -> bool,
    ) -> MutexGuard<'_, Vec<Option<Folded>>> {
        let mut ready = self.folded.lock().unwrap_or_else(PoisonError::into_inner);
        ready.resize_with(songs.len(), || None);
        for (at, (song, folded)) in songs.iter().zip(ready.iter_mut()).enumerate() {
            if !listed(at) {
                *folded = None;
            } else if folded.as_ref().is_none_or(|folded| !folded.is_of(song)) {
                *folded = Some(Folded::new(song));
            }
        }
        ready
    }

    /// Every song listed that matches, with how well, in the order the songs are in.
    fn found(
        &self,
        songs: &[Arc<Presentation>],
        listed: impl Fn(usize) -> bool,
        in_front: impl Fn(usize) -> bool,
        wanted: &Wanted,
    ) -> Vec<(Rank, usize)> {
        let ready = self.ready(songs, listed);
        let mut found = Vec::new();
        for (at, (song, folded)) in songs.iter().zip(ready.iter()).enumerate() {
            #[cfg(test)]
            SONGS_EXAMINED.with(|examined| examined.set(examined.get() + 1));
            if let Some(rank) = folded.as_ref().and_then(|folded| wanted.rank(song, folded, in_front(at))) {
                found.push((rank, at));
            }
        }
        found
    }

    /// Every song listed that holds what is typed together as typed, in the order the songs are in,
    /// with every slide that does: `sp search`'s answer. Only a song whose kept words have it is
    /// read slide by slide; the others are passed over with nothing folded.
    pub fn holding(
        &self,
        songs: &[Arc<Presentation>],
        listed: impl Fn(usize) -> bool,
        typed: &str,
    ) -> Vec<SongHolding> {
        let Some(wanted) = Wanted::new(typed) else { return Vec::new() };
        let may_hold = |song: &Presentation, folded: &Folded| {
            wanted.folded.is_empty()
                || folded.title.contains(&wanted.folded)
                || folded.words.contains(&wanted.folded)
                || wanted.number.as_ref().is_some_and(|number| number.place(&song.title, false).is_some())
        };
        let may: Vec<usize> = {
            let ready = self.ready(songs, listed);
            let kept = songs.iter().zip(ready.iter()).enumerate();
            kept.filter(|(_, (song, folded))| folded.as_ref().is_some_and(|folded| may_hold(song, folded)))
                .map(|(at, _)| at)
                .collect()
        };
        may.into_iter()
            .filter_map(|at| holding(&songs[at], &wanted).map(|(in_title, slides)| (at, in_title, slides)))
            .collect()
    }

    /// The songs a search finds, the best first and each once, at most `limit`: songs that match
    /// as well as each other in the order the songs are in.
    pub fn search(
        &self,
        songs: &[Arc<Presentation>],
        listed: impl Fn(usize) -> bool,
        in_front: impl Fn(usize) -> bool,
        typed: &str,
        limit: usize,
    ) -> SongMatches {
        let Some(wanted) = Wanted::new(typed) else { return Vec::new() };
        let mut found = self.found(songs, listed, in_front, &wanted);
        found.sort();
        found.truncate(limit);
        found
            .into_iter()
            .map(|(rank, at)| {
                if rank.by_title() {
                    return (at, 0, None);
                }
                let (slide, line) = wanted.line(&songs[at]).unwrap_or_default();
                (at, slide, Some(line.to_owned()))
            })
            .collect()
    }
}

/// What the left column's song list is made from, as it was when it was last seen to change: the
/// list is made on a thread of its own, from this.
pub struct ListFrom {
    /// Which one this is (never the same twice): the lists asked of it carry it.
    number: u64,
    epoch: u64,
    songs: Vec<Arc<Presentation>>,
    keys: Arc<Vec<String>>,
    left_out: HashSet<usize>,
    libraries: Arc<Vec<Library>>,
    /// The library listed, by its place; `None` for all the songs.
    listed: Option<usize>,
    copies: Vec<(usize, usize)>,
}

/// `now` as it was kept, or a copy of it when it has changed.
fn kept_or_copied<T: Clone + PartialEq>(before: Option<&Arc<Vec<T>>>, now: &[T]) -> Arc<Vec<T>> {
    before.filter(|before| before.as_slice() == now).map_or_else(|| Arc::new(now.to_vec()), Arc::clone)
}

impl ListFrom {
    /// From the songs as they are now, the keys and libraries of `before` kept where they are
    /// the same.
    pub fn now(show: &Show, state: &HomeState, listed: Option<usize>, before: Option<&ListFrom>) -> ListFrom {
        ListFrom {
            number: before.map_or(0, |before| before.number + 1),
            epoch: state.lists.songs.epoch(),
            songs: show.presentations().to_vec(),
            keys: kept_or_copied(before.map(|before| &before.keys), &state.song_keys),
            left_out: state.hidden_slots().into_iter().chain(state.removed_songs.iter().copied()).collect(),
            libraries: kept_or_copied(before.map(|before| &before.libraries), &state.libraries),
            listed,
            copies: state.copies.clone(),
        }
    }

    /// Whether the songs, the library listed, the libraries and the copies are still these.
    fn is_now(&self, state: &HomeState, listed: Option<usize>) -> bool {
        self.epoch == state.lists.songs.epoch()
            && self.listed == listed
            && self.copies == state.copies
            && *self.libraries == state.libraries
    }
}

/// How the song list is asked for: what is typed in the Filter, the order, and the kind listed.
#[derive(Clone, Debug, PartialEq)]
pub struct ListAsked {
    filter: String,
    order: SongOrder,
    kind: ListKind,
}

impl ListAsked {
    pub fn now(state: &HomeState) -> ListAsked {
        ListAsked { filter: state.filter.clone(), order: state.song_order, kind: state.list_kind }
    }
}

/// The songs the left column lists: how many the library (or All Songs) has, and those that what
/// is typed in the Filter finds, by their place among the songs. The songs found by their number
/// come first, in number order, then those found by their titles, then those found by their
/// words, each of the two in the order chosen. A library's own order is the order it lists its
/// songs in (a songbook's by number), whatever order the songs were loaded in; All Songs' is the
/// order the songs are in.
pub fn song_list(from: &ListFrom, words: &SongWords, asked: &ListAsked) -> SongList {
    let library = from.listed.and_then(|at| from.libraries.get(at));
    let listed = |at: usize| !from.left_out.contains(&at);
    // The songs in the library shown, each with its place in it, found once with a map rather
    // than row by row.
    let in_library: Option<HashMap<usize, usize>> = library.map(|library| {
        let mut places = HashMap::with_capacity(library.songs.len());
        for (place, key) in library.songs.iter().enumerate() {
            places.entry(key.as_str()).or_insert(place);
        }
        from.keys.iter().enumerate().filter_map(|(at, key)| Some((at, *places.get(key.as_str())?))).collect()
    });
    let ranks: Option<HashMap<usize, Rank>> = Wanted::new(&asked.filter).map(|wanted| {
        words.found(&from.songs, listed, |_| false, &wanted).into_iter().map(|(rank, at)| (at, rank)).collect()
    });
    let (mut total, mut songs, mut shown) = (0, 0, Vec::new());
    for (at, song) in from.songs.iter().enumerate() {
        if listed(at) && in_library.as_ref().is_none_or(|places| places.contains_key(&at)) {
            total += 1;
            let is_song = is_song(song);
            songs += usize::from(is_song);
            if asked.kind.lists(is_song) && ranks.as_ref().is_none_or(|ranks| ranks.contains_key(&at)) {
                shown.push(at);
            }
        }
    }
    if let Some(places) = &in_library {
        shown.sort_by_key(|at| places.get(at).copied());
    }
    asked.order.sort(&from.songs, &mut shown);
    // In the list's own order, a copy made this run comes just after its original.
    if asked.order == SongOrder::Listed {
        for (copy, original) in &from.copies {
            if let (Some(at), true) = (shown.iter().position(|at| at == copy), shown.contains(original)) {
                shown.remove(at);
                let after = shown.iter().position(|at| at == original).map_or(shown.len(), |at| at + 1);
                shown.insert(after, *copy);
            }
        }
    }
    let mut by_words = 0;
    if let Some(ranks) = &ranks {
        shown.sort_by_cached_key(|at| match ranks.get(at) {
            Some(Rank::Number(place)) => (0, Some(place.clone())),
            Some(rank) if rank.by_title() => (1, None),
            _ => (2, None),
        });
        by_words = shown.iter().filter(|at| ranks.get(*at).is_some_and(|rank| !rank.by_title())).count();
    }
    // In All Songs, each song's row names the first library it is in.
    let mut tags = Vec::new();
    if library.is_none() && !from.libraries.is_empty() {
        let mut first: HashMap<&str, Arc<str>> = HashMap::new();
        for library in from.libraries.iter().rev() {
            let name: Arc<str> = library.name.as_str().into();
            for key in &library.songs {
                first.insert(key.as_str(), Arc::clone(&name));
            }
        }
        tags = shown.iter().map(|at| first.get(from.keys.get(*at)?.as_str()).cloned()).collect();
    }
    SongList { total, shown, songs, by_words, tags }
}

/// The left column's song list, made on a thread of its own ([`listed_songs`]).
pub struct ListFinder {
    asker: crate::find::Asker<(u64, ListAsked), Arc<SongList>>,
    words: Arc<SongWords>,
    from: Option<Arc<ListFrom>>,
    /// The list shown: the newest there is, kept until the next one comes.
    shown: Arc<SongList>,
    /// The operator's window, told when a list comes; `None` where none is drawn.
    pub window: Option<egui::Context>,
    /// Where the list was drawn last.
    pub place: Option<egui::Rect>,
    /// A newer list than the one shown is on its way.
    pub waiting: bool,
    /// The list couldn't be made.
    pub failed: bool,
}

impl ListFinder {
    pub fn new(words: Arc<SongWords>) -> ListFinder {
        ListFinder {
            asker: crate::find::Asker::new("list library songs"),
            words,
            from: None,
            shown: Arc::default(),
            window: None,
            place: None,
            waiting: false,
            failed: false,
        }
    }

    /// The songs' words, kept folded for every search.
    pub fn words(&self) -> &SongWords {
        &self.words
    }
}

/// The songs the left column lists for the library chosen (or every song, with none chosen), in
/// the order chosen and through the Filter ([`song_list`]). A library chosen that has gone is let
/// go. When any of that changes a new list is made on a thread of its own, and the one shown
/// stays until it comes: never a list for words typed before the last, and never in the frame of
/// a press on the list. With no window drawn (a box with screens only) it is made at once.
pub fn listed_songs(show: &Show, state: &mut HomeState) -> Arc<SongList> {
    let listed = state.library_shown.and_then(|id| state.libraries.iter().position(|library| library.id == id));
    if listed.is_none() {
        state.library_shown = None;
    }
    let asked = ListAsked::now(state);
    let Some(window) = state.song_lists.window.clone() else {
        return Arc::new(song_list(&ListFrom::now(show, state, listed, None), &state.song_lists.words, &asked));
    };
    let from = match state.song_lists.from.take() {
        Some(from) if from.is_now(state, listed) => from,
        before => Arc::new(ListFrom::now(show, state, listed, before.as_deref())),
    };
    #[cfg(test)]
    let afresh = ListFrom::now(show, state, listed, None);
    let finder = &mut state.song_lists;
    finder.from = Some(Arc::clone(&from));
    finder.words.prepare(&from.songs, || from.left_out.clone());
    let picking = finder.waiting && picking(&window, finder.place);
    let words = &finder.words;
    let ask = || {
        let (from, words, wanted) = (Arc::clone(&from), Arc::clone(words), asked.clone());
        let question = (from.number, asked.clone());
        (question, Box::new(move || Arc::new(song_list(&from, &words, &wanted))) as crate::find::Work<Arc<SongList>>)
    };
    let current = |have: &(u64, ListAsked)| have.0 == from.number && have.1 == asked;
    match finder.asker.answer(current, ask, &window) {
        Ok(Some(list)) if !picking => {
            finder.shown = Arc::clone(list);
            (finder.waiting, finder.failed) = (false, false);
            // A list kept too long fails a test rather than showing one that is out of date.
            #[cfg(test)]
            assert_eq!(*finder.shown, song_list(&afresh, &finder.words, &asked), "the song list was out of date");
        }
        Ok(_) => {
            (finder.waiting, finder.failed) = (true, false);
            if picking && !window.input(|input| input.pointer.primary_down()) {
                window.request_repaint();
            }
        }
        Err(_) => {
            finder.shown = Arc::default();
            (finder.waiting, finder.failed) = (false, true);
        }
    }
    Arc::clone(&finder.shown)
}

#[cfg(test)]
impl ListFinder {
    /// The lists wait until the test has them made.
    pub fn hold_worker(&mut self) -> impl FnMut() + use<> {
        let mut reply = self.asker.hold_worker();
        move || reply(None)
    }
}

#[cfg(test)]
thread_local! {
    /// How many songs this thread's searches have looked at.
    pub static SONGS_EXAMINED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// One search of these songs, with nothing kept from another.
#[cfg(test)]
pub fn search_songs(
    songs: &[Arc<Presentation>],
    listed: impl Fn(usize) -> bool,
    in_front: impl Fn(usize) -> bool,
    typed: &str,
) -> SongMatches {
    SongWords::default().search(songs, listed, in_front, typed, usize::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn songs<const N: usize>(songs: [(&str, &str); N]) -> Vec<Arc<Presentation>> {
        songs.map(|(title, words)| Arc::new(sp_model::parse_song_text(title, words))).to_vec()
    }

    fn places(songs: &[Arc<Presentation>], typed: &str) -> Vec<usize> {
        search_songs(songs, |_| true, |_| false, typed).into_iter().map(|(at, ..)| at).collect()
    }

    #[test]
    fn words_are_found_in_any_order_and_over_a_lines_end() {
        let songs = songs([
            ("Evening", "The lamp is low\nand still it burns\n\nUntil the morning\n"),
            ("Morning", "A lamp at dawn\n"),
            ("Свет", "Ещё горит\nсвеча в окне\n"),
        ]);
        // Out of order, with words left out.
        assert_eq!(places(&songs, "burns lamp"), [0]);
        // Over a line's end, and over a slide's.
        assert_eq!(places(&songs, "low and still"), [0]);
        assert_eq!(places(&songs, "burns until"), [0]);
        assert_eq!(places(&songs, "еще горит, СВЕЧА"), [2]);
        // Every word typed must be there: one in the title and one in the words will do.
        assert_eq!(places(&songs, "lamp dawn morning"), [1]);
        assert!(places(&songs, "lamp noon").is_empty());
    }

    #[test]
    fn the_best_match_comes_first_and_each_song_once() {
        let songs = songs([
            ("Apart", "Hill of the light\n"),
            ("Together", "Over the\nlight hill again\n\nLight hill\n"),
            ("The hill of light", "Words\n"),
            ("Light hill in spring", "Words\n"),
            ("Light, hill!", "Words\n"),
        ]);
        assert_eq!(places(&songs, "light hill"), [4, 3, 2, 1, 0]);
    }

    /// Every title with "god" has an "o" too: the one with "o god" comes before them, its number in
    /// front or not, and is never the one left out when only so many are listed.
    #[test]
    fn words_typed_together_find_the_title_that_has_them_so_before_those_with_only_their_letters() {
        let english = [
            "1. God of Glory",
            "2. The God of Love",
            "3. How Great Is Our God",
            "4. God Moves On",
            "5. So God Loved the World",
            "6. Holy God",
            "52. O God, Our Help",
        ];
        let russian = [
            "1. Бог есть любовь",
            "2. Велик наш Бог",
            "3. Славьте Бога",
            "4. Бог нам защита",
            "5. Его Бог хранит",
            "6. Святой Бог",
            "52. О Бог, Ты наша помощь",
        ];
        for (titles, typed) in [(english, "o god"), (russian, "о бог")] {
            let songs = songs(titles.map(|title| (title, "Words\n")));
            let found = SongWords::default().search(&songs, |_| true, |_| false, typed, 6);
            // Then the one that has it from inside a word, then the others as they are.
            assert_eq!(found.into_iter().map(|(at, ..)| at).collect::<Vec<_>>(), [6, 4, 0, 1, 2, 3], "{typed}");
        }
        // A title that is what is typed but for its number comes before one that goes on.
        let songs = songs([("1. Grace alone", "Words\n"), ("Your grace", "Words\n"), ("7. Grace", "Words\n")]);
        assert_eq!(places(&songs, "grace"), [2, 0, 1]);
        assert_eq!(places(&songs, "7 grace"), [2]);
    }

    #[test]
    fn a_song_found_by_its_words_shows_the_line_that_has_the_most_of_them() {
        let songs = songs([("Evening", "The lamp\n\nA river runs\nby the old lamp\n\nThe old river lamp\n")]);
        let found = |typed: &str| search_songs(&songs, |_| true, |_| false, typed);
        assert_eq!(found("lamp"), [(0, 0, Some("The lamp".to_owned()))]);
        assert_eq!(found("lamp old"), [(0, 1, Some("by the old lamp".to_owned()))]);
        assert_eq!(found("river lamp"), [(0, 2, Some("The old river lamp".to_owned()))]);
        assert_eq!(found("evening"), [(0, 0, None)]);
    }

    #[test]
    fn the_words_kept_follow_every_change_to_the_songs() {
        let words = SongWords::default();
        let mut songs = songs([("One", "First\n"), ("Two", "Second\n")]);
        let find = |songs: &[Arc<Presentation>], out: Option<usize>, typed: &str| -> Vec<usize> {
            let found = words.search(songs, |at| Some(at) != out, |_| false, typed, 9);
            found.into_iter().map(|(at, ..)| at).collect()
        };
        assert_eq!(find(&songs, None, "second"), [1]);
        // Edited (or changed by another program, or by sync): another version at its place.
        let before = std::mem::replace(&mut songs[1], Arc::new(sp_model::parse_song_text("Two", "Altered\n")));
        assert!(find(&songs, None, "second").is_empty());
        assert_eq!(find(&songs, None, "altered"), [1]);
        // Undone: the version there was.
        songs[1] = before;
        assert_eq!(find(&songs, None, "second"), [1]);
        // Brought in, deleted, put back.
        songs.push(Arc::new(sp_model::parse_song_text("Three", "Second again\n")));
        assert_eq!(find(&songs, None, "second"), [1, 2]);
        assert_eq!(find(&songs, Some(1), "second"), [2]);
        assert!(words.folded.lock().unwrap()[1].is_none(), "a deleted song's words are let go");
        assert_eq!(find(&songs, None, "second"), [1, 2]);
    }

    /// `sp search` reads only the songs whose kept words have what is typed, and answers as if it
    /// had read them all.
    #[test]
    fn songs_passed_over_by_their_kept_words_never_held_what_is_typed() {
        let songs = songs([
            ("105. Harbour lights", "Lights along\nthe harbour wall\n\nHarbour lights\n"),
            ("Jesús, niño", "Straße im Licht\nJes\u{fa}s lives\n"),
            ("Mark apart", "Cafe\u{301} at dawn\n\u{212b}ngstrom\n"),
            ("Свет", "Ещё го\u{301}рит\nсвеча в окне\n"),
            ("Marks only", "- - -\n... wait\n"),
            ("No words", ""),
        ]);
        let kept = SongWords::default();
        for typed in [
            "lights",
            "along the",
            "wall harbour",
            "HARBOUR, wall",
            "105",
            "10",
            "5",
            "jesus",
            "strasse",
            "cafe",
            "angstrom",
            "ångstrom",
            "еще",
            "горит свеча",
            "o",
            "...",
            "- -",
            "th",
            "nothing here",
        ] {
            for out in [None, Some(0)] {
                let listed = |at: usize| Some(at) != out;
                let wanted = Wanted::new(typed).expect("typed");
                let every: Vec<SongHolding> = (0..songs.len())
                    .filter(|at| listed(*at))
                    .filter_map(|at| holding(&songs[at], &wanted).map(|(title, slides)| (at, title, slides)))
                    .collect();
                assert_eq!(kept.holding(&songs, listed, typed), every, "{typed}, without {out:?}");
            }
        }
        assert_eq!(kept.holding(&songs, |_| true, "along the"), [(0, false, vec![0])], "over a line's end");
        assert!(kept.holding(&songs, |_| true, "wall harbour").is_empty(), "not over a slide's");
    }

    /// How long a search holds the app's main thread, in milliseconds: with every song read anew (as
    /// `sp search` did), with the words kept, and with the limit the web page sends.
    ///
    ///     cargo test --release -p sp-app how_long_a_search_of_six_thousand_songs_takes -- --ignored --nocapture
    #[test]
    #[ignore = "a measurement, run by hand"]
    fn how_long_a_search_of_six_thousand_songs_takes() {
        use std::time::Instant;
        let verse =
            "Morning on the water, slow and wide\nLights along the harbour wall\nAll the boats are lying still\n";
        let songs: Vec<Arc<Presentation>> = (0..6000)
            .map(|n| {
                let words = format!("{}\nA line of song{n}\n", format!("{verse}\n").repeat(6));
                Arc::new(sp_model::parse_song_text(&format!("Hymn number {n}"), &words))
            })
            .collect();
        let kept = SongWords::default();
        let timed = |what: &str, work: &mut dyn FnMut() -> usize| {
            let times: Vec<f64> = (0..5)
                .map(|_| {
                    let began = Instant::now();
                    std::hint::black_box(work());
                    began.elapsed().as_secs_f64() * 1000.0
                })
                .collect();
            let shown: Vec<String> = times.iter().map(|ms| format!("{ms:.1}")).collect();
            println!("{what}: {} ms, {} found", shown.join(" "), work());
        };
        // The first makes the words kept, once in a run.
        let began = Instant::now();
        drop(kept.ready(&songs, |_| true));
        println!("the words of 6000 songs made ready, once: {:.1} ms", began.elapsed().as_secs_f64() * 1000.0);
        for typed in ["th", "harbour", "song4321"] {
            let wanted = Wanted::new(typed).expect("typed");
            timed(&format!("{typed}, every song read anew"), &mut || {
                songs.iter().filter_map(|song| holding(song, &wanted)).count()
            });
            timed(&format!("{typed}, the words kept, no limit"), &mut || kept.holding(&songs, |_| true, typed).len());
            timed(&format!("{typed}, --limit 6"), &mut || kept.search(&songs, |_| true, |_| false, typed, 6).len());
        }
    }

    #[test]
    fn words_are_folded_once_for_each_version_of_a_song() {
        let words = SongWords::default();
        let mut songs = songs([("One", "First\n"), ("Two", "Second\n")]);
        let kept = |songs: &[Arc<Presentation>]| -> Vec<*const u8> {
            let ready = words.ready(songs, |_| true);
            ready.iter().map(|folded| folded.as_ref().expect("listed").words.as_ptr()).collect()
        };
        let first = kept(&songs);
        assert_eq!(kept(&songs), first, "nothing is made again");
        songs[0] = Arc::new(sp_model::parse_song_text("One", "Altered\n"));
        assert_eq!(kept(&songs)[1], first[1], "a song edited leaves the others' words");
    }
}
