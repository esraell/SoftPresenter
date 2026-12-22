//! The rows that make a song on plan and apply (`commands::perform`): `song new` in its five
//! shapes (the title alone, a file's words, words given, one blank slide, and into a playlist
//! with a theme) and `song duplicate`.
//!
//! Each plan reads its words as their handler always did, with the same refusals in the same
//! order, and works out what would be made: a new song's slides from its words (a file's are
//! read as it is planned, at the computer only, once), its theme and library; or the song to
//! copy; and the place in a playlist it goes into. It makes and changes nothing. What is made
//! gets its id and its file only as it is carried out, so a plan names it without them, and the
//! playlist it goes into without the revision it would have.
//!
//! Carrying it out checks first that what the plan was found against is as it was (the song
//! copied, the theme, the library new songs go into, the playlist), and refuses it (`changed`)
//! if not. A song copied is read again first if its file changed outside the app, as finding it
//! by its name always did. The song is then made as the window makes one.

use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use sp_engine::Show;
use sp_model::{Presentation, Theme, Uuid};

use super::perform::{Outcome, Plan, Refusal, Run, Step};
use super::props::as_found;
use super::resolve::Parsed;
use super::songs::library_given;
use crate::control::{Reply, find};
use crate::home::{HomeState, NewSong, NewStart};
use crate::i18n::{tf, tn};
use crate::one_step_cli::{ImportOptions, NewOptions, song_new_options, take_import_options};
use crate::service::{Item, Service, ShowWith};
use crate::service_cli::{put_without_opening, split_at_word};

/// The two halves of the rows that make a song.
pub const RUN: Run = Run { plan, apply };

/// What making a song reads and changes, the app or a test's bench (no test can start the
/// app's windows).
pub(crate) trait Maker {
    /// The libraries, playlists and what the window keeps beside them; none before the app is
    /// ready.
    fn state(&self) -> Option<&HomeState>;
    fn state_mut(&mut self) -> Option<&mut HomeState>;
    fn show(&self) -> &Show;
    /// A song by its name, number or id, as the app has it (`App::find_song_as_is`).
    fn found(&self, typed: &str) -> Result<usize, String>;
    fn themes(&self) -> &[Theme];
    /// The main theme.
    fn main_theme(&self) -> Arc<Theme>;
    /// Whether it is asked from outside this computer: the disk is then never looked at.
    fn outside_call(&self) -> bool;
    /// Whether a song listed other than the one at `but` has this title, case aside.
    fn titled(&self, title: &str, but: Option<usize>) -> bool;
    /// Reads a song's file again when it changed outside the app, as finding it by its name does.
    fn read_again(&mut self, at: usize);
    /// The song asked for, made as New Presentation makes it, into `library`.
    fn make(&mut self, asked: NewSong, library: Option<Uuid>);
    /// The song at `at` copied as its menu's Duplicate copies it, then given `title`: the copy's
    /// place, if one was made.
    fn copy(&mut self, at: usize, title: Option<String>) -> Option<usize>;
}

impl Maker for crate::App {
    fn state(&self) -> Option<&HomeState> {
        self.running.as_ref().map(|running| &running.home_state)
    }

    fn state_mut(&mut self) -> Option<&mut HomeState> {
        self.running.as_mut().map(|running| &mut running.home_state)
    }

    fn show(&self) -> &Show {
        &self.show
    }

    fn found(&self, typed: &str) -> Result<usize, String> {
        self.find_song_as_is(typed)
    }

    fn themes(&self) -> &[Theme] {
        &self.themes
    }

    fn main_theme(&self) -> Arc<Theme> {
        self.theme.clone()
    }

    fn outside_call(&self) -> bool {
        crate::App::outside_call(self)
    }

    fn titled(&self, title: &str, but: Option<usize>) -> bool {
        self.listed_songs().iter().any(|(at, have)| Some(*at) != but && have.eq_ignore_ascii_case(title))
    }

    fn read_again(&mut self, at: usize) {
        self.freshen(at, false);
    }

    fn make(&mut self, asked: NewSong, library: Option<Uuid>) {
        self.with_state(|state| state.new_song_request = Some(asked));
        let given = self.import_library_override.replace(library);
        self.handle_songs();
        self.import_library_override = given;
    }

    fn copy(&mut self, at: usize, title: Option<String>) -> Option<usize> {
        let before = self.show.presentations().len();
        self.with_state(|state| state.song_request = Some((at, crate::home::SongRequest::Duplicate { item: None })));
        self.handle_song_request();
        let copy = (before < self.show.presentations().len()).then(|| self.show.presentations().len() - 1)?;
        if let Some(title) = title {
            self.with_state(|state| state.pending_title = Some((copy, title)));
            self.handle_songs();
            self.save_unsaved();
        }
        Some(copy)
    }
}

/// The plan of a song made.
#[derive(Clone, Debug)]
pub struct Planned {
    what: What,
    spot: Option<Spot>,
}

#[derive(Clone, Debug)]
enum What {
    New(Box<New>),
    /// The song at `at` copied, the copy called `title` if one is given.
    Copy {
        at: usize,
        song: Arc<Presentation>,
        title: Option<String>,
    },
}

/// A new song, as it would be made.
#[derive(Clone, Debug)]
struct New {
    asked: NewSong,
    /// The title it would have, how many slides, and whether they have words of a song's.
    title: String,
    slides: usize,
    has_words: bool,
    /// Whether a song listed already has the title.
    already_named: bool,
    /// The theme read for it: one named, or the main one for a blank slide's template.
    theme: Option<Arc<Theme>>,
    /// The library it goes into (its id and name), and whether that is the one the window shows,
    /// as it is when none is named.
    library: Option<(Uuid, String)>,
    library_shown: bool,
}

/// Where it goes in a playlist: the playlist's place among them and as found, the place in it
/// (1 first), and the theme version a copy shows in, as the item copied from does.
#[derive(Clone, Debug)]
struct Spot {
    list: usize,
    playlist: Service,
    place: usize,
    show_with: Option<ShowWith>,
}

impl Spot {
    fn said(&self) -> String {
        tf(
            "control.plan.song.at_place",
            "It goes in at place {place} in {playlist}.",
            &[("place", &self.place.to_string()), ("playlist", &self.playlist.name)],
        )
    }
}

/// What a copy is called until it is given a name, as Duplicate names it.
fn copy_name(title: &str) -> String {
    tf("notices.copy_name", "{name} copy", &[("name", title)])
}

impl Planned {
    /// What it would do, for a person.
    pub fn words(&self) -> String {
        let mut words = match &self.what {
            What::New(new) => {
                let title = ("title", new.title.as_str());
                let mut words = tn(
                    "control.plan.song.new",
                    new.slides,
                    "Make the presentation {title}, with {n} slide.",
                    "Make the presentation {title}, with {n} slides.",
                    &[title],
                );
                if let Some((_, library)) = &new.library {
                    words.push(' ');
                    words.push_str(&tf(
                        "control.plan.song.into_library",
                        "It goes into the library {library}.",
                        &[("library", library)],
                    ));
                }
                words
            }
            What::Copy { song, title, .. } => {
                let named = title.clone().unwrap_or_else(|| copy_name(&song.title));
                tf(
                    "control.plan.song.duplicate",
                    "Make a copy of {song}, called {title}.",
                    &[("song", &song.title), ("title", &named)],
                )
            }
        };
        if let Some(spot) = &self.spot {
            words.push(' ');
            words.push_str(&spot.said());
        }
        words
    }

    /// The same for a program: the song's `title`; for a new one how many `slides`, the `library`
    /// it goes into, the `theme` it is given (null: the main one), and whether a presentation is
    /// called that already; for a copy the `song` copied (its id, title and revision as found);
    /// and the `playlist` it goes into, with its `place` there (1 first), or null.
    pub fn data(&self) -> Value {
        let mut data = match &self.what {
            What::New(new) => json!({
                "title": new.title,
                "slides": new.slides,
                "library": new.library.as_ref().map(|(id, name)| json!({"id": id.to_string(), "name": name})),
                "theme": new.theme.as_ref().filter(|_| new.asked.theme.is_some())
                    .map(|theme| json!({"id": theme.id.to_string(), "name": theme.name})),
                "already_named": new.already_named,
            }),
            What::Copy { song, title, .. } => json!({
                "song": {"id": song.id.to_string(), "title": song.title, "rev": crate::control::song_rev(song)},
                "title": title.clone().unwrap_or_else(|| copy_name(&song.title)),
            }),
        };
        data["playlist"] = json!(self.spot.as_ref().map(|spot| json!({
            "id": spot.playlist.name, "name": spot.playlist.name, "rev": spot.playlist.rev(), "place": spot.place,
        })));
        data
    }

    /// What it would make or change, as the real call's reply names it in `data.changed`: the
    /// song, without its id and revision, which it gets as it is made (a copy with its title);
    /// then the playlist it goes into, without the revision it would have, as its new item names
    /// the song.
    pub(crate) fn changed(&self) -> Vec<Value> {
        let mut changed = vec![match &self.what {
            What::New(_) => json!({"kind": "song"}),
            What::Copy { song, title, .. } => {
                json!({"kind": "song", "title": title.clone().unwrap_or_else(|| copy_name(&song.title))})
            }
        }];
        if let Some(Spot { playlist, .. }) = &self.spot {
            changed.push(json!({"kind": "playlist", "id": playlist.name, "name": playlist.name}));
        }
        changed
    }
}

fn plan(app: &crate::App, parsed: &Parsed) -> Result<Plan, Refusal> {
    plan_on(app, parsed)
        .map(|planned| Plan { id: parsed.spec.id, step: Step::SongMade(planned) })
        .map_err(|text| Refusal::of(text, "song"))
}

/// The plan of the words of a row that makes a song, with things as `desk` has them.
pub(crate) fn plan_on(desk: &impl Maker, parsed: &Parsed) -> Result<Planned, String> {
    // `--library NAME` (or `none`): the library a new song goes into, instead of the one shown.
    let library = library_given(desk.state(), &parsed.typed)?;
    if parsed.spec.id == "song.duplicate" {
        a_copy(desk, parsed.rest())
    } else {
        a_new_song(desk, parsed.rest(), library)
    }
}

/// `song new TITLE [FILE.txt] | --words TEXT | --blank [--template T] … [--theme T]
/// [--playlist P [at N]]`: New Presentation, in one step. Every other word is the title.
fn a_new_song(desk: &impl Maker, words: &[String], library: Option<Option<Uuid>>) -> Result<Planned, String> {
    let state = desk.state().ok_or("The app isn't ready.")?;
    let (words, options) = song_new_options(words)?;
    let (theme, template, look) = look(desk, &options)?;
    let spot = new_song_spot(state, &options)?;
    let NewOptions { words: given, blank, .. } = options;
    // The file is the last word when it names a file. From a remote page every word is the
    // title: the disk is never looked at.
    let files = !desk.outside_call() && given.is_none() && !blank;
    let (title_words, file) = match words.last() {
        Some(last) if files && words.len() > 1 && Path::new(last).is_file() => (&words[..words.len() - 1], Some(last)),
        // A last word that names a file that isn't there is a mistake, not the title.
        Some(last)
            if files && words.len() > 1 && (last.contains('/') || crate::load::is_importable(Path::new(last))) =>
        {
            return Err(format!("There is no file {last}."));
        }
        _ => (&words[..], None),
    };
    let title = title_words.join(" ");
    if title.trim().is_empty() {
        return Err("song new TITLE [FILE.txt]".to_owned());
    }
    let words = match (file, given) {
        (Some(file), _) => {
            sp_model::decode_text(&std::fs::read(file).map_err(|e| format!("Could not read {file}: {e}"))?)
        }
        (None, Some(given)) => given,
        (None, None) => String::new(),
    };
    let asked = NewSong {
        title: title.trim().to_owned(),
        theme,
        theme_set: theme.is_some(),
        template,
        words,
        focus: false,
        // Into the library: a playlist named (`--playlist`) is given it once it is made, at the
        // place asked, without opening it.
        playlist: None,
        start: if blank { NewStart::Blank } else { NewStart::Words },
        ..NewSong::default()
    };
    // Made as it would be, to say what that is; the real one is made as it is carried out.
    let song = crate::App::make_presentation(&asked, &desk.main_theme(), desk.themes());
    let new = New {
        title: song.title.clone(),
        slides: song.slide_count(),
        has_words: song.slides().any(|(_, slide)| slide.has_song_words()),
        already_named: desk.titled(&song.title, None),
        theme: (theme.is_some() || blank).then_some(look),
        library: library_of(state, library.unwrap_or(state.library_shown)),
        library_shown: library.is_none(),
        asked,
    };
    Ok(Planned { what: What::New(Box::new(new)), spot })
}

/// The library called for, by its id, with its name.
fn library_of(state: &HomeState, library: Option<Uuid>) -> Option<(Uuid, String)> {
    let found = state.libraries.iter().find(|have| Some(have.id) == library)?;
    Some((found.id, found.name.clone()))
}

/// The theme (`None`: the main one) and blank slide's template a new song is made with, as New
/// Presentation's pickers give them, and that theme: the template is one of its slide templates.
fn look(desk: &impl Maker, options: &NewOptions) -> Result<(Option<Uuid>, Option<Uuid>, Arc<Theme>), String> {
    let theme = match options.theme.as_deref() {
        None => None,
        Some(typed) if typed.eq_ignore_ascii_case("main") => None,
        Some(typed) => {
            let names: Vec<String> = desk.themes().iter().map(|theme| theme.name.clone()).collect();
            let ids: Vec<Uuid> = desk.themes().iter().map(|theme| theme.id).collect();
            Some(super::ids::find("theme", &names, &ids, typed)?)
        }
    };
    let look =
        theme.and_then(|at| desk.themes().get(at)).map_or_else(|| desk.main_theme(), |theme| Arc::new(theme.clone()));
    let template = match options.template.as_deref() {
        None => None,
        Some(typed) => {
            let templates: Vec<_> = look.slide_templates().collect();
            let names: Vec<String> = templates.iter().map(|template| template.name.clone()).collect();
            let ids: Vec<Uuid> = templates.iter().map(|template| template.id).collect();
            let at = super::ids::find("template", &names, &ids, typed)
                .map_err(|problem| format!("{problem} The theme {} has: {}.", look.name, names.join(", ")))?;
            Some(templates[at].id)
        }
    };
    Ok((theme.map(|_| look.id), template, look))
}

/// Where `--playlist P [at N]` puts a new song: at the playlist's end unless a place is given.
/// Asked before the song is made, so a place that isn't there makes nothing.
fn new_song_spot(state: &HomeState, options: &NewOptions) -> Result<Option<Spot>, String> {
    let Some((list, place, _)) = crate::one_step_cli::playlist_spot(state, options)? else { return Ok(None) };
    Ok(Some(Spot { list, playlist: state.services.list[list].clone(), place, show_with: None }))
}

/// `song duplicate SONG [as TITLE] [--playlist P [at N]]`: a copy of the song, and with a
/// playlist, in it too: at N, else just after the song's item there, as Duplicate on that item
/// puts it (with the item's theme version), else at its end.
fn a_copy(desk: &impl Maker, words: &[String]) -> Result<Planned, String> {
    let mut words = words.to_vec();
    let ImportOptions { playlist, at: place, name, theme } = take_import_options(&mut words)?;
    if name.is_some() || theme.is_some() {
        return Err("song duplicate SONG [as TITLE] [--playlist P [at N]]".to_owned());
    }
    let (song, title) = split_at_word(&words, "as");
    let at = desk.found(&song.join(" "))?;
    let state = desk.state().ok_or("The app isn't ready.")?;
    let spot = playlist.map(|typed| copy_spot(state, at, &typed, place)).transpose()?;
    let song = desk.show().presentations().get(at).cloned().ok_or("That song is gone.")?;
    let title = title.map(|title| title.trim().to_owned()).filter(|title| !title.is_empty());
    Ok(Planned { what: What::Copy { at, song, title }, spot })
}

/// Where `song duplicate … --playlist P [at N]` puts the copy of the song at `song`.
fn copy_spot(state: &HomeState, song: usize, typed: &str, place: Option<usize>) -> Result<Spot, String> {
    let names: Vec<String> = state.services.list.iter().map(|playlist| playlist.name.clone()).collect();
    let list = find("playlist", &names, typed)?;
    let playlist = state.services.list[list].clone();
    let count = playlist.items.len();
    if let Some(place) = place {
        if !(1..=count + 1).contains(&place) {
            return Err(format!("{} has {count} items; the copy can go at 1 to {}.", names[list], count + 1));
        }
        return Ok(Spot { list, playlist, place, show_with: None });
    }
    let key = state.song_keys.get(song);
    let from = playlist.items.iter().position(|item| matches!(item, Item::Song { key: have, .. } if Some(have) == key));
    let (place, show_with) = match from {
        Some(from) => (from + 2, playlist.items[from].show_with()),
        None => (count + 1, None),
    };
    Ok(Spot { list, playlist, place, show_with })
}

fn apply(app: &mut crate::App, plan: Plan, _by: &crate::By) -> Outcome {
    let Step::SongMade(planned) = plan.step else {
        return Err(Refusal::of(format!("{} isn't a song made.", plan.id), "song"));
    };
    apply_on(app, planned)
}

/// A plan carried out with things as `desk` has them now: refused, with nothing made, when what
/// it was found against has changed since.
pub(crate) fn apply_on(desk: &mut impl Maker, planned: Planned) -> Outcome {
    if let Some(moved) = moved(desk, &planned) {
        return Err(moved);
    }
    let Planned { what, spot } = planned;
    let refused = |text: &str| Refusal::of(text.to_owned(), "song");
    match what {
        What::New(new) => {
            let at = desk.show().presentations().len();
            desk.make(new.asked, new.library.as_ref().map(|(id, _)| *id));
            let song = desk.show().presentations().get(at).cloned().ok_or_else(|| refused("The song is gone."))?;
            let title = ("title", song.title.as_str());
            let mut text = match (new.has_words, &new.library) {
                (true, Some((_, library))) => tf(
                    "remote.song.made_in",
                    "Made the song {title} into the library {library}.",
                    &[title, ("library", library)],
                ),
                (true, None) => tf("remote.song.made", "Made the song {title}.", &[title]),
                (false, Some((_, library))) => tf(
                    "remote.presentation.made_in",
                    "Made the presentation {title} into the library {library}.",
                    &[title, ("library", library)],
                ),
                (false, None) => tf("remote.presentation.made", "Made the presentation {title}.", &[title]),
            };
            if desk.titled(&song.title, Some(at)) {
                text.push(' ');
                text.push_str(&tf(
                    "remote.presentation.already_named",
                    "There was already a presentation called {title}; give its number (sp presentations) to tell them apart.",
                    &[title],
                ));
            }
            if let Some(spot) = &spot
                && put_in(desk, at, spot).is_some()
            {
                text.push_str(&format!(" Put it at place {} in {}.", spot.place, spot.playlist.name));
            }
            let mut reply = Reply::with(text, json!({"id": song.id}));
            reply.changed(json!({"kind": "song", "id": song.id, "rev": crate::control::song_rev(&song)}));
            Ok(reply)
        }
        What::Copy { at, title, .. } => {
            desk.read_again(at);
            let was = desk.show().presentations().get(at).map(|song| song.title.clone()).unwrap_or_default();
            let copy = desk.copy(at, title).ok_or_else(|| refused(&format!("{was} could not be copied.")))?;
            let named = desk.show().presentations().get(copy).map(|song| song.title.clone()).unwrap_or_default();
            let Some(spot) = spot else { return Ok(Reply::done(format!("Copied {was} as {named}."))) };
            put_in(desk, copy, &spot).ok_or_else(|| refused("The copy is gone."))?;
            let (place, list) = (spot.place, &spot.playlist.name);
            Ok(Reply::done(format!("Copied {was} as {named}, and put it at place {place} in {list}.")))
        }
    }
}

/// Puts the song made at `song` (its place in the show) into its playlist, as a drop between two
/// rows does, without opening it; `None` when it isn't there.
fn put_in(desk: &mut impl Maker, song: usize, spot: &Spot) -> Option<()> {
    let title = desk.show().presentations().get(song)?.title.clone();
    let state = desk.state_mut()?;
    let key = state.song_keys.get(song)?.clone();
    put_without_opening(state, spot.list, spot.place - 1, Item::Song { key, title, show_with: spot.show_with });
    Some(())
}

/// The refusal (`changed`) of a plan whose song copied, theme, library or playlist isn't as it
/// was found; `None` while they are.
fn moved(desk: &impl Maker, planned: &Planned) -> Option<Refusal> {
    let state = desk.state();
    match &planned.what {
        What::Copy { at, song, .. } => {
            let removed = state.is_some_and(|state| state.removed_songs.contains(at));
            let now = desk.show().presentations().get(*at);
            if removed || now.is_none_or(|now| !Arc::ptr_eq(now, song) && **now != **song) {
                return Some(Refusal::moved("song", &song.title));
            }
        }
        What::New(new) => {
            if let Some(theme) = &new.theme {
                let now = match new.asked.theme {
                    Some(id) => desk.themes().iter().find(|theme| theme.id == id).cloned().map(Arc::new),
                    None => Some(desk.main_theme()),
                };
                if now.is_none_or(|now| !as_found(std::slice::from_ref(&*now), std::slice::from_ref(&**theme))) {
                    return Some(Refusal::moved("theme", &theme.name));
                }
            }
            let library = state.and_then(|state| {
                let asked =
                    if new.library_shown { state.library_shown } else { new.library.as_ref().map(|(id, _)| *id) };
                library_of(state, asked)
            });
            if library != new.library {
                let name = new.library.as_ref().or(library.as_ref()).map_or("", |(_, name)| name.as_str());
                return Some(Refusal::moved("library", name));
            }
        }
    }
    let spot = planned.spot.as_ref()?;
    let now = state.and_then(|state| state.services.list.get(spot.list));
    let same = now.is_some_and(|now| now.name == spot.playlist.name && now.items == spot.playlist.items);
    (!same).then(|| Refusal::moved("playlist", &spot.playlist.name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::perform::tests_of::{area_on_plan, resolved};
    use crate::libraries::Library;

    /// The app's songs, themes, libraries and playlists, without its windows. `outside`: what
    /// River's file says once it changed outside the app, read when it is read again. `away`:
    /// asked from a page.
    struct Bench {
        show: Show,
        state: HomeState,
        themes: Vec<Theme>,
        outside: Option<Presentation>,
        away: bool,
    }

    impl Maker for Bench {
        fn state(&self) -> Option<&HomeState> {
            Some(&self.state)
        }

        fn state_mut(&mut self) -> Option<&mut HomeState> {
            Some(&mut self.state)
        }

        fn show(&self) -> &Show {
            &self.show
        }

        fn found(&self, typed: &str) -> Result<usize, String> {
            let titles: Vec<String> = self.show.presentations().iter().map(|song| song.title.clone()).collect();
            find("song", &titles, typed)
        }

        fn themes(&self) -> &[Theme] {
            &self.themes
        }

        fn main_theme(&self) -> Arc<Theme> {
            Arc::new(self.themes[0].clone())
        }

        fn outside_call(&self) -> bool {
            self.away
        }

        fn titled(&self, title: &str, but: Option<usize>) -> bool {
            let songs = self.show.presentations().iter().enumerate();
            songs.filter(|(at, _)| Some(*at) != but).any(|(_, song)| song.title.eq_ignore_ascii_case(title))
        }

        fn read_again(&mut self, at: usize) {
            if let Some(read) = self.outside.take() {
                self.show.replace_presentation(at, Arc::new(read));
            }
        }

        fn make(&mut self, asked: NewSong, library: Option<Uuid>) {
            let song = crate::App::make_presentation(&asked, &self.main_theme(), &self.themes);
            let key = crate::song_ids::library_key(song.id, &song.title);
            self.show.add_presentation(Arc::new(song));
            self.state.song_keys.push(key.clone());
            if let Some(library) = self.state.libraries.iter_mut().find(|have| Some(have.id) == library) {
                library.toggle(&key);
            }
        }

        fn copy(&mut self, at: usize, title: Option<String>) -> Option<usize> {
            let (copy, _) = crate::duplicate_song(&mut self.show, Some(&mut self.state), at, None)?;
            if let Some(title) = title {
                let song = self.show.presentations()[copy].clone();
                self.show.replace_presentation(copy, Arc::new(Presentation { title, ..(*song).clone() }));
            }
            Some(copy)
        }
    }

    /// River, in the playlist Sunday before a song that is gone; the libraries Hymns and Youth
    /// (all songs shown); the main theme and Evening.
    fn a_bench() -> Bench {
        let evening = Theme { name: "Evening".to_owned(), id: Uuid::from_u128(7), ..Theme::builtin() };
        let mut bench = Bench {
            show: Show::new(Vec::new()),
            state: HomeState::default(),
            themes: vec![Theme::builtin(), evening],
            outside: None,
            away: false,
        };
        let river = sp_model::parse_song_text("River", "[Verse 1]\nOne\n\n[Verse 2]\nTwo");
        bench.show.add_presentation(Arc::new(river));
        bench.state.song_keys = vec!["River.sppres".to_owned()];
        bench.state.libraries = vec![Library::new("Hymns".to_owned()), Library::new("Youth".to_owned())];
        bench.state.services.list = vec![Service {
            name: "Sunday".to_owned(),
            items: vec![
                Item::song("River.sppres".to_owned(), "River".to_owned()),
                Item::song("gone.sppres".to_owned(), "Gone".to_owned()),
            ],
            uids: Default::default(),
            origin: None,
        }];
        bench
    }

    /// Everything making a song could touch.
    fn seen(bench: &Bench) -> String {
        let libraries: Vec<_> = bench.state.libraries.iter().map(|library| &library.songs).collect();
        let state = &bench.state;
        format!("{:?} {libraries:?} {:?} {:?}", bench.show.presentations(), state.services.list, state.song_keys)
    }

    fn plan_of(bench: &Bench, words: &[&str]) -> Result<Planned, String> {
        let mut parsed = resolved(words);
        parsed.typed = words.iter().map(|word| (*word).to_owned()).collect();
        plan_on(bench, &parsed)
    }

    /// Each row that makes a song: its plan makes nothing, and carrying it out makes what it
    /// said, answering as the command always did.
    #[test]
    fn a_song_planned_is_made_as_it_was_said() {
        let folder = std::env::temp_dir().join(format!("sp-songs-made-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let file = folder.join("words.txt");
        std::fs::write(&file, "[Verse 1]\nFrom a file\n\n[Verse 2]\nAnd more").expect("words");
        let file = file.to_string_lossy().into_owned();
        let as_it_was: &[&str] = &["River", "Gone"];
        // The words; the row; how many slides; whose library; the reply; the playlist after.
        #[allow(clippy::type_complexity)]
        let rows: &[(&[&str], &str, usize, Option<&str>, &str, &[&str])] = &[
            (&["song", "new", "Morning"], "song.new", 1, None, "Made the presentation Morning.", as_it_was),
            (
                &["song", "new", "Morning", "Song", &file],
                "song.new-file",
                2,
                None,
                "Made the song Morning Song.",
                as_it_was,
            ),
            (
                &["song", "new", "Morning", "--words", "Wake up", "--library", "Youth"],
                "song.new-words",
                1,
                Some("Youth"),
                "Made the song Morning into the library Youth.",
                as_it_was,
            ),
            (
                &["song", "new", "river", "--blank"],
                "song.new-blank",
                1,
                None,
                "Made the presentation river. There was already a presentation called river; give its number (sp \
                 presentations) to tell them apart.",
                as_it_was,
            ),
            (
                &["song", "new", "Late", "--words", "Night", "--theme", "Evening", "--playlist", "Sunday", "at", "1"],
                "song.new-into",
                1,
                None,
                "Made the song Late. Put it at place 1 in Sunday.",
                &["Late", "River", "Gone"],
            ),
            (&["song", "duplicate", "River"], "song.duplicate", 2, None, "Copied River as River copy.", as_it_was),
            (
                &["song", "duplicate", "River", "as", "Short", "--playlist", "Sunday"],
                "song.duplicate",
                2,
                None,
                "Copied River as Short, and put it at place 2 in Sunday.",
                &["River", "Short", "Gone"],
            ),
        ];
        let mut tried = std::collections::BTreeSet::new();
        for (words, id, slides, library, said, playlist) in rows {
            assert_eq!(resolved(words).spec.id, *id);
            tried.insert(*id);
            let mut bench = a_bench();
            let before = seen(&bench);
            let plan = plan_of(&bench, words).unwrap_or_else(|why| panic!("{words:?}: {why}"));
            assert_eq!(seen(&bench), before, "{words:?}: a plan makes nothing");
            let (predicted, data, says) = (plan.changed(), plan.data(), plan.words());
            assert!(says.starts_with("Make ") && !says.contains('{'), "{says}");
            let reply = apply_on(&mut bench, plan).unwrap_or_else(|why| panic!("{words:?}: {why:?}"));
            assert_eq!(reply.text, *said, "{words:?}");
            assert_eq!(bench.show.presentations().len(), 2, "{words:?}: one song made");
            let made = bench.show.presentations()[1].clone();
            assert_eq!((&json!(made.title), made.slide_count()), (&data["title"], *slides), "{words:?}");
            if *id != "song.duplicate" {
                assert_eq!(data["slides"], *slides);
                assert_eq!(data["library"]["name"].as_str(), *library);
                assert_eq!(reply.data["id"], json!(made.id));
            }
            for shelf in &bench.state.libraries {
                assert_eq!(shelf.songs.len(), usize::from(Some(shelf.name.as_str()) == *library), "{words:?}");
            }
            let items: Vec<&str> = bench.state.services.list[0].items.iter().map(Item::title).collect();
            assert_eq!(items, *playlist, "{words:?}");
            assert_eq!((&predicted[0]["kind"], predicted[0].get("id")), (&json!("song"), None));
            if playlist.len() > 2 {
                assert_eq!(predicted[1..], [json!({"kind": "playlist", "id": "Sunday", "name": "Sunday"})]);
                let place = data["playlist"]["place"].as_u64().expect("a place") as usize;
                assert_eq!(items[place - 1], made.title);
            } else {
                assert_eq!(predicted.len(), 1, "{words:?}: {predicted:?}");
            }
        }
        std::fs::remove_dir_all(&folder).ok();
        let mut on_plan = area_on_plan("song.new");
        on_plan.extend(area_on_plan("song.duplicate"));
        assert_eq!(on_plan, tried, "each row that makes a song is tried here");
    }

    /// Asked from outside this computer, every word is the title: no file is looked for.
    #[test]
    fn a_song_asked_for_from_a_page_never_looks_at_the_disk() {
        let mut bench = a_bench();
        let words = ["song", "new", "A", "/nowhere/b.txt"];
        assert_eq!(plan_of(&bench, &words).unwrap_err(), "There is no file /nowhere/b.txt.");
        bench.away = true;
        assert_eq!(plan_of(&bench, &words).expect("a title").data()["title"], "A /nowhere/b.txt");
    }

    /// A plan whose song, theme, library or playlist changed since is refused, and makes nothing.
    #[test]
    fn a_song_whose_things_moved_is_not_made() {
        let copy: &[&str] = &["song", "duplicate", "River"];
        let themed: &[&str] = &["song", "new", "A", "--theme", "Evening"];
        let blank: &[&str] = &["song", "new", "A", "--blank"];
        let youth: &[&str] = &["song", "new", "A", "--library", "Youth"];
        let into: &[&str] = &["song", "new", "A", "--playlist", "Sunday"];
        let copy_into: &[&str] = &["song", "duplicate", "River", "--playlist", "Sunday"];
        #[allow(clippy::type_complexity)]
        let cases: &[(&[&str], fn(&mut Bench), &str)] = &[
            (
                copy,
                |bench| bench.show.replace_presentation(0, Arc::new(sp_model::parse_song_text("Other", "x"))),
                "song",
            ),
            (copy, |bench| bench.state.removed_songs.push(0), "song"),
            (themed, |bench| bench.themes.truncate(1), "theme"),
            (blank, |bench| bench.themes[0].templates.clear(), "theme"),
            (youth, |bench| bench.state.libraries.truncate(1), "library"),
            (
                &["song", "new", "A"],
                |bench| bench.state.library_shown = Some(bench.state.libraries[0].id),
                "library",
            ),
            (into, |bench| bench.state.services.list[0].items.clear(), "playlist"),
            (copy_into, |bench| bench.state.services.list.clear(), "playlist"),
        ];
        for (words, change, part) in cases {
            let mut bench = a_bench();
            let plan = plan_of(&bench, words).unwrap_or_else(|why| panic!("{words:?}: {why}"));
            change(&mut bench);
            let before = seen(&bench);
            let Refusal(reply) = apply_on(&mut bench, plan).expect_err("moved");
            assert_eq!(reply.data["moved"], json!([part]), "{words:?}: {}", reply.text);
            assert_eq!(seen(&bench), before, "{words:?}: nothing made");
        }
    }

    /// A song whose file changed outside the app is read again before it is copied.
    #[test]
    fn the_copy_is_of_the_song_as_read_again() {
        let mut bench = a_bench();
        bench.outside = Some(sp_model::parse_song_text("River Song", "[Verse 1]\nNew"));
        let plan = plan_of(&bench, &["song", "duplicate", "River"]).expect("planned");
        let reply = apply_on(&mut bench, plan).expect("copied");
        assert_eq!(reply.text, "Copied River Song as River Song copy.");
        assert_eq!(bench.show.presentations()[1].slide_count(), 1);
    }
}
