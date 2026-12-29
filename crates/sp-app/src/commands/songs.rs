//! The song and library rows on plan and apply (`commands::perform`): `song rename|theme|
//! transition|loop|steps|words|delete|keep`, `song info SONG key=value…`, `song text SONG FILE`,
//! `song arrangement SONG use|set|delete|chorus-after …`, `catalog keep-mine|use-newer`, and `library
//! open|new|rename|delete|move|add|remove`.
//!
//! Each plan reads its words as their handler always did, finds what they name with the same
//! refusals in the same order, and works out what would change: the song as it would be, or the
//! libraries. It changes nothing: a song is found as the app has it, never read again from its
//! file. Carrying it out checks first that what it was found against is as it was (the song, its
//! version and whether it waits on a choice; the libraries), and refuses it (`changed`) if not.
//! Then, as finding a song by its name always did, a song whose file changed outside the app is
//! read again, and the change is worked out once more from what was read; otherwise the plan's
//! own change is made. Either way through the window's own changes, so it can be undone, is
//! saved and is shown as before, with the reply the command always gave.
//!
//! What a plan reads and changes besides its words it reaches through a [`Shelf`]: the app, or
//! a test's bench, as no test can start the app's windows.

use std::sync::Arc;

use serde_json::{Value, json};
use sp_engine::Show;
use sp_model::{Presentation, Uuid};

use super::codes::Code;
use super::ids::find as find_by_id;
use super::perform::{Outcome, Plan, Refusal, Run, Step};
use super::resolve::Parsed;
use crate::home::HomeState;
use crate::i18n::{t, tf, tn};
use crate::put_song::{Change as SongChange, Kind, Who};
use crate::removed::{Gone, GoneSongs};
use crate::service_cli::{chooser_destination, parse_transition, split_at_word, transition_words};

/// The song and library rows' two halves.
pub const RUN: Run = Run { plan, apply };

/// What a song or library plan reads and changes besides its words, each found or made as its
/// own command finds or makes it.
pub(crate) trait Shelf {
    /// The libraries, playlists and what the window keeps beside them; none before the app is
    /// ready.
    fn state(&self) -> Option<&HomeState>;
    fn state_mut(&mut self) -> Option<&mut HomeState>;
    fn show(&self) -> &Show;
    /// A song by its name, number or id, as the app has it (`App::find_song_as_is`).
    fn song(&self, typed: &str) -> Result<usize, String>;
    /// The themes' names and ids, in their order.
    fn themes(&self) -> Vec<(String, Uuid)>;
    /// Whether a song listed other than the one at `at` has this title, case aside.
    fn titled_elsewhere(&self, at: usize, title: &str) -> bool;
    /// Whether a song waits on a choice: its file changed outside the app, and its changes are
    /// held or the window offers Reload.
    fn waiting(&self, at: usize) -> bool;
    /// A song as the song catalog's newer version waiting for it would make it, read from the
    /// catalog on this computer (`App::catalog_newer_version`), or why it can't be.
    fn newer_version(&self, song: &Presentation) -> Result<Presentation, String>;
    /// The refusal of a file read at the computer for a page or an assistant.
    fn file_at_the_computer(&self) -> Result<(), String>;
    /// Reads a song's file again when it changed outside the app, as finding it by its name
    /// does (`App::find_song`): whether it was read again.
    fn read_again(&mut self, at: usize) -> bool;
    /// A song changed through the window's own change for it.
    fn put(&mut self, at: usize, put: Put) -> Result<(), String>;
    /// A song deleted, as the window deletes it.
    fn delete(&mut self, at: usize);
    /// SoftPresenter's version of a song saved over its file (`App::keep_song`): its title.
    fn keep(&mut self, at: usize) -> Result<String, String>;
}

impl Shelf for crate::App {
    fn state(&self) -> Option<&HomeState> {
        self.running.as_ref().map(|running| &running.home_state)
    }

    fn state_mut(&mut self) -> Option<&mut HomeState> {
        self.running.as_mut().map(|running| &mut running.home_state)
    }

    fn show(&self) -> &Show {
        &self.show
    }

    fn song(&self, typed: &str) -> Result<usize, String> {
        self.find_song_as_is(typed)
    }

    fn themes(&self) -> Vec<(String, Uuid)> {
        self.themes.iter().map(|theme| (theme.name.clone(), theme.id)).collect()
    }

    fn titled_elsewhere(&self, at: usize, title: &str) -> bool {
        self.listed_songs().iter().any(|(other, have)| *other != at && have.eq_ignore_ascii_case(title))
    }

    fn waiting(&self, at: usize) -> bool {
        self.held_songs.contains(&at)
            || self.running.as_ref().is_some_and(|r| r.home_state.notices.asks_about(crate::outside::Waiting::Song(at)))
    }

    fn newer_version(&self, song: &Presentation) -> Result<Presentation, String> {
        self.catalog_newer_version(song)
    }

    fn file_at_the_computer(&self) -> Result<(), String> {
        self.only_at_the_computer(crate::remote::policy::AtComputer::SongWordsFile)
    }

    fn read_again(&mut self, at: usize) -> bool {
        self.freshen(at, false)
    }

    fn put(&mut self, at: usize, put: Put) -> Result<(), String> {
        match put {
            Put::Title(title) => {
                self.with_state(|state| state.pending_title = Some((at, title)));
                self.handle_songs();
                self.save_unsaved();
            }
            Put::Theme(theme) => {
                self.with_state(|state| state.song_theme_request = Some((at, theme)));
                self.handle_song_theme();
            }
            Put::Transition(transition) => {
                self.with_state(|state| state.song_transition_request = Some((at, transition)));
                self.handle_song_transition();
                self.save_unsaved();
            }
            Put::Details(details) => {
                self.with_state(|state| state.copyright_request = Some((at, details)));
                self.handle_copyright();
                self.save_unsaved();
            }
            Put::Loop => {
                self.with_state(|state| state.song_loop_request = Some(at));
                self.handle_song_loop();
            }
            Put::Song(song) => {
                self.put_song(&SongChange::new(at, song, Kind::Slides), Who::Command)?;
            }
            Put::Words(song) => {
                self.put_song(&SongChange::new(at, song, Kind::Words), Who::Command)?;
            }
        }
        Ok(())
    }

    fn delete(&mut self, at: usize) {
        self.with_state(|state| state.songs_to_delete = vec![at]);
        self.handle_song_request();
    }

    fn keep(&mut self, at: usize) -> Result<String, String> {
        self.keep_song(at)
    }
}

/// A song's change, through the window's own change for it.
#[derive(Clone, Debug)]
pub(crate) enum Put {
    /// Its title, as typed over it.
    Title(String),
    /// A theme of its own, or the main one.
    Theme(Option<Uuid>),
    /// A transition of its own, or none.
    Transition(Option<sp_model::Transition>),
    /// The details of its Info pop-over.
    Details(sp_model::Copyright),
    /// Loop to First Slide switched over.
    Loop,
    /// The song as changed from the command line (`put_song::Kind::Slides`).
    Song(Arc<Presentation>),
    /// The song with other words, as Edit Words puts them: a slide of it on screen changes there
    /// only with Live Edit on (`put_song::Kind::Words`).
    Words(Arc<Presentation>),
}

/// A song or library row's plan: its change, and what it was found against.
#[derive(Clone, Debug)]
pub struct Planned {
    pub(crate) change: Change,
    against: Against,
}

/// What a song or library row changes, all of it found. `at` is a song's place among the
/// presentations, or a library's among the libraries.
#[derive(Clone, Debug)]
pub(crate) enum Change {
    /// A song changed. `fresh`: found by its name, so its file is read again first if it changed
    /// outside the app.
    Song { at: usize, edit: Edit, fresh: bool, built: Box<Built> },
    /// A song deleted, `--yes` given or not; the playlists it comes out of (how many, and what
    /// the window's question says of them), whether it is on the screens, and what that question
    /// says of it coming off them.
    Delete {
        at: usize,
        title: String,
        yes: bool,
        playlists: usize,
        out_of: Option<String>,
        on_screen: bool,
        comes_off: Option<String>,
    },
    /// SoftPresenter's version of a song saved over its file.
    Keep { at: usize, title: String },
    /// A library's change.
    Library(Shelving),
}

/// What a song row asks for, as typed, so it can be worked out again from the song as it is
/// when carried out.
#[derive(Clone, Debug)]
pub(crate) enum Edit {
    Rename {
        to: String,
    },
    /// `said`: "the main theme", or "the theme NAME".
    Theme {
        theme: Option<Uuid>,
        said: String,
    },
    Transition {
        kind: Vec<String>,
    },
    Details {
        settings: Vec<String>,
    },
    Loop {
        on: bool,
    },
    /// Everything on its slides at once, or the steps they were made with.
    Steps {
        at_once: bool,
    },
    Words {
        text: String,
    },
    /// Words from a file at the computer, read once when planned; `shown` is its name.
    File {
        text: String,
        shown: String,
    },
    Arrangement {
        verb: String,
        rest: Vec<String>,
    },
    /// Keep mine: the newer version of a catalog song not offered again.
    KeepMine,
    /// The newer version of a catalog song, in place of the church's changed copy.
    UseNewer,
}

/// An edit worked out from a song as it is: the song as it would be once the window's change is
/// made, if it would replace it (some changes leave a song that is so already as it is); the
/// change; what a person is told it would do; and the reply once made.
#[derive(Clone, Debug)]
pub(crate) struct Built {
    after: Option<Arc<Presentation>>,
    put: Option<Put>,
    words: String,
    text: String,
    /// The details of the change for a program (`Plan::data`).
    data: Value,
    /// The song's title as found.
    title: String,
}

/// A library's change. `name` is the library's name as found.
#[derive(Clone, Debug)]
pub(crate) enum Shelving {
    /// Show a library's songs in the window, or all songs (`at` none).
    Open {
        at: Option<usize>,
        name: Option<String>,
    },
    New {
        name: String,
    },
    Rename {
        at: usize,
        name: String,
        to: String,
    },
    Delete {
        at: usize,
        name: String,
    },
    /// Move it to the place `to` among the libraries.
    Move {
        at: usize,
        name: String,
        to: usize,
    },
    /// Add the songs `added` (their keys and titles); `there` are in it already.
    Add {
        at: usize,
        name: String,
        added: Vec<(String, String)>,
        there: Vec<String>,
    },
    /// Take the songs out (their keys and titles).
    Remove {
        at: usize,
        name: String,
        taken: Vec<(String, String)>,
    },
}

/// What a plan was found against: a song (its place, the version found, and for `song keep`
/// whether it waited on a choice), or the libraries with their songs (and the songs named, by
/// their places and ids).
#[derive(Clone, Debug)]
enum Against {
    Song { at: usize, song: Arc<Presentation>, waiting: Option<bool> },
    Libraries { libraries: Vec<(Uuid, String, Vec<String>)>, songs: Vec<(usize, Uuid, String)> },
}

impl Planned {
    /// What it would do, for a person.
    pub fn words(&self) -> String {
        match &self.change {
            Change::Song { built, .. } => built.words.clone(),
            Change::Delete { title, out_of, comes_off, .. } => {
                let mut words = tf("control.plan.song.delete", "Delete {song}.", &[("song", title)]);
                for said in comes_off.iter().chain(out_of) {
                    words.push(' ');
                    words.push_str(said);
                }
                words
            }
            Change::Keep { title, .. } => tf(
                "control.plan.song.keep",
                "Save SoftPresenter's version of {song} over its file, which changed outside SoftPresenter.",
                &[("song", title)],
            ),
            Change::Library(shelving) => shelving.words(),
        }
    }

    /// The same for a program: the song it acts on (its id, title and revision as found), or
    /// the library (its id, name and number), and details of the change. What it would make,
    /// change or remove is [`Planned::changed`].
    pub fn data(&self) -> Value {
        match (&self.change, &self.against) {
            (Change::Song { built, .. }, Against::Song { song, .. }) => {
                let mut data = song_data(song);
                if let (Some(fields), Some(more)) = (data.as_object_mut(), built.data.as_object()) {
                    fields.extend(more.clone());
                }
                data
            }
            (Change::Delete { yes, playlists, on_screen, .. }, Against::Song { song, .. }) => {
                let mut data = song_data(song);
                data["playlists"] = json!(playlists);
                data["on_screen"] = json!(on_screen);
                data["yes"] = json!(yes);
                data
            }
            (Change::Keep { .. }, Against::Song { song, .. }) => song_data(song),
            (Change::Library(shelving), Against::Libraries { libraries, .. }) => shelving.data(libraries),
            _ => json!({}),
        }
    }

    /// What it would make, change or remove, as the real call's reply names it in
    /// `data.changed`, from the songs and playlists as `shelf` has them: the song changed (with
    /// the revision it would have) or deleted, then each playlist whose items would change, as
    /// the playlists are brought up to date with the songs after it (a song's new title in
    /// them). A change that leaves a song as it is names nothing; nor does a library's.
    pub(crate) fn changed(&self, shelf: &impl Shelf) -> Vec<Value> {
        match &self.change {
            Change::Song { at, edit, built, .. } => {
                // A change that leaves the song as it is names nothing.
                let Some(after) = &built.after else { return Vec::new() };
                let mut song = json!({"kind": "song", "id": after.id.to_string(), "title": after.title});
                // The newer version's slides are made with ids of their own each time it is read,
                // so only the real call knows the revision the song gets.
                if !matches!(edit, Edit::UseNewer) {
                    song["rev"] = json!(crate::control::song_rev(after));
                }
                let mut changed = vec![song];
                changed.extend(playlists_after(shelf, *at, Some(after), false));
                changed
            }
            Change::Delete { at, .. } => {
                let Some(song) = shelf.show().presentations().get(*at) else { return Vec::new() };
                let mut changed =
                    vec![json!({"kind": "song", "id": song.id.to_string(), "title": song.title, "removed": true})];
                changed.extend(playlists_after(shelf, *at, None, true));
                changed
            }
            Change::Keep { .. } | Change::Library(_) => Vec::new(),
        }
    }
}

/// A song as a plan names it: its id, title and revision.
fn song_data(song: &Presentation) -> Value {
    json!({"song": {"id": song.id.to_string(), "title": song.title, "rev": crate::control::song_rev(song)}})
}

/// The playlists whose items change once the songs are as they would be (the song at `at` as
/// `after`, or deleted, its items out of them), as `data.changed` names them: each with the
/// revision it would have.
/// `control()` brings the playlists up to date with the songs before a command and again after
/// it (a song's new title in them); this does both, on copies of them.
fn playlists_after(shelf: &impl Shelf, at: usize, after: Option<&Arc<Presentation>>, deleted: bool) -> Vec<Value> {
    let Some(state) = shelf.state() else { return Vec::new() };
    let after: Vec<_> = after.map(|after| (at, after.clone())).into_iter().collect();
    playlists_once(state, shelf.show(), &after, deleted.then_some(at))
}

/// [`playlists_after`] for any number of songs, each as it would be at its place.
pub(crate) fn playlists_once(
    state: &HomeState,
    show: &Show,
    after: &[(usize, Arc<Presentation>)],
    gone: Option<usize>,
) -> Vec<Value> {
    let before = refreshed(state, show, None);
    let mut songs = show.presentations().to_vec();
    for (at, after) in after {
        if let Some(place) = songs.get_mut(*at) {
            *place = after.clone();
        }
    }
    let now = refreshed(state, &Show::new(songs), gone);
    crate::control::revs::playlists_changed(&before, &now)
}

/// A copy of the playlists brought up to date with the songs of `show`, as
/// `studio::refresh_playlist_song_titles` brings them, the song at `gone` deleted, its items taken
/// out of them as `HomeState::delete_songs` takes them.
fn refreshed(state: &HomeState, show: &Show, gone: Option<usize>) -> Vec<crate::service::Service> {
    let hidden = state.bible.places();
    let finder = crate::studio::SongFinder::with_keys(show, &state.song_keys, |index| {
        !hidden.contains(&index)
            && !state.catalog.holds(index)
            && !state.removed_songs.contains(&index)
            && gone != Some(index)
    });
    let voxlive = state.voxlive_slot;
    let mut services = state.services.clone();
    if let Some(gone) = gone {
        let places = GoneSongs::new(show, state, &[gone]).places_in(&services);
        for (playlist, theirs) in places.iter().enumerate() {
            services.remove_items(playlist, &theirs.at);
        }
    }
    let mut lists = services.list;
    for list in &mut lists {
        list.refresh_song_titles(|key| {
            finder
                .find(key)
                .filter(|found| Some(*found) != voxlive)
                .map(|found| show.presentations()[found].title.as_str())
        });
    }
    lists
}

impl Shelving {
    fn words(&self) -> String {
        match self {
            Shelving::Open { name: Some(name), .. } => {
                tf("control.plan.library.open", "Show the library {library} in the window.", &[("library", name)])
            }
            Shelving::Open { name: None, .. } => {
                t("control.plan.library.open_all", "Show all songs in the window.").to_owned()
            }
            Shelving::New { name } => {
                tf("control.plan.library.new", "Make the library {library}.", &[("library", name)])
            }
            Shelving::Rename { name, to, .. } => tf(
                "control.plan.library.rename",
                "Rename the library {library} to {name}.",
                &[("library", name), ("name", to)],
            ),
            Shelving::Delete { name, .. } => tf(
                "control.plan.library.delete",
                "Delete the library {library}; its songs stay in All Presentations.",
                &[("library", name)],
            ),
            Shelving::Move { name, to, .. } => tf(
                "control.plan.library.move",
                "Move the library {library} to place {place}.",
                &[("library", name), ("place", &(to + 1).to_string())],
            ),
            Shelving::Add { name, added, there, .. } => {
                let titles: Vec<&str> = added.iter().map(|(_, title)| title.as_str()).collect();
                let mut words = tf(
                    "control.plan.library.add",
                    "Add to the library {library}: {songs}.",
                    &[("library", name), ("songs", &titles.join(", "))],
                );
                if !there.is_empty() {
                    words.push(' ');
                    words.push_str(&tf(
                        "control.plan.library.in_it_already",
                        "In it already: {songs}.",
                        &[("songs", &there.join(", "))],
                    ));
                }
                words
            }
            Shelving::Remove { name, taken, .. } => {
                let titles: Vec<&str> = taken.iter().map(|(_, title)| title.as_str()).collect();
                tf(
                    "control.plan.library.remove",
                    "Take out of the library {library}: {songs}.",
                    &[("library", name), ("songs", &titles.join(", "))],
                )
            }
        }
    }

    /// The library it acts on, as found (its id, name and number), the new name or place
    /// (`to`), and the songs it adds or takes out.
    fn data(&self, libraries: &[(Uuid, String, Vec<String>)]) -> Value {
        let library = |at: usize| {
            libraries.get(at).map(|(id, name, _)| json!({"id": id.to_string(), "name": name, "number": at + 1}))
        };
        match self {
            Shelving::Open { at, .. } => json!({"library": at.and_then(library)}),
            Shelving::New { name } => json!({"library": {"name": name}}),
            Shelving::Rename { at, to, .. } => json!({"library": library(*at), "to": to}),
            Shelving::Delete { at, .. } => json!({"library": library(*at)}),
            Shelving::Move { at, to, .. } => json!({"library": library(*at), "to": to + 1}),
            Shelving::Add { at, added, there, .. } => json!({
                "library": library(*at),
                "songs": added.iter().map(|(_, title)| title).collect::<Vec<_>>(),
                "there": there,
            }),
            Shelving::Remove { at, taken, .. } => json!({
                "library": library(*at),
                "songs": taken.iter().map(|(_, title)| title).collect::<Vec<_>>(),
            }),
        }
    }
}

fn plan(app: &crate::App, parsed: &Parsed) -> Result<Plan, Refusal> {
    let command = parsed.spec.words.first().copied().unwrap_or("song");
    plan_on(app, parsed)
        .map(|planned| Plan { id: parsed.spec.id, step: Step::Song(planned) })
        .map_err(|text| Refusal::of(text, command))
}

/// The plan of a song or library row's words, with the songs and libraries as `shelf` has them.
pub(crate) fn plan_on(shelf: &impl Shelf, parsed: &Parsed) -> Result<Planned, String> {
    let words = parsed.rest();
    let id = parsed.spec.id;
    if id.starts_with("library.") {
        let shelving = shelving(shelf, id, words)?;
        let state = shelf.state();
        let libraries = state.map(libraries_of).unwrap_or_default();
        let songs = match &shelving {
            Shelving::Add { added, .. } => added.iter().map(|(key, _)| key.clone()).collect(),
            Shelving::Remove { taken, .. } => taken.iter().map(|(key, _)| key.clone()).collect(),
            _ => Vec::new(),
        };
        let songs = songs_by_key(shelf, &songs);
        return Ok(Planned { change: Change::Library(shelving), against: Against::Libraries { libraries, songs } });
    }
    if parsed.spec.words.first() == Some(&"song") {
        library_given(shelf.state(), &parsed.typed)?;
    }
    let change = match id {
        "song.delete" => {
            let yes = words.iter().any(|word| word == "--yes");
            let named: Vec<String> = words.iter().filter(|word| *word != "--yes").cloned().collect();
            let at = shelf.song(&named.join(" "))?;
            leaves_open_slide(shelf, at, None)?;
            let title = title_of(shelf, at);
            let on_screen = shelf.show().live().is_some_and(|live| live.presentation == at);
            let playlists = playlists_using(shelf, at);
            let (comes_off, out_of) = (off_the_screens(shelf, at), out_of_playlists(shelf, at));
            Change::Delete { at, title, yes, playlists, out_of, on_screen, comes_off }
        }
        "song.keep" => {
            let at = shelf.song(&words.join(" "))?;
            let title = title_of(shelf, at);
            if !shelf.waiting(at) {
                return Err(format!(
                    "{title} isn't waiting on a choice: its file hasn't changed outside SoftPresenter."
                ));
            }
            Change::Keep { at, title }
        }
        _ => {
            let (at, edit) = edit_of(shelf, id, words)?;
            let fresh = !parsed.spec.song_as_is;
            let song = shelf.show().presentations().get(at).cloned().ok_or("That song is gone.")?;
            let built = Box::new(build(shelf, at, &song, &edit)?);
            if let Some(after) = &built.after {
                leaves_the_editor(shelf, at, &edit, after)?;
            }
            Change::Song { at, edit, fresh, built }
        }
    };
    let at = match &change {
        Change::Song { at, .. } | Change::Delete { at, .. } | Change::Keep { at, .. } => *at,
        Change::Library(_) => unreachable!("a library's change is planned above"),
    };
    let song = shelf.show().presentations().get(at).cloned().ok_or("That song is gone.")?;
    let waiting = matches!(change, Change::Keep { .. }).then(|| shelf.waiting(at));
    Ok(Planned { change, against: Against::Song { at, song, waiting } })
}

/// `--library NAME` (or `--library none`) among a song command's words, as `song` reads it
/// before anything else: each must name a library, and the last one counts. It says where a new
/// song goes, which is what this gives (`None`: none was given), changes nothing for the other
/// commands, and is taken out of the words (`carried_out`).
pub(crate) fn library_given(state: Option<&HomeState>, typed: &[String]) -> Result<Option<Option<Uuid>>, String> {
    let mut words = typed.iter();
    let mut given = None;
    while let Some(word) = words.next() {
        if word != "--library" {
            continue;
        }
        let name = words.next().ok_or("--library NAME, or --library none")?;
        let state = state.ok_or("The app isn't ready.")?;
        given = Some(if name.eq_ignore_ascii_case("none") {
            None
        } else {
            let names: Vec<String> = state.libraries.iter().map(|library| library.name.clone()).collect();
            let ids: Vec<Uuid> = state.libraries.iter().map(|library| library.id).collect();
            Some(ids[find_by_id("library", &names, &ids, name)?])
        });
    }
    Ok(given)
}

/// Refuses a change to the song at `at` (`None`: it is deleted) that would take away the slide
/// open in the editor (`HomeState::leaves_open_slide`).
fn leaves_open_slide(shelf: &impl Shelf, at: usize, after: Option<&Presentation>) -> Result<(), String> {
    let (Some(state), Some(now)) = (shelf.state(), shelf.show().presentations().get(at)) else { return Ok(()) };
    state.leaves_open_slide(at, now, after)
}

/// Refuses `edit` of the song at `at`, which makes it `after`, when it would take away the slide
/// open in the editor or, replacing the song's words, give it other words.
fn leaves_the_editor(shelf: &impl Shelf, at: usize, edit: &Edit, after: &Presentation) -> Result<(), String> {
    if !matches!(edit, Edit::Words { .. } | Edit::File { .. }) {
        return leaves_open_slide(shelf, at, Some(after));
    }
    let (Some(state), Some(now)) = (shelf.state(), shelf.show().presentations().get(at)) else { return Ok(()) };
    state.keeps_open_words(at, now, after)
}

fn title_of(shelf: &impl Shelf, at: usize) -> String {
    shelf.show().presentations().get(at).map(|song| song.title.clone()).unwrap_or_default()
}

/// How many playlists the song at `at` comes out of when it is deleted.
fn playlists_using(shelf: &impl Shelf, at: usize) -> usize {
    let Some(state) = shelf.state() else { return 0 };
    let gone = GoneSongs::new(shelf.show(), state, &[at]);
    gone.places_in(&state.services).iter().filter(|list| !list.at.is_empty()).count()
}

/// What the window's question says of the playlists the song at `at` comes out of.
fn out_of_playlists(shelf: &impl Shelf, at: usize) -> Option<String> {
    crate::removed::out_of_playlists(shelf.show(), shelf.state()?, &[at])
}

/// What it says of the song coming off the screens.
fn off_the_screens(shelf: &impl Shelf, at: usize) -> Option<String> {
    crate::removed::off_the_screens(shelf.show(), shelf.state()?, &[at])
}

/// A song row's words read as its handler read them: the song (its place) and what is asked.
/// Each refusal in the handler's order.
fn edit_of(shelf: &impl Shelf, id: &str, words: &[String]) -> Result<(usize, Edit), String> {
    let edit = match id {
        "song.rename" => match split_at_word(words, "to") {
            (song, Some(title)) => {
                let at = shelf.song(&song.join(" "))?;
                let to = title.trim().to_owned();
                if to.is_empty() {
                    return Err("song rename SONG to TITLE".to_owned());
                }
                (at, Edit::Rename { to })
            }
            _ => return Err("song rename SONG to TITLE".to_owned()),
        },
        "song.theme" => match words {
            [song, theme @ ..] if !theme.is_empty() => {
                let at = shelf.song(song)?;
                let theme = theme.join(" ");
                let (theme, said) = if theme.eq_ignore_ascii_case("main") || theme.eq_ignore_ascii_case("none") {
                    (None, "the main theme".to_owned())
                } else {
                    let (names, ids): (Vec<String>, Vec<Uuid>) = shelf.themes().into_iter().unzip();
                    let index = find_by_id("theme", &names, &ids, &theme)?;
                    (Some(ids[index]), format!("the theme {}", names[index]))
                };
                (at, Edit::Theme { theme, said })
            }
            _ => return Err("song theme SONG THEME|main".to_owned()),
        },
        "song.transition" => match words {
            [song, kind @ ..] if !kind.is_empty() => (shelf.song(song)?, Edit::Transition { kind: kind.to_vec() }),
            _ => return Err("song transition SONG KIND [SECONDS] | none".to_owned()),
        },
        "song.info-set" => match words {
            [song, settings @ ..] => (shelf.song(song)?, Edit::Details { settings: settings.to_vec() }),
            [] => return Err("song info SONG [artist=… author=… publisher=… year=… ccli=…]".to_owned()),
        },
        "song.loop" => {
            let usage = "song loop SONG on|off";
            let [song, on] = words else { return Err(usage.to_owned()) };
            let on = match on.to_lowercase().as_str() {
                "on" | "yes" => true,
                "off" | "no" => false,
                _ => return Err(usage.to_owned()),
            };
            (shelf.song(song)?, Edit::Loop { on })
        }
        "song.steps" => {
            let usage = "song steps SONG as-made|at-once";
            let [song, steps] = words else { return Err(usage.to_owned()) };
            let at_once = match steps.to_lowercase().as_str() {
                "at-once" => true,
                "as-made" => false,
                _ => return Err(usage.to_owned()),
            };
            (shelf.song(song)?, Edit::Steps { at_once })
        }
        "song.words" => {
            let [song, text] = words else { return Err("song words SONG TEXT".to_owned()) };
            if text.len() > crate::one_step_cli::LONGEST_WORDS {
                return Err(format!(
                    "Those words are {} KB; a song's words given in a command are {} KB at most.",
                    text.len().div_ceil(1024),
                    crate::one_step_cli::LONGEST_WORDS / 1024
                ));
            }
            (shelf.song(song)?, Edit::Words { text: text.clone() })
        }
        // `song text SONG FILE`: the file is read once, here, as the handler read it.
        "song.text-file" => {
            let [song, file] = words else { return Err("song text SONG [FILE]".to_owned()) };
            let at = shelf.song(song)?;
            shelf.file_at_the_computer()?;
            // The file named by its name alone in replies (the client sends the whole path).
            let shown = std::path::Path::new(file)
                .file_name()
                .map_or_else(|| file.clone(), |name| name.to_string_lossy().into_owned());
            let text = crate::load::words_for_a_command(file, &shown)?;
            (at, Edit::File { text, shown })
        }
        "song.arrangement.use"
        | "song.arrangement.set"
        | "song.arrangement.delete"
        | "song.arrangement.chorus-after" => {
            let [song, verb, rest @ ..] = words else { return Err(ARRANGEMENT_USAGE.to_owned()) };
            (shelf.song(song)?, Edit::Arrangement { verb: verb.to_lowercase(), rest: rest.to_vec() })
        }
        "catalog.keep-mine" => {
            let typed = words.join(" ");
            if typed.trim().is_empty() {
                return Err("catalog keep-mine SONG".to_owned());
            }
            (shelf.song(&typed)?, Edit::KeepMine)
        }
        "catalog.use-newer" => {
            let typed = words.join(" ");
            if typed.trim().is_empty() {
                return Err("catalog use-newer SONG".to_owned());
            }
            (shelf.song(&typed)?, Edit::UseNewer)
        }
        "timelychurch.keep-mine" => {
            let typed = words.join(" ");
            if typed.trim().is_empty() {
                return Err("timelychurch keep-mine SONG".to_owned());
            }
            let at = shelf.song(&typed)?;
            let song = shelf.show().presentations().get(at).ok_or("That song is gone.")?;
            if song.catalog.as_ref().is_none_or(|mark| mark.source != crate::timelychurch::SOURCE) {
                return Err(format!("{} isn't from TimelyChurch.", song.title));
            }
            (at, Edit::KeepMine)
        }
        other => return Err(format!("{other} isn't a song command.")),
    };
    Ok(edit)
}

/// After any planned row's plan is refused, in a real call (never a dry run): each song the plan
/// found by its name (`found`, noted as it was found: `App::songs_found`), for a row that takes a
/// song (`go SONG N` and `song rename SONG to TITLE` alike), read again if its file changed
/// outside the app, as finding it by its name reads it (`App::find_song`), so what the file
/// gained (a group, an arrangement, a slide) is found. Whether one was read again, for the row to
/// be planned once more (`App::perform`); one whose file is as it was reads nothing. Nor does a
/// row that takes its song as the app has it (`Spec::song_as_is`).
pub(crate) fn read_again_named(shelf: &mut impl Shelf, parsed: &Parsed, found: &[usize]) -> bool {
    use super::catalog::{Kind, Param};
    if parsed.spec.song_as_is {
        return false;
    }
    let takes_a_song = parsed.spec.params.iter().any(|param| {
        let mut param = param;
        while let Param::Optional(inner) | Param::AfterKey(inner) = param {
            param = *inner;
        }
        matches!(param, Param::Name { of: Kind::Song, .. })
    });
    // An object row names its song in its target (`slide SONG N`).
    let takes_a_song = takes_a_song || parsed.spec.words.first() == Some(&"object");
    let mut read = false;
    for (k, at) in found.iter().enumerate() {
        if takes_a_song && !found[..k].contains(at) {
            read |= shelf.read_again(*at);
        }
    }
    read
}

pub(crate) const ARRANGEMENT_USAGE: &str = "song arrangement SONG use NAME|none | song arrangement SONG set NAME GROUP… | song arrangement SONG delete NAME | song arrangement SONG chorus-after";

/// What to say when words changed as text put slides of the song together: what the later ones had
/// that went (`Presentation::reflowed_saying`), and that Undo brings it back. `None` when nothing
/// did. Said alike of what is planned and of what is done.
pub(crate) fn left_out_said(title: &str, what: impl IntoIterator<Item = sp_model::LeftOut>) -> Option<String> {
    use sp_model::LeftOut;
    let named = |what: LeftOut| match what {
        LeftOut::Picture => t("notices.words.left_out.picture", "picture"),
        LeftOut::Boxes => t("notices.words.left_out.boxes", "text boxes and shapes"),
        LeftOut::Look => t("notices.words.left_out.look", "look"),
        LeftOut::Transition => t("notices.words.left_out.transition", "transition"),
        LeftOut::Timing => t("notices.words.left_out.timing", "timing"),
        LeftOut::Label => t("notices.words.left_out.label", "label"),
        LeftOut::HotKey => t("notices.words.left_out.hot_key", "hot key"),
    };
    let things: Vec<&str> = what.into_iter().map(named).collect();
    (!things.is_empty()).then(|| {
        tf(
            "notices.words.left_out",
            "Slides of {name} are put together as one. Left out from the later one: {things}. Undo brings it back.",
            &[("name", &crate::i18n::quoted(title)), ("things", &things.join(", "))],
        )
    })
}

/// A slide's clicks as it was made, whether or not everything on it is shown at once now.
fn clicks_as_made(slide: &sp_model::Slide) -> Vec<Vec<(usize, sp_model::Moment)>> {
    match slide.all_at_once {
        true => sp_model::Slide { all_at_once: false, ..slide.clone() }.clicks(),
        false => slide.clicks(),
    }
}

/// How many slides of a song have steps: something on them comes or leaves at a click.
pub(crate) fn slides_with_steps(song: &Presentation) -> usize {
    song.slides().filter(|(_, slide)| !clicks_as_made(slide).is_empty()).count()
}

fn has(count: usize) -> &'static str {
    if count == 1 { "has" } else { "have" }
}

/// An edit worked out from the song as it is (`song`, at `at`), as its handler worked it out:
/// what the window's change would make of it, the words for a person, and the reply. The
/// handler's refusals for what it found in the song.
fn build(shelf: &impl Shelf, at: usize, song: &Arc<Presentation>, edit: &Edit) -> Result<Built, String> {
    let title = song.title.clone();
    let made = |words: &str, data: Value, after: Option<Presentation>, put: Option<Put>, text: String| Built {
        after: after.map(Arc::new),
        put,
        words: words.to_owned(),
        text,
        data,
        title: title.clone(),
    };
    let built = match edit {
        Edit::Rename { to } => {
            let after = Presentation { title: to.clone(), ..(**song).clone() };
            let mut text = format!("Renamed {title} to {to}.");
            if shelf.titled_elsewhere(at, to) {
                text.push_str(&format!(
                    " Another song is called {to} too; give its number (sp songs) to tell them apart."
                ));
            }
            let words = tf("control.plan.song.rename", "Rename {song} to {title}.", &[("song", &title), ("title", to)]);
            made(&words, json!({"to": to}), Some(after), Some(Put::Title(to.clone())), text)
        }
        Edit::Theme { theme, said } => {
            // The window leaves a song that has that theme already as it is.
            let after = (song.theme != *theme).then(|| Presentation { theme: *theme, ..(**song).clone() });
            let name =
                theme.and_then(|id| shelf.themes().into_iter().find(|(_, have)| *have == id)).map(|(name, _)| name);
            let words = match &name {
                Some(name) => tf(
                    "control.plan.song.theme",
                    "Show {song} in the theme {theme}.",
                    &[("song", &title), ("theme", name)],
                ),
                None => tf("control.plan.song.theme_main", "Show {song} in the main theme.", &[("song", &title)]),
            };
            let data = json!({"theme": theme.map(|id| json!({"id": id.to_string(), "name": name}))});
            made(&words, data, after, Some(Put::Theme(*theme)), format!("{title} now uses {said}."))
        }
        Edit::Transition { kind } => {
            let under = shelf.state().map(|state| state.transition);
            let transition = parse_transition(kind, song.transition.or(under))?;
            let said = transition_words(transition.as_ref());
            let after = (song.transition != transition).then(|| Presentation { transition, ..(**song).clone() });
            let words = tf(
                "control.plan.song.transition",
                "Set the transition of {song}: {transition}.",
                &[("song", &title), ("transition", &said)],
            );
            let data = json!({"transition": transition});
            made(&words, data, after, Some(Put::Transition(transition)), format!("{title}'s transition: {said}."))
        }
        Edit::Details { settings } => {
            let mut details = song.copyright.clone();
            let mut said = Vec::new();
            for setting in settings {
                let (key, value) = setting.split_once('=').ok_or_else(|| format!("{setting} isn't key=value."))?;
                let field = match key.to_lowercase().as_str() {
                    "artist" => &mut details.artist,
                    "author" | "writer" | "writers" => &mut details.author,
                    "publisher" | "copyright" => &mut details.publisher,
                    "year" => &mut details.year,
                    "ccli" | "ccli_song" => &mut details.ccli_song,
                    other => {
                        return Err(format!("{other} isn't a song detail: artist, author, publisher, year, ccli."));
                    }
                };
                let value = value.trim();
                match key.to_lowercase().as_str() {
                    "year" if !value.is_empty() && !(value.len() == 4 && value.chars().all(|c| c.is_ascii_digit())) => {
                        return Err(format!("A year is four digits, not {value}."));
                    }
                    "ccli" | "ccli_song" if !value.chars().all(|c| c.is_ascii_digit()) => {
                        return Err(format!("A CCLI song number is digits only, not {value}."));
                    }
                    _ => {}
                }
                *field = value.to_owned();
                said.push(format!("{key} \u{201c}{value}\u{201d}"));
            }
            let said = said.join(", ");
            let after = Presentation { copyright: details.clone(), ..(**song).clone() };
            let words = tf(
                "control.plan.song.details",
                "Set the details of {song}: {details}.",
                &[("song", &title), ("details", &said)],
            );
            let data = json!({"details": {
                "artist": details.artist, "author": details.author, "publisher": details.publisher,
                "year": details.year, "ccli": details.ccli_song,
            }});
            made(&words, data, Some(after), Some(Put::Details(details)), format!("{title}: {said}."))
        }
        Edit::Loop { on } => {
            let changes = song.loops != *on;
            let after = changes.then(|| Presentation { loops: *on, ..(**song).clone() });
            let words = if *on {
                tf(
                    "control.plan.song.loop_on",
                    "Loop {song}: Next on its last slide goes back to the first.",
                    &[("song", &title)],
                )
            } else {
                tf(
                    "control.plan.song.loop_off",
                    "Stop {song} looping: Next on its last slide goes on.",
                    &[("song", &title)],
                )
            };
            let text = if *on {
                format!("{title} loops: Next on its last slide goes back to the first.")
            } else {
                format!("{title} doesn't loop: Next on its last slide goes on.")
            };
            made(&words, json!({"loops": on}), after, changes.then_some(Put::Loop), text)
        }
        Edit::Steps { at_once } => {
            let with_steps = slides_with_steps(song);
            let changed = song.slides().filter(|(_, slide)| slide.all_at_once != *at_once).count();
            let mut data = json!({
                "steps": if *at_once { "at-once" } else { "as-made" },
                "slides_changed": if with_steps == 0 { 0 } else { changed },
                "with_steps": with_steps,
            });
            if with_steps == 0 {
                let text = format!("{title} has no steps: no slide of it waits for a click, so nothing was changed.");
                return Ok(made(&text, data, None, None, text.clone()));
            }
            let words = if *at_once {
                format!("Show everything on each slide of {title} from the start; what leaves at a click still does.")
            } else {
                format!("Show the parts of {title}'s slides one click at a time, as they were made.")
            };
            let how = if *at_once {
                "everything on a slide is there from the start; what leaves at a click still does."
            } else {
                "its slides show their parts one click at a time, as they were made."
            };
            let slides = |count: usize| if count == 1 { "1 slide".to_owned() } else { format!("{count} slides") };
            let count = if changed == 0 {
                format!("It was so already: nothing changed. {} of it {} steps.", slides(with_steps), has(with_steps))
            } else {
                format!("{} changed; {} {} steps.", slides(changed), slides(with_steps), has(with_steps))
            };
            // The one on screen keeps all that is on it (`Show::put_presentation`).
            let live = shelf.show().live().filter(|live| live.presentation == at);
            if live
                .and_then(|_| shelf.show().live_slide())
                .is_some_and(|(_, slide)| !at_once && slide.all_at_once && !clicks_as_made(slide).is_empty())
            {
                data["on_screen"] = json!("when_shown");
            }
            let mut after = (**song).clone();
            let slides = after.groups.iter_mut().flat_map(|group| &mut group.slides);
            slides.for_each(|slide| slide.all_at_once = *at_once);
            let after = (changed > 0).then_some(after);
            let put = after.clone().map(|after| Put::Song(Arc::new(after)));
            made(&words, data, after, put, format!("{title}: {how} {count}"))
        }
        Edit::Words { text } | Edit::File { text, .. } => {
            let given = sp_model::decode_html_references(text);
            // The slides without words stay whatever the words given, so those are counted alone.
            let none = sp_model::parse_song_text(&title, &given).slide_count() == 0;
            let (mut changed, left_out) = song.reflowed_saying(&given);
            // Words replaced as text: the chorus is sung after each verse, as Edit Words does.
            changed.follow_parts_as_text(&crate::home::chorus_after_name());
            let count = changed.slide_count();
            let (words, reply) = match edit {
                Edit::File { shown, .. } => {
                    if none {
                        return Err(format!("{shown} has no words in it; {title} is unchanged."));
                    }
                    (
                        tn(
                            "control.plan.song.words_file",
                            count as u64,
                            "Replace the words of {song} with those of {file}: {n} slide.",
                            "Replace the words of {song} with those of {file}: {n} slides.",
                            &[("song", &title), ("file", shown)],
                        ),
                        format!("{title} now has the words from {shown}: {count} slides."),
                    )
                }
                _ => {
                    if none {
                        return Err(format!("Those words have no slides in them; {title} is unchanged."));
                    }
                    (
                        tn(
                            "control.plan.song.words",
                            count as u64,
                            "Replace the words of {song} with those given: {n} slide.",
                            "Replace the words of {song} with those given: {n} slides.",
                            &[("song", &title)],
                        ),
                        format!("{title} now has the words given: {count} slides."),
                    )
                }
            };
            let live_edit = shelf.state().is_some_and(|state| state.live_edit);
            let screens = super::slides::screens_of_new_words(shelf.show(), at, &changed, live_edit);
            let words = match screens {
                Some(screens) => format!("{words} {}", screens.said()),
                None => words,
            };
            let (words, reply) = match left_out_said(&title, left_out) {
                Some(said) => (format!("{words} {said}"), format!("{reply} {said}")),
                None => (words, reply),
            };
            let after = Arc::new(changed);
            Built {
                after: Some(after.clone()),
                put: Some(Put::Words(after)),
                words,
                text: reply,
                data: json!({"slides": count, "on_screen": screens.map(super::slides::Screens::word)}),
                title: title.clone(),
            }
        }
        Edit::Arrangement { verb, rest } => arranged(song, verb, rest)?,
        Edit::KeepMine => {
            let kept = crate::catalog::kept(song).ok_or_else(|| format!("{title} has no newer version waiting."))?;
            let after = Arc::new(kept);
            let words = tf(
                "control.plan.song.keep_mine",
                "Keep your version of {song}; its newer version won't be offered again.",
                &[("song", &title)],
            );
            Built {
                after: Some(after.clone()),
                put: Some(Put::Song(after)),
                words,
                text: format!("{title} stays as it is; the newer version won't be offered again."),
                data: json!({}),
                title: title.clone(),
            }
        }
        Edit::UseNewer => {
            let after = Arc::new(shelf.newer_version(song)?);
            let source = crate::catalog::SOURCE_NAME;
            let words = tf(
                "control.plan.song.use_newer",
                "Give {song} its newer version from {source}, in place of yours. Undo brings your version back.",
                &[("song", &title), ("source", source)],
            );
            // A slide of it on screen changes there too.
            let screens = super::slides::screens_of_a_song(shelf.show(), at, &after);
            let words = match screens {
                Some(screens) => format!("{words} {}", screens.said()),
                None => words,
            };
            Built {
                after: Some(after.clone()),
                data: json!({"slides": after.slide_count(), "on_screen": screens.map(super::slides::Screens::word)}),
                put: Some(Put::Song(after)),
                words,
                text: format!("{title} now has the newer version from {source}. Undo brings your version back."),
                title: title.clone(),
            }
        }
    };
    Ok(built)
}

/// `song arrangement SONG use|set|delete|chorus-after …` worked out from the song as it is,
/// as its handler worked it out.
fn arranged(song: &Arc<Presentation>, verb: &str, rest: &[String]) -> Result<Built, String> {
    let title = song.title.clone();
    let mut changed = song.as_ref().clone();
    let names: Vec<String> = changed.arrangements.iter().map(|a| a.name.clone()).collect();
    let ids: Vec<Uuid> = changed.arrangements.iter().map(|a| a.id).collect();
    let group_name = |song: &Presentation, id: &Uuid| {
        song.groups.iter().find(|g| g.id == *id).map_or("?", |g| g.name.as_str()).to_owned()
    };
    let (said, words, data) = match verb {
        "use" => {
            let typed = rest.join(" ");
            if typed.eq_ignore_ascii_case("none") {
                changed.arrangement = None;
                let words = tf(
                    "control.plan.song.arrangement_none",
                    "Play the groups of {song} in order.",
                    &[("song", &title)],
                );
                ("plays its groups in order".to_owned(), words, json!({"arrangement": null}))
            } else {
                let which = find_by_id("arrangement", &names, &ids, &typed)?;
                changed.arrangement = Some(changed.arrangements[which].id);
                let words = tf(
                    "control.plan.song.arrangement_use",
                    "Sing {song} in the arrangement {arrangement}.",
                    &[("song", &title), ("arrangement", &names[which])],
                );
                (format!("uses the arrangement {}", names[which]), words, json!({"arrangement": names[which]}))
            }
        }
        "set" => {
            let [name, groups @ ..] = rest else { return Err(ARRANGEMENT_USAGE.to_owned()) };
            if groups.is_empty() {
                return Err(ARRANGEMENT_USAGE.to_owned());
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
                    .map_err(|problem| format!("{problem} {}'s groups: {}.", changed.title, group_names.join(", ")))?;
                order.push(changed.groups[g].id);
            }
            let played: Vec<String> = order.iter().map(|id| group_name(&changed, id)).collect();
            match changed.arrangements.iter_mut().find(|a| a.name.eq_ignore_ascii_case(name)) {
                // Set by hand, it no longer follows the song's parts.
                Some(have) => {
                    have.groups = order;
                    have.auto = false;
                }
                None => {
                    let made =
                        sp_model::Arrangement { id: Uuid::new_v4(), name: name.clone(), groups: order, auto: false };
                    changed.arrangement = Some(made.id);
                    changed.arrangements.push(made);
                }
            }
            let words = tf(
                "control.plan.song.arrangement_set",
                "Set the arrangement {arrangement} of {song}: {groups}.",
                &[("song", &title), ("arrangement", name), ("groups", &played.join(", "))],
            );
            let data = json!({"arrangement": name, "groups": played});
            (format!("arrangement {name}: {}", groups.join(", ")), words, data)
        }
        "delete" => {
            let which = find_by_id("arrangement", &names, &ids, &rest.join(" "))?;
            let gone = changed.arrangements.remove(which);
            if changed.arrangement == Some(gone.id) {
                changed.arrangement = None;
            }
            let words = tf(
                "control.plan.song.arrangement_delete",
                "Delete the arrangement {arrangement} of {song}.",
                &[("song", &title), ("arrangement", &gone.name)],
            );
            (format!("deleted the arrangement {}", gone.name), words, json!({"arrangement": gone.name}))
        }
        // Chorus After Each Verse in the window's arrangement menu.
        "chorus-after" if rest.is_empty() => {
            if !changed.sing_chorus_after_each_verse(&crate::home::chorus_after_name()) {
                return Err(format!(
                    "{} has no verse and chorus to sing that way (its groups: {}).",
                    song.title,
                    song.groups.iter().map(|g| g.name.as_str()).collect::<Vec<_>>().join(", ")
                ));
            }
            let made = changed.active_arrangement().ok_or("The arrangement could not be made.")?;
            let order: Vec<String> = made.groups.iter().map(|id| group_name(&changed, id)).collect();
            let words = tf(
                "control.plan.song.chorus_after",
                "Sing the chorus of {song} after each verse, in the arrangement {arrangement}: {groups}.",
                &[("song", &title), ("arrangement", &made.name), ("groups", &order.join(", "))],
            );
            let data = json!({"arrangement": made.name, "groups": order});
            (
                format!("sings the chorus after each verse, in the arrangement {}: {}", made.name, order.join(", ")),
                words,
                data,
            )
        }
        _ => return Err(ARRANGEMENT_USAGE.to_owned()),
    };
    let after = Arc::new(changed);
    Ok(Built {
        after: Some(after.clone()),
        put: Some(Put::Song(after)),
        words,
        text: format!("{title}: {said}."),
        data,
        title,
    })
}

/// The libraries as a plan is found against them: each one's id, name and songs.
fn libraries_of(state: &HomeState) -> Vec<(Uuid, String, Vec<String>)> {
    state.libraries.iter().map(|library| (library.id, library.name.clone(), library.songs.clone())).collect()
}

/// The songs a library change names, by their keys: each one's place among the presentations,
/// id and key, as found.
fn songs_by_key(shelf: &impl Shelf, keys: &[String]) -> Vec<(usize, Uuid, String)> {
    let Some(state) = shelf.state() else { return Vec::new() };
    keys.iter()
        .filter_map(|key| {
            let at = state.song_keys.iter().position(|have| have == key)?;
            Some((at, shelf.show().presentations().get(at)?.id, key.clone()))
        })
        .collect()
}

fn ready(shelf: &impl Shelf) -> Result<&HomeState, String> {
    shelf.state().ok_or_else(|| "The app isn't ready.".to_owned())
}

/// A library by its name, number or id.
fn library_index(shelf: &impl Shelf, typed: &str) -> Result<usize, String> {
    let state = ready(shelf)?;
    let names: Vec<String> = state.libraries.iter().map(|l| l.name.clone()).collect();
    let ids: Vec<Uuid> = state.libraries.iter().map(|l| l.id).collect();
    find_by_id("library", &names, &ids, typed)
}

/// A library row's words read as its handler read them, each refusal in its order.
fn shelving(shelf: &impl Shelf, id: &str, words: &[String]) -> Result<Shelving, String> {
    Ok(match id {
        "library.open" => {
            let typed = words.join(" ");
            if typed.eq_ignore_ascii_case("all") {
                Shelving::Open { at: None, name: None }
            } else {
                let (names, ids): (Vec<String>, Vec<Uuid>) = shelf
                    .state()
                    .map(|state| state.libraries.iter().map(|l| (l.name.clone(), l.id)).unzip())
                    .unwrap_or_default();
                let at = find_by_id("library", &names, &ids, &typed)?;
                Shelving::Open { at: Some(at), name: Some(names[at].clone()) }
            }
        }
        "library.new" => {
            let name = words.join(" ");
            let name = name.trim();
            if name.is_empty() {
                return Err("library new NAME".to_owned());
            }
            let state = ready(shelf)?;
            if state.libraries.iter().any(|l| l.name.eq_ignore_ascii_case(name)) {
                return Err(format!("There is a library called {name} already."));
            }
            Shelving::New { name: name.to_owned() }
        }
        "library.rename" => match split_at_word(words, "to") {
            (old, Some(new)) => {
                let at = library_index(shelf, &old.join(" "))?;
                let new = new.trim();
                let state = ready(shelf)?;
                if new.is_empty()
                    || state.libraries.iter().enumerate().any(|(i, l)| i != at && l.name.eq_ignore_ascii_case(new))
                {
                    return Err(format!("There is a library called {new} already (or no new name was given)."));
                }
                Shelving::Rename { at, name: state.libraries[at].name.clone(), to: new.to_owned() }
            }
            _ => return Err("library rename OLD to NEW".to_owned()),
        },
        // At once, as in the window: `sp undo` puts it back (an old --yes is let by).
        "library.delete" => {
            let name: Vec<String> = words.iter().filter(|w| *w != "--yes").cloned().collect();
            let at = library_index(shelf, &name.join(" "))?;
            Shelving::Delete { at, name: ready(shelf)?.libraries[at].name.clone() }
        }
        // `library move NAME|NUMBER PLACE|up|down`: a library, among the libraries.
        "library.move" => {
            let Some((place, name)) = words.split_last().filter(|(_, name)| !name.is_empty()) else {
                return Err("library move NAME|NUMBER PLACE|up|down".to_owned());
            };
            let at = library_index(shelf, &name.join(" "))?;
            let state = ready(shelf)?;
            let (name, count) = (state.libraries[at].name.clone(), state.libraries.len());
            let to = chooser_destination(at, count, place)?;
            Shelving::Move { at, name, to }
        }
        "library.add" => match split_at_word(words, "to") {
            (songs, Some(library)) if !songs.is_empty() => {
                let at = library_index(shelf, &library)?;
                let mut keys = Vec::new();
                for typed in songs {
                    let index = shelf.song(typed)?;
                    let state = ready(shelf)?;
                    let key = state.song_keys.get(index).cloned().ok_or("That song can't go in a library.")?;
                    keys.push((key, title_of(shelf, index)));
                }
                let into = &ready(shelf)?.libraries[at];
                // Each in turn, as they go in: a song named twice is in it already the second time.
                let mut have = into.songs.clone();
                let (mut added, mut there) = (Vec::new(), Vec::new());
                for (key, title) in keys {
                    if have.contains(&key) {
                        there.push(title);
                    } else {
                        have.push(key.clone());
                        added.push((key, title));
                    }
                }
                let name = into.name.clone();
                if added.is_empty() {
                    let mut text = format!("Nothing added to {name}.");
                    if !there.is_empty() {
                        text.push_str(&format!(" In it already: {}.", there.join(", ")));
                    }
                    return Err(text);
                }
                Shelving::Add { at, name, added, there }
            }
            _ => return Err("library add SONG… to LIBRARY   (put a name with spaces in quotes)".to_owned()),
        },
        // Each found before anything is taken out, so one that isn't in it refuses them all.
        "library.remove" => match split_at_word(words, "from") {
            (songs, Some(library)) if !songs.is_empty() => {
                let at = library_index(shelf, &library)?;
                let mut have = ready(shelf)?.libraries[at].songs.clone();
                let name = ready(shelf)?.libraries[at].name.clone();
                let mut taken = Vec::new();
                for typed in songs {
                    let index = shelf.song(typed)?;
                    let title = title_of(shelf, index);
                    let key = ready(shelf)?.song_keys.get(index).cloned().unwrap_or_default();
                    // A song named twice is taken out once, as `add` puts it in once.
                    if taken.iter().any(|(had, _)| *had == key) {
                        continue;
                    }
                    if have.contains(&key) {
                        have.retain(|kept| *kept != key);
                        taken.push((key, title));
                    } else {
                        return Err(format!("{title} isn't in {name}."));
                    }
                }
                Shelving::Remove { at, name, taken }
            }
            _ => return Err("library remove SONG… from LIBRARY".to_owned()),
        },
        other => return Err(format!("{other} isn't a library command.")),
    })
}

fn apply(app: &mut crate::App, plan: Plan, _by: &crate::By) -> Outcome {
    // Each row's first word is its id's: song, library, catalog or timelychurch.
    let command = plan.id.split('.').next().unwrap_or("song");
    let Step::Song(planned) = plan.step else {
        return Err(Refusal::of(format!("{} isn't a song or library command.", plan.id), command));
    };
    apply_on(app, planned, command)
}

/// A plan carried out with the songs and libraries as `shelf` has them now: refused, with
/// nothing changed, when what it was found against has moved; else carried out, through the
/// window's own changes. A song found by its name whose file changed outside the app is read
/// again first, as finding it always did, and the change is worked out again from what was read.
pub(crate) fn apply_on(shelf: &mut impl Shelf, planned: Planned, command: &str) -> Outcome {
    let refused = |text: String| Refusal::of(text, command);
    if let Some(moved) = moved(shelf, &planned) {
        return Err(moved);
    }
    let Against::Song { song: found, .. } = &planned.against else {
        let Change::Library(shelving) = planned.change else { return Err(refused("Nothing to carry out.".to_owned())) };
        let state = shelf.state_mut();
        return Ok(shelve(state, shelving));
    };
    match planned.change {
        Change::Song { at, edit, fresh, built } => {
            if fresh {
                shelf.read_again(at);
            }
            let now = shelf
                .show()
                .presentations()
                .get(at)
                .cloned()
                .ok_or_else(|| refused("That song is gone.".to_owned()))?;
            // Read again from its file: the change is worked out from what was read.
            let built = if same_song(&now, found) { *built } else { build(shelf, at, &now, &edit).map_err(refused)? };
            let on_screen = built.data["on_screen"].as_str() == Some("when_shown");
            let kept = on_screen && matches!(edit, Edit::Words { .. } | Edit::File { .. });
            let looping = match edit {
                Edit::Loop { on } => Some(on),
                _ => None,
            };
            let steps = matches!(edit, Edit::Steps { .. }).then(|| built.data.clone());
            if let Some(put) = built.put {
                shelf.put(at, put).map_err(refused)?;
            }
            if matches!(edit, Edit::UseNewer) {
                let line = format!("{} took the newer version from the song catalog", built.title);
                crate::applog::event("catalog", &line);
            }
            match looping {
                Some(on) => {
                    let loops = shelf.show().presentations().get(at).is_some_and(|song| song.loops);
                    if loops != on {
                        return Err(refused(format!("{}'s Loop to First Slide could not be changed.", built.title)));
                    }
                    Ok(crate::control::Reply::with(built.text, json!({ "loops": loops })))
                }
                None if steps.is_some() => {
                    let text = match on_screen {
                        true => format!("{} The slide on screen stays as it is until it is next shown.", built.text),
                        false => built.text,
                    };
                    Ok(crate::control::Reply::with(text, steps.unwrap_or_default()))
                }
                None if kept => {
                    Ok(crate::control::Reply::done(format!("{} {}", built.text, crate::object_cli::HELD_OFF_SCREENS)))
                }
                None => Ok(crate::control::Reply::done(built.text)),
            }
        }
        Change::Delete { at, yes, .. } => {
            leaves_open_slide(shelf, at, None).map_err(refused)?;
            shelf.read_again(at);
            let title = title_of(shelf, at);
            if !yes {
                let mut refusal = tf(
                    "remote.presentation.delete_confirm",
                    "Deleting {title} can't be undone (a presentation made in SoftPresenter goes to the Trash). Add --yes to do it.",
                    &[("title", &title)],
                );
                // As the window's question says it.
                for said in off_the_screens(shelf, at).into_iter().chain(out_of_playlists(shelf, at)) {
                    refusal = format!("{refusal} {said}");
                }
                return Err(refused(refusal));
            }
            shelf.delete(at);
            Ok(crate::control::Reply::done(format!("Deleted {title}.")))
        }
        Change::Keep { at, .. } => {
            let title = shelf.keep(at).map_err(refused)?;
            crate::applog::event("outside", &format!("kept SoftPresenter's version of {title} (sp song keep)"));
            Ok(crate::control::Reply::done(format!("Saved SoftPresenter's version of {title} over its file.")))
        }
        Change::Library(_) => Err(refused("Nothing to carry out.".to_owned())),
    }
}

/// Whether two versions of a song are the same: the same one, or alike in all.
fn same_song(now: &Arc<Presentation>, was: &Arc<Presentation>) -> bool {
    Arc::ptr_eq(now, was) || **now == **was
}

/// The refusal of a plan whose song or libraries have changed since it was made: `changed`,
/// with `data.moved` naming the part to look at again.
fn moved(shelf: &impl Shelf, planned: &Planned) -> Option<Refusal> {
    let changed = |part: &str, text: String| {
        let mut reply = crate::control::Reply::refused(Code::Changed, text);
        reply.put("moved", json!([part]));
        Some(Refusal(reply))
    };
    let song_moved = |title: &str| {
        changed(
            "song",
            tf(
                "control.plan.moved",
                "{what} changed since this was planned, so nothing was done. Look again, then try once more.",
                &[("what", title)],
            ),
        )
    };
    match &planned.against {
        Against::Song { at, song, waiting } => {
            let now = shelf.show().presentations().get(*at);
            let removed = shelf.state().is_some_and(|state| state.removed_songs.contains(at));
            let there = !removed && now.is_some_and(|now| same_song(now, song));
            if !there || waiting.is_some_and(|waiting| waiting != shelf.waiting(*at)) {
                return song_moved(&song.title);
            }
            None
        }
        Against::Libraries { libraries, songs } => {
            let Some(state) = shelf.state() else {
                // All songs shown before the app is ready, as its handler let it be: nothing to show.
                return match &planned.change {
                    Change::Library(Shelving::Open { at: None, .. }) => None,
                    _ => Some(Refusal::of("The app isn't ready.".to_owned(), "library")),
                };
            };
            if libraries_of(state) != *libraries {
                let text = t(
                    "control.plan.libraries_moved",
                    "The libraries changed since this was planned, so nothing was done. Look again, then try once more.",
                );
                return changed("libraries", text.to_owned());
            }
            let keys: Vec<String> = songs.iter().map(|(_, _, key)| key.clone()).collect();
            let now = songs_by_key(shelf, &keys);
            let gone = songs.iter().find(|song| !now.contains(song))?;
            // The song as the plan named it.
            let named = match &planned.change {
                Change::Library(Shelving::Add { added: named, .. } | Shelving::Remove { taken: named, .. }) => {
                    named.iter().find(|(key, _)| *key == gone.2).map(|(_, title)| title.as_str())
                }
                _ => None,
            };
            song_moved(named.unwrap_or(&gone.2))
        }
    }
}

/// A library's change made, and the reply it always had. `state`: none before the app is ready.
fn shelve(state: Option<&mut HomeState>, shelving: Shelving) -> crate::control::Reply {
    use crate::control::Reply;
    let Some(state) = state else {
        // Only showing all songs is let by then, as its handler let it: there is nothing to show.
        return Reply::done("Showing all songs.");
    };
    match shelving {
        Shelving::Open { at, name } => {
            state.library_shown = at.and_then(|at| state.libraries.get(at)).map(|library| library.id);
            state.playlist_open = false;
            match name {
                Some(name) => Reply::done(format!("Showing the library {name}.")),
                None => Reply::done("Showing all songs."),
            }
        }
        Shelving::New { name } => {
            state.libraries.push(crate::libraries::Library::new(name.clone()));
            state.libraries_changed = true;
            Reply::done(format!("Made the library {name}."))
        }
        Shelving::Rename { at, to, .. } => {
            let was = std::mem::replace(&mut state.libraries[at].name, to.clone());
            state.libraries_changed = true;
            Reply::done(format!("Renamed the library {was} to {to}."))
        }
        Shelving::Delete { at, name } => {
            let id = state.libraries[at].id;
            state.delete_library(id);
            Reply::done(format!("Deleted the library {name}; its presentations stay in All Presentations."))
        }
        Shelving::Move { at, name, to } => {
            state.move_library(at, to);
            Reply::done(format!("Moved the library {name} to place {}.", to + 1))
        }
        Shelving::Add { at, name, added, there } => {
            let into = &mut state.libraries[at];
            into.songs.extend(added.iter().map(|(key, _)| key.clone()));
            state.libraries_changed = true;
            let titles: Vec<&str> = added.iter().map(|(_, title)| title.as_str()).collect();
            let mut text = format!("Added to {name}: {}.", titles.join(", "));
            if !there.is_empty() {
                text.push_str(&format!(" In it already: {}.", there.join(", ")));
            }
            Reply::done(text)
        }
        Shelving::Remove { at, name, taken } => {
            let from = &mut state.libraries[at];
            from.songs.retain(|have| !taken.iter().any(|(key, _)| key == have));
            state.libraries_changed = true;
            let titles: Vec<&str> = taken.iter().map(|(_, title)| title.as_str()).collect();
            Reply::done(format!("Took out of {name}: {}.", titles.join(", ")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::resolve::resolve;
    use crate::control::find;
    use crate::libraries::Library;
    use crate::service::Item;

    /// The app's songs, libraries and playlists, without its windows. `outside`: what a song's
    /// file says once it changed outside the app, read in its place when the song is read again.
    struct Bench {
        show: Show,
        state: HomeState,
        themes: Vec<(String, Uuid)>,
        waiting: Vec<usize>,
        found: std::cell::RefCell<Vec<usize>>,
        outside: Vec<(usize, Arc<Presentation>)>,
        read_again: Vec<usize>,
        kept: Vec<usize>,
    }

    impl Shelf for Bench {
        fn state(&self) -> Option<&HomeState> {
            Some(&self.state)
        }

        fn state_mut(&mut self) -> Option<&mut HomeState> {
            Some(&mut self.state)
        }

        fn show(&self) -> &Show {
            &self.show
        }

        fn song(&self, typed: &str) -> Result<usize, String> {
            let titles: Vec<String> = self.show.presentations().iter().map(|song| song.title.clone()).collect();
            let at = find("song", &titles, typed)?;
            self.found.borrow_mut().push(at);
            Ok(at)
        }

        fn themes(&self) -> Vec<(String, Uuid)> {
            self.themes.clone()
        }

        fn titled_elsewhere(&self, at: usize, title: &str) -> bool {
            let songs = self.show.presentations().iter().enumerate();
            songs.filter(|(other, _)| *other != at).any(|(_, song)| song.title.eq_ignore_ascii_case(title))
        }

        fn waiting(&self, at: usize) -> bool {
            self.waiting.contains(&at)
        }

        /// Three verses, for a song with a newer version waiting.
        fn newer_version(&self, song: &Presentation) -> Result<Presentation, String> {
            if song.catalog.as_ref().is_none_or(|origin| origin.newer.is_none()) {
                return Err(format!("{} has no newer version waiting.", song.title));
            }
            let words = "[Verse 1]\nOne\n\n[Verse 2]\nTwo\n\n[Verse 3]\nThree";
            Ok(Presentation { id: song.id, ..sp_model::parse_song_text(&song.title, words) })
        }

        fn file_at_the_computer(&self) -> Result<(), String> {
            Ok(())
        }

        fn read_again(&mut self, at: usize) -> bool {
            self.read_again.push(at);
            let Some(place) = self.outside.iter().position(|(song, _)| *song == at) else { return false };
            let (_, read) = self.outside.remove(place);
            self.show.replace_presentation(at, read);
            true
        }

        /// As the window's own changes make them (`App::handle_songs` and the rest): a theme or
        /// transition the song has already leaves it as it is; Loop switches it over.
        fn put(&mut self, at: usize, put: Put) -> Result<(), String> {
            let song = self.show.presentations()[at].clone();
            let changed = match put {
                Put::Title(title) => Some(Presentation { title, ..(*song).clone() }),
                Put::Theme(theme) => (song.theme != theme).then(|| Presentation { theme, ..(*song).clone() }),
                Put::Transition(transition) => {
                    (song.transition != transition).then(|| Presentation { transition, ..(*song).clone() })
                }
                Put::Details(copyright) => Some(Presentation { copyright, ..(*song).clone() }),
                Put::Loop => Some(Presentation { loops: !song.loops, ..(*song).clone() }),
                Put::Song(changed) => Some(Arc::unwrap_or_clone(changed)),
                Put::Words(changed) => {
                    let change = SongChange::new(at, changed, Kind::Words);
                    crate::put_song::put_by_a_command(&mut self.show, &mut self.state, &change)?;
                    None
                }
            };
            if let Some(changed) = changed {
                let change = SongChange::new(at, changed, Kind::Slides);
                crate::put_song::put_by_a_command(&mut self.show, &mut self.state, &change)?;
            }
            Ok(())
        }

        fn delete(&mut self, at: usize) {
            let places = GoneSongs::new(&self.show, &self.state, &[at]).places_in(&self.state.services);
            self.state.delete_songs(&[at], &places);
        }

        fn keep(&mut self, at: usize) -> Result<String, String> {
            self.kept.push(at);
            self.waiting.retain(|song| *song != at);
            Ok(self.show.presentations()[at].title.clone())
        }
    }

    const AMAZING: usize = 0;
    const RIVER: usize = 2;
    const MORNING: usize = 3;

    /// Amazing Grace, How Great, River (two verses and a chorus, with the arrangement Short:
    /// its first verse), and Morning, a catalog song with a newer version waiting. The library
    /// Hymns has Amazing Grace; Youth has none. Sunday has Amazing Grace and River; Friday,
    /// River. The theme Dark; River's file changed outside the app, and waits on a choice.
    fn a_bench() -> Bench {
        let mut bench = Bench {
            show: Show::new(Vec::new()),
            state: HomeState::default(),
            themes: vec![("Dark".to_owned(), Uuid::from_u128(5))],
            waiting: vec![RIVER],
            found: Default::default(),
            outside: Vec::new(),
            read_again: Vec::new(),
            kept: Vec::new(),
        };
        for (title, words) in [
            ("Amazing Grace", "[Verse 1]\nAmazing grace"),
            ("How Great", "[Verse 1]\nHow great"),
            ("River", "[Verse 1]\nOne\n\n[Chorus]\nTwo\n\n[Verse 2]\nThree"),
            ("Morning", "[Verse 1]\nMorning has broken"),
        ] {
            let mut song = sp_model::parse_song_text(title, words);
            if title == "River" {
                let first = song.groups[0].id;
                song.arrangements.push(sp_model::Arrangement {
                    id: Uuid::from_u128(9),
                    name: "Short".to_owned(),
                    groups: vec![first],
                    auto: false,
                });
            }
            if title == "Morning" {
                song.catalog = Some(Box::new(sp_model::CatalogOrigin {
                    source: "catalog".to_owned(),
                    key: "morning".to_owned(),
                    language: "en".to_owned(),
                    second: None,
                    text_hash: "old".to_owned(),
                    made_hash: "made".to_owned(),
                    added: "2026-12-01".to_owned(),
                    newer: Some("new".to_owned()),
                    gone: false,
                }));
            }
            bench.show.add_presentation(Arc::new(song));
            bench.state.song_keys.push(format!("{title}.sppres"));
        }
        let mut hymns = Library::new("Hymns".to_owned());
        hymns.songs.push(bench.state.song_keys[AMAZING].clone());
        bench.state.libraries = vec![hymns, Library::new("Youth".to_owned())];
        let item = |bench: &Bench, at: usize| {
            Item::song(bench.state.song_keys[at].clone(), bench.show.presentations()[at].title.clone())
        };
        let list = |name: &str, items: Vec<Item>| crate::service::Service {
            name: name.to_owned(),
            items,
            uids: Default::default(),
            origin: None,
        };
        let sunday = list("Sunday", vec![item(&bench, AMAZING), item(&bench, RIVER)]);
        let friday = list("Friday", vec![item(&bench, RIVER)]);
        bench.state.services.list = vec![sunday, friday];
        bench
    }

    fn parsed(words: &[&str]) -> Parsed {
        let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
        resolve(&words).unwrap_or_else(|| panic!("{words:?} is a row"))
    }

    /// The slide open in the editor is never taken away by a command: a song given fewer words, a
    /// newer version whose slides are all new, and the song deleted are refused before anything
    /// is changed.
    #[test]
    fn a_song_command_never_takes_away_the_slide_open_in_the_editor() {
        let open = |bench: &mut Bench, presentation: usize, slide: usize| {
            bench.state.editing =
                crate::editor::EditDraft::of(&bench.show, sp_engine::SlideRef { presentation, slide });
            assert!(bench.state.editing.is_some());
        };
        let two = "[Verse 1]\nUno\n\n[Chorus]\nDos";
        for (words, at, slide, title) in [
            (&["song", "words", "River", two][..], RIVER, 2, "River"),
            (&["song", "delete", "River", "--yes"], RIVER, 0, "River"),
            (&["catalog", "use-newer", "Morning"], MORNING, 0, "Morning"),
        ] {
            let why = format!(
                "Slide {} of {title} is open in the editor at the computer, so nothing was changed. Close it there, then try again.",
                slide + 1
            );
            let mut bench = a_bench();
            let early = plan_on(&bench, &parsed(words)).expect("nothing is open yet");
            open(&mut bench, at, slide);
            let songs = seen(&bench)["songs"].clone();
            assert_eq!(plan_on(&bench, &parsed(words)).err().as_deref(), Some(why.as_str()), "{words:?}");
            let Refusal(refused) = apply_on(&mut bench, early, words[0]).expect_err("refused");
            assert_eq!((refused.text.as_str(), refused.code.as_deref()), (why.as_str(), Some("editing_at_computer")));
            assert_eq!(seen(&bench)["songs"], songs, "{words:?}");
            assert!(bench.state.removed_songs.is_empty(), "{words:?}");
        }
    }

    const VERSE_IN_FRONT: &str = "[Intro]\nZero\n\n[Verse 1]\nOne\n\n[Chorus]\nTwo\n\n[Verse 2]\nThree";
    const FIRST_CHANGED: &str = "[Verse 1]\nOther\n\n[Chorus]\nTwo\n\n[Verse 2]\nThree";
    const LAST_CHANGED: &str = "[Verse 1]\nOne\n\n[Chorus]\nTwo\n\n[Verse 2]\nThree again";

    /// A verse put in at the front leaves the first slide its words: it goes in while that slide is
    /// open in the editor, which stays on it, at its new place.
    #[test]
    fn a_verse_put_in_front_goes_in_with_the_first_slide_open_in_the_editor() {
        let mut bench = a_bench();
        bench.state.editing =
            crate::editor::EditDraft::of(&bench.show, sp_engine::SlideRef { presentation: RIVER, slide: 0 });
        let open = song(&bench, RIVER).slide(0).map(|(_, slide)| slide.clone());
        let planned = plan_on(&bench, &parsed(&["song", "words", "River", VERSE_IN_FRONT])).expect("planned");
        assert!(apply_on(&mut bench, planned, "song").is_ok());
        let draft = bench.state.editing.as_ref().map(|draft| (draft.at.slide, draft.slide.clone()));
        assert_eq!(draft, open.map(|slide| (1, slide)));
    }

    /// Two verses put together as one slide: the plan and the reply name what the second had that
    /// goes, and Undo; nothing is said when it had nothing of its own.
    #[test]
    fn verses_put_together_say_what_is_left_out() {
        for own in [false, true] {
            let mut bench = a_bench();
            if own {
                let mut river = song(&bench, RIVER).clone();
                let second = &mut river.groups[1].slides[0];
                (second.advance, second.label) = (Some(8.0), Some("Loud".to_owned()));
                bench.show.put_presentation(RIVER, Arc::new(river));
            }
            let together = "[Verse 1]\nOne\nTwo\n\n[Verse 2]\nThree";
            let planned = plan_on(&bench, &parsed(&["song", "words", "River", together])).expect("planned");
            let words = planned.words();
            let Ok(reply) = apply_on(&mut bench, planned, "song") else { panic!("refused") };
            let left = "Left out from the later one: timing, label. Undo brings it back.";
            assert_eq!((words.contains(left), reply.text.contains(left)), (own, own), "{words:?} {:?}", reply.text);
            assert_eq!(song(&bench, RIVER).slide_count(), 2);
        }
    }

    /// The slide on screen stays through a verse put in before it, and Next goes on from it; taken
    /// out of the words, it comes off, though its place has another slide. The plan says both.
    #[test]
    fn new_words_leave_the_slide_on_screen_up_wherever_it_now_is() {
        let words_up = |bench: &Bench| bench.show.live_slide().map(|(_, slide)| slide.texts()[0].1.clone());
        let on_two = || {
            let mut bench = a_bench();
            bench.show.apply(sp_engine::Command::GoTo(sp_engine::SlideRef { presentation: RIVER, slide: 1 }));
            bench
        };
        for (words, next) in [(VERSE_IN_FRONT, "Three"), ("[Chorus]\nTwo\n\n[Verse 2]\nThree", "Three")] {
            let mut bench = on_two();
            let planned = plan_on(&bench, &parsed(&["song", "words", "River", words])).expect("planned");
            assert_eq!(planned.data()["on_screen"], "when_shown", "{words:?}");
            assert!(apply_on(&mut bench, planned, "song").is_ok());
            assert_eq!(words_up(&bench).as_deref(), Some("Two"), "{words:?}");
            bench.show.apply(sp_engine::Command::Next);
            assert_eq!(words_up(&bench).as_deref(), Some(next), "{words:?}");
        }
        let mut bench = on_two();
        let without = "[Verse 1]\nOne\n\n[Verse 2]\nThree";
        let planned = plan_on(&bench, &parsed(&["song", "words", "River", without])).expect("planned");
        assert_eq!(planned.data()["on_screen"], "taken_off");
        assert!(apply_on(&mut bench, planned, "song").is_ok());
        assert_eq!(words_up(&bench), None);
    }

    /// `song words` and `song text` that give the first slide other words are refused while it is
    /// open in the editor, before anything changes.
    #[test]
    fn other_words_for_the_first_slide_are_refused_while_it_is_open_in_the_editor() {
        let why = "Slide 1 of River is open in the editor at the computer, so nothing was changed. Close it there, then try again.";
        let path = crate::test_folder::folder().join(format!("sp-song-first-changed-{}.txt", std::process::id()));
        std::fs::write(&path, FIRST_CHANGED).expect("the file");
        let file = path.to_string_lossy().into_owned();
        for words in [["song", "words", "River", FIRST_CHANGED], ["song", "text", "River", file.as_str()]] {
            let mut bench = a_bench();
            let early = plan_on(&bench, &parsed(&words)).expect("nothing is open yet");
            bench.state.editing =
                crate::editor::EditDraft::of(&bench.show, sp_engine::SlideRef { presentation: RIVER, slide: 0 });
            let songs = seen(&bench)["songs"].clone();
            assert_eq!(plan_on(&bench, &parsed(&words)).err().as_deref(), Some(why), "{words:?}");
            let Refusal(refused) = apply_on(&mut bench, early, "song").expect_err("refused");
            assert_eq!((refused.text.as_str(), refused.code.as_deref()), (why, Some("editing_at_computer")));
            assert_eq!(seen(&bench)["songs"], songs, "{words:?}");
        }
        let _ = std::fs::remove_file(path);
    }

    /// The slide open in the editor keeps its words: the others change.
    #[test]
    fn the_last_slides_words_change_with_the_first_open_in_the_editor() {
        let mut bench = a_bench();
        bench.state.editing =
            crate::editor::EditDraft::of(&bench.show, sp_engine::SlideRef { presentation: RIVER, slide: 0 });
        let words = parsed(&["song", "words", "River", LAST_CHANGED]);
        let planned = plan_on(&bench, &words).expect("slide 1 keeps its words");
        assert!(apply_on(&mut bench, planned, "song").is_ok());
        let last = song(&bench, RIVER).slide(2).map(|(_, slide)| slide.texts()[0].1.clone());
        assert_eq!(last.as_deref(), Some("Three again"));
        assert!(bench.state.editing.is_some());
    }

    /// Slides picked out whose words `song words` changes are let go; the others stay picked.
    #[test]
    fn picked_slides_given_other_words_are_let_go() {
        let at = |presentation: usize, slide: usize| sp_engine::SlideRef { presentation, slide };
        let after = |words: &str| {
            let mut bench = a_bench();
            bench.state.picked_slides = vec![at(RIVER, 0), at(RIVER, 2), at(MORNING, 0)];
            bench.state.selected_slide = Some(at(RIVER, 2));
            let planned = plan_on(&bench, &parsed(&["song", "words", "River", words])).expect("planned");
            assert!(apply_on(&mut bench, planned, "song").is_ok());
            (bench.state.picked_slides, bench.state.selected_slide)
        };
        let on = vec![at(RIVER, 1), at(RIVER, 3), at(MORNING, 0)];
        assert_eq!(after(VERSE_IN_FRONT), (on, Some(at(RIVER, 3))), "the same slides, one further on");
        assert_eq!(after(FIRST_CHANGED), (vec![at(RIVER, 2), at(MORNING, 0)], Some(at(RIVER, 2))));
        assert_eq!(after(LAST_CHANGED), (vec![at(RIVER, 0), at(MORNING, 0)], None));
    }

    /// Everything a song or library change could touch: the songs, the libraries, which one is
    /// shown, the playlists, and what the bench was asked to do.
    fn seen(bench: &Bench) -> Value {
        let songs: Vec<String> = bench.show.presentations().iter().map(|song| crate::control::song_rev(song)).collect();
        let libraries: Vec<(String, Vec<String>)> =
            bench.state.libraries.iter().map(|library| (library.name.clone(), library.songs.clone())).collect();
        json!({
            "songs": songs,
            "removed": bench.state.removed_songs,
            "libraries": libraries,
            "shown": bench.state.library_shown,
            "open": bench.state.playlist_open,
            "changed": bench.state.libraries_changed,
            "services": serde_json::to_value(&bench.state.services).expect("services as data"),
            "read_again": bench.read_again,
            "kept": bench.kept,
            "waiting": bench.waiting,
        })
    }

    fn song(bench: &Bench, at: usize) -> &Presentation {
        &bench.show.presentations()[at]
    }

    fn library(bench: &Bench, name: &str) -> Vec<String> {
        let found = bench.state.libraries.iter().find(|library| library.name == name);
        found.map(|library| library.songs.clone()).unwrap_or_else(|| panic!("no library {name}"))
    }

    /// The command's first word, as `control()` gives it to a refusal.
    fn command(parsed: &Parsed) -> &'static str {
        parsed.spec.words[0]
    }

    /// Each song and library row's plan changes nothing and says what would change, and carrying
    /// it out does that, answering as the command always did. What the plan says would change
    /// (`data.changed`) is what `control()` then names: the song replaced, with its revision, or
    /// deleted, and each playlist the songs' new titles change.
    #[test]
    fn a_song_or_library_plan_changes_nothing_and_carrying_it_out_does_what_it_said() {
        let file = crate::test_folder::folder().join(format!("sp-song-plan-words-{}.txt", std::process::id()));
        std::fs::write(&file, "[Verse 1]\nFrom a file\n\n[Verse 2]\nAnd more").expect("the words file");
        let path = file.to_string_lossy().into_owned();
        let shown = file.file_name().expect("a name").to_string_lossy().into_owned();
        let from_file = (
            format!("Replace the words of River with those of {shown}: 2 slides."),
            format!("River now has the words from {shown}: 2 slides."),
        );
        let words = "[Verse 1]\nNew words";
        // A trailing … : the words or reply begin so (the arrangement's name is the window's).
        #[allow(clippy::type_complexity)]
        let rows: &[(&[&str], &str, &str, fn(&Bench) -> bool)] = &[
            (
                &["library", "open", "Youth"],
                "Show the library Youth in the window.",
                "Showing the library Youth.",
                |bench| bench.state.library_shown == Some(bench.state.libraries[1].id) && !bench.state.playlist_open,
            ),
            (&["library", "open", "all"], "Show all songs in the window.", "Showing all songs.", |bench| {
                bench.state.library_shown.is_none()
            }),
            (&["library", "new", "Choir"], "Make the library Choir.", "Made the library Choir.", |bench| {
                library(bench, "Choir").is_empty() && bench.state.libraries_changed
            }),
            (
                &["library", "rename", "Youth", "to", "Kids"],
                "Rename the library Youth to Kids.",
                "Renamed the library Youth to Kids.",
                |bench| bench.state.libraries[1].name == "Kids",
            ),
            (
                &["library", "delete", "Youth"],
                "Delete the library Youth; its songs stay in All Presentations.",
                "Deleted the library Youth; its presentations stay in All Presentations.",
                |bench| bench.state.libraries.len() == 1,
            ),
            (
                &["library", "move", "Youth", "up"],
                "Move the library Youth to place 1.",
                "Moved the library Youth to place 1.",
                |bench| bench.state.libraries[0].name == "Youth",
            ),
            (
                &["library", "add", "Amazing Grace", "River", "Morning", "to", "Hymns"],
                "Add to the library Hymns: River, Morning. In it already: Amazing Grace.",
                "Added to Hymns: River, Morning. In it already: Amazing Grace.",
                |bench| library(bench, "Hymns") == ["Amazing Grace.sppres", "River.sppres", "Morning.sppres"],
            ),
            (
                &["library", "remove", "Amazing Grace", "from", "Hymns"],
                "Take out of the library Hymns: Amazing Grace.",
                "Took out of Hymns: Amazing Grace.",
                |bench| library(bench, "Hymns").is_empty(),
            ),
            (
                &["song", "rename", "River", "to", "Rivers"],
                "Rename River to Rivers.",
                "Renamed River to Rivers.",
                |bench| song(bench, RIVER).title == "Rivers",
            ),
            (
                &["song", "theme", "River", "Dark"],
                "Show River in the theme Dark.",
                "River now uses the theme Dark.",
                |bench| song(bench, RIVER).theme == Some(Uuid::from_u128(5)),
            ),
            // Already so: the song stays as it is, and nothing is named.
            (
                &["song", "theme", "River", "main"],
                "Show River in the main theme.",
                "River now uses the main theme.",
                |bench| song(bench, RIVER).theme.is_none(),
            ),
            (
                &["song", "transition", "River", "cut"],
                "Set the transition of River: Cut 0.0s.",
                "River's transition: Cut 0.0s.",
                |bench| song(bench, RIVER).transition.is_some(),
            ),
            (
                &["song", "info", "River", "artist=Ann", "year=1999"],
                "Set the details of River: artist \u{201c}Ann\u{201d}, year \u{201c}1999\u{201d}.",
                "River: artist \u{201c}Ann\u{201d}, year \u{201c}1999\u{201d}.",
                |bench| song(bench, RIVER).copyright.artist == "Ann" && song(bench, RIVER).copyright.year == "1999",
            ),
            (
                &["song", "loop", "River", "on"],
                "Loop River: Next on its last slide goes back to the first.",
                "River loops: Next on its last slide goes back to the first.",
                |bench| song(bench, RIVER).loops,
            ),
            // No slide of it waits for a click: nothing changes, and it is named by nothing.
            (
                &["song", "steps", "River", "at-once"],
                "River has no steps: no slide of it waits for a click, so nothing was changed.",
                "River has no steps: no slide of it waits for a click, so nothing was changed.",
                |bench| song(bench, RIVER).slides().all(|(_, slide)| !slide.all_at_once),
            ),
            (
                &["song", "words", "River", words],
                "Replace the words of River with those given: 1 slide.",
                "River now has the words given: 1 slides.",
                |bench| song(bench, RIVER).slide_count() == 1,
            ),
            (
                &["song", "arrangement", "River", "use", "Short"],
                "Sing River in the arrangement Short.",
                "River: uses the arrangement Short.",
                |bench| song(bench, RIVER).arrangement == Some(Uuid::from_u128(9)),
            ),
            (
                &["song", "arrangement", "River", "set", "Short", "Chorus", "Verse 1"],
                "Set the arrangement Short of River: Chorus, Verse 1.",
                "River: arrangement Short: Chorus, Verse 1.",
                |bench| song(bench, RIVER).arrangements[0].groups.len() == 2,
            ),
            (
                &["song", "arrangement", "River", "delete", "Short"],
                "Delete the arrangement Short of River.",
                "River: deleted the arrangement Short.",
                |bench| song(bench, RIVER).arrangements.is_empty(),
            ),
            (
                &["song", "arrangement", "River", "chorus-after"],
                "Sing the chorus of River after each verse, in the arrangement …",
                "River: sings the chorus after each verse, in the arrangement …",
                |bench| song(bench, RIVER).active_arrangement().is_some_and(|made| made.auto),
            ),
            (
                &["catalog", "keep-mine", "Morning"],
                "Keep your version of Morning; its newer version won't be offered again.",
                "Morning stays as it is; the newer version won't be offered again.",
                |bench| song(bench, MORNING).catalog.as_ref().is_some_and(|origin| origin.newer.is_none()),
            ),
            (
                &["catalog", "use-newer", "Morning"],
                "Give Morning its newer version from Worship Leader App, in place of yours. Undo brings your version \
                 back.",
                "Morning now has the newer version from Worship Leader App. Undo brings your version back.",
                |bench| song(bench, MORNING).catalog.is_none() && song(bench, MORNING).slide_count() == 3,
            ),
            (&["song", "text", "River", path.as_str()], from_file.0.as_str(), from_file.1.as_str(), |bench| {
                song(bench, RIVER).slide_count() == 2
            }),
            (
                &["song", "delete", "River", "--yes"],
                "Delete River. It comes out of 2 playlists too.",
                "Deleted River.",
                |bench| {
                    let left: Vec<usize> = bench.state.services.list.iter().map(|list| list.items.len()).collect();
                    bench.state.removed_songs == [RIVER] && left == [1, 0]
                },
            ),
            (
                &["song", "keep", "River"],
                "Save SoftPresenter's version of River over its file, which changed outside SoftPresenter.",
                "Saved SoftPresenter's version of River over its file.",
                |bench| bench.kept == [RIVER],
            ),
        ];
        let matches = |said: &str, expected: &str| match expected.strip_suffix('…') {
            Some(start) => said.starts_with(start),
            None => said == expected,
        };
        let mut ids = std::collections::BTreeSet::new();
        for (words, said, reply, done) in rows {
            let mut bench = a_bench();
            // As `control()` does before every command.
            crate::studio::refresh_playlist_song_titles(&bench.show, &mut bench.state);
            let parsed = parsed(words);
            ids.insert(parsed.spec.id);
            let before = seen(&bench);
            let planned = plan_on(&bench, &parsed).unwrap_or_else(|why| panic!("{words:?}: {why}"));
            assert_eq!(seen(&bench), before, "{words:?}: the plan changed nothing");
            assert!(matches(&planned.words(), said), "{words:?}: {}", planned.words());
            assert!(planned.data().is_object(), "{words:?}");
            let predicted = planned.changed(&bench);
            let songs = bench.show.presentations().to_vec();
            let removed = bench.state.removed_songs.clone();
            let playlists = bench.state.services.list.clone();
            let answer = apply_on(&mut bench, planned, command(&parsed))
                .unwrap_or_else(|Refusal(why)| panic!("{words:?}: {why:?}"));
            assert!(answer.ok, "{words:?}");
            assert!(matches(&answer.text, reply), "{words:?}: {}", answer.text);
            assert!(done(&bench), "{words:?}");
            // What `control()` names after it, the playlists brought up to date first.
            crate::studio::refresh_playlist_song_titles(&bench.show, &mut bench.state);
            let mut real = crate::control::revs::songs_compared(
                &songs,
                &removed,
                bench.show.presentations(),
                &bench.state.removed_songs,
                |_| true,
                |song| crate::control::song_rev(song),
            );
            real.extend(crate::control::revs::playlists_changed(&playlists, &bench.state.services.list));
            // The newer version's slides get ids of their own each time it is read.
            if parsed.spec.id == "catalog.use-newer" {
                assert!(predicted[0].get("rev").is_none(), "{words:?}: {predicted:?}");
                real[0].as_object_mut().expect("a song").remove("rev");
            }
            assert_eq!(predicted, real, "{words:?}");
        }
        let _ = std::fs::remove_file(&file);
        let on: std::collections::BTreeSet<&str> = crate::commands::catalog::CATALOG
            .iter()
            .filter(|spec| spec.run.is_some())
            .filter(|spec| ["song.", "library.", "catalog."].iter().any(|start| spec.id.starts_with(start)))
            // A song made and the library tidied: tried in `songs_made` and `tidy_cli`.
            .filter(|spec| {
                !["song.new", "song.duplicate", "catalog.add"].iter().any(|start| spec.id.starts_with(start))
            })
            .filter(|spec| spec.id != "library.tidy-apply")
            .map(|spec| spec.id)
            .collect();
        assert_eq!(ids, on, "each song and library row on plan and apply is tried here");
    }

    /// A renamed song's new title goes into each playlist that has it: the plan names the song,
    /// then those playlists, with the revisions they would have.
    #[test]
    fn a_renamed_songs_plan_names_the_playlists_its_title_changes() {
        let mut bench = a_bench();
        crate::studio::refresh_playlist_song_titles(&bench.show, &mut bench.state);
        let planned = plan_on(&bench, &parsed(&["song", "rename", "River", "to", "Rivers"])).expect("planned");
        let named: Vec<(Value, Value)> =
            planned.changed(&bench).iter().map(|thing| (thing["kind"].clone(), thing["title"].clone())).collect();
        let playlists: Vec<Value> = planned
            .changed(&bench)
            .iter()
            .filter(|thing| thing["kind"] == "playlist")
            .map(|l| l["name"].clone())
            .collect();
        assert_eq!(named[0], (json!("song"), json!("Rivers")));
        assert_eq!(playlists, [json!("Sunday"), json!("Friday")]);
        let data = planned.data();
        assert_eq!((&data["song"]["title"], &data["to"]), (&json!("River"), &json!("Rivers")));
        assert_eq!(data["song"]["rev"], json!(crate::control::song_rev(song(&bench, RIVER))), "the revision found");
    }

    /// Every slide of a song has everything at once, or its steps again, told with how many changed
    /// and have steps. The one on screen keeps all that is on it both times.
    #[test]
    fn a_songs_steps_go_and_come_back_and_the_slide_on_screen_stays_whole() {
        use sp_engine::{Command, SlideRef};
        let mut bench = a_bench();
        let click = sp_model::Build { on_click: true, ..sp_model::Build::of(sp_model::BuildEffect::Dissolve) };
        let mut river = song(&bench, RIVER).clone();
        for group in [0, 1] {
            let words = &mut river.groups[group].slides[0].objects[0];
            (words.build_in, words.build_out) = (Some(click), (group == 0).then_some(click));
        }
        bench.show.replace_presentation(RIVER, Arc::new(river));
        let run = |bench: &mut Bench, steps: &str| {
            let planned = plan_on(bench, &parsed(&["song", "steps", "River", steps])).expect("planned");
            let named = planned.changed(bench).len();
            (named, apply_on(bench, planned, "song").unwrap_or_else(|Refusal(why)| panic!("{why:?}")))
        };
        let up = |bench: &Bench| {
            let (_, slide) = bench.show.live_slide().expect("on screen");
            (slide.away_at(bench.show.build_step()), slide.clicks().len() - bench.show.build_step())
        };
        bench.show.apply(Command::GoTo(SlideRef { presentation: RIVER, slide: 0 }));
        assert_eq!(up(&bench), (vec![0], 2), "its words are yet to come");
        let (named, reply) = run(&mut bench, "at-once");
        assert_eq!(named, 1);
        assert_eq!(
            reply.text,
            "River: everything on a slide is there from the start; what leaves at a click still does. 3 slides \
             changed; 2 slides have steps."
        );
        assert_eq!(reply.data, json!({"steps": "at-once", "slides_changed": 3, "with_steps": 2}));
        assert!(song(&bench, RIVER).slides().all(|(_, slide)| slide.all_at_once));
        assert_eq!(up(&bench), (vec![], 1), "all there, and it still leaves at a click");
        let (named, reply) = run(&mut bench, "at-once");
        assert_eq!((named, &reply.data["slides_changed"]), (0, &json!(0)));
        assert!(
            reply.text.contains("It was so already: nothing changed. 2 slides of it have steps."),
            "{}",
            reply.text
        );
        let (_, reply) = run(&mut bench, "as-made");
        assert_eq!(
            reply.text,
            "River: its slides show their parts one click at a time, as they were made. 3 slides changed; 2 slides \
             have steps. The slide on screen stays as it is until it is next shown."
        );
        assert_eq!(reply.data["on_screen"], "when_shown");
        assert!(song(&bench, RIVER).slides().all(|(_, slide)| !slide.all_at_once));
        assert_eq!(up(&bench), (vec![], 1), "just as it was");
        bench.show.apply(Command::GoTo(SlideRef { presentation: RIVER, slide: 1 }));
        assert_eq!(up(&bench), (vec![0], 1), "another slide has its steps");
    }

    /// A refusal is the command's own, in the order its handler found them, and leaves all as
    /// it was.
    #[test]
    fn a_refused_song_or_library_plan_is_the_commands_own_refusal_and_changes_nothing() {
        let bench = a_bench();
        let before = seen(&bench);
        for (words, refused) in [
            (&["song", "rename", "River"][..], "song rename SONG to TITLE"),
            (&["song", "rename", "River", "to", " "], "song rename SONG to TITLE"),
            (&["song", "rename", "Nowhere", "to", "Somewhere"], "Nowhere"),
            (&["song", "theme", "River", "Bright"], "Bright"),
            (&["song", "transition", "River"], "song transition SONG KIND [SECONDS] | none"),
            (&["song", "transition", "River", "wobble"], "wobble isn't a transition."),
            (&["song", "loop", "River", "maybe"], "song loop SONG on|off"),
            (&["song", "steps", "River", "maybe"], "song steps SONG as-made|at-once"),
            (&["song", "steps", "River"], "song steps SONG as-made|at-once"),
            (&["song", "words", "River", ""], "Those words have no slides in them; River is unchanged."),
            (&["song", "info", "River", "colour=red"], "colour isn't a song detail"),
            (&["song", "info", "River", "year=99"], "A year is four digits, not 99."),
            (&["song", "info", "River", "ccli=12a"], "A CCLI song number is digits only, not 12a."),
            (&["song", "info", "River", "artist"], "artist isn't key=value."),
            (&["song", "arrangement", "River", "use", "Long"], "Long"),
            (&["song", "arrangement", "River", "set", "Short"], ARRANGEMENT_USAGE),
            (&["song", "arrangement", "River", "set", "Short", "Bridge"], "River's groups: Verse 1, Chorus, Verse 2."),
            (&["song", "arrangement", "River", "chorus-after", "now"], ARRANGEMENT_USAGE),
            (&["song", "arrangement", "Amazing Grace", "chorus-after"], "has no verse and chorus to sing that way"),
            (&["song", "keep", "Amazing Grace"], "Amazing Grace isn't waiting on a choice"),
            (&["song", "delete", "Nowhere", "--yes"], "Nowhere"),
            (&["song", "rename", "--library", "Choir", "River", "to", "Rivers"], "Choir"),
            (&["song", "rename", "River", "to", "Rivers", "--library"], "--library NAME, or --library none"),
            (&["catalog", "keep-mine"], "catalog keep-mine SONG"),
            (&["catalog", "use-newer"], "catalog use-newer SONG"),
            (&["catalog", "use-newer", "River"], "River has no newer version waiting."),
            (&["catalog", "keep-mine", "River"], "River has no newer version waiting."),
            (&["timelychurch", "keep-mine"], "timelychurch keep-mine SONG"),
            (&["timelychurch", "keep-mine", "River"], "River isn't from TimelyChurch."),
            (&["timelychurch", "keep-mine", "Morning"], "Morning isn't from TimelyChurch."),
            (&["library", "new", "hymns"], "There is a library called hymns already."),
            (&["library", "new"], "library new NAME"),
            (&["library", "rename", "Youth", "to", "Hymns"], "There is a library called Hymns already"),
            (&["library", "rename", "Youth"], "library rename OLD to NEW"),
            (&["library", "move", "Youth"], "library move NAME|NUMBER PLACE|up|down"),
            (
                &["library", "add", "Amazing Grace", "to", "Hymns"],
                "Nothing added to Hymns. In it already: Amazing Grace.",
            ),
            (&["library", "add", "River"], "library add SONG… to LIBRARY"),
            (&["library", "remove", "River", "from", "Hymns"], "River isn't in Hymns."),
            (&["library", "remove", "Amazing Grace", "River", "from", "Hymns"], "River isn't in Hymns."),
            (&["library", "open", "Choir"], "Choir"),
        ] {
            let why = plan_on(&bench, &parsed(words)).expect_err("refused");
            assert!(why.contains(refused), "{words:?}: {why}");
            assert_eq!(seen(&bench), before, "{words:?}");
        }
        // A usage line is refused as `usage`, as the handler's was.
        let usage = Refusal::of("song rename SONG to TITLE".to_owned(), "song");
        assert_eq!(usage.0.code.as_deref(), Some("usage"));
    }

    /// A plan carried out once what it was found against has moved is refused (`changed`), and
    /// nothing is changed.
    #[test]
    fn a_song_or_library_plan_carried_out_after_what_it_names_changed_is_refused() {
        let refused = |bench: &mut Bench, planned: Planned, command: &str| -> (Value, String) {
            let before = seen(bench);
            let Err(Refusal(reply)) = apply_on(bench, planned, command) else { panic!("carried out") };
            assert_eq!(reply.code.as_deref(), Some("changed"), "{}", reply.text);
            assert_eq!(seen(bench), before, "nothing changed");
            (reply.data["moved"].clone(), reply.text)
        };
        // The song is another version now.
        let mut bench = a_bench();
        let planned = plan_on(&bench, &parsed(&["song", "rename", "River", "to", "Rivers"])).expect("planned");
        bench.show.replace_presentation(RIVER, Arc::new(Presentation { loops: true, ..song(&bench, RIVER).clone() }));
        let (moved, text) = refused(&mut bench, planned, "song");
        assert_eq!(moved, json!(["song"]));
        assert_eq!(text, "River changed since this was planned, so nothing was done. Look again, then try once more.");
        // Deleted since.
        let mut bench = a_bench();
        let planned = plan_on(&bench, &parsed(&["song", "delete", "River", "--yes"])).expect("planned");
        bench.state.removed_songs.push(RIVER);
        assert_eq!(refused(&mut bench, planned, "song").0, json!(["song"]));
        // No longer waiting on a choice: there is nothing to keep.
        let mut bench = a_bench();
        let planned = plan_on(&bench, &parsed(&["song", "keep", "River"])).expect("planned");
        bench.waiting.clear();
        assert_eq!(refused(&mut bench, planned, "song").0, json!(["song"]));
        // The libraries renamed.
        let mut bench = a_bench();
        let planned = plan_on(&bench, &parsed(&["library", "rename", "Youth", "to", "Kids"])).expect("planned");
        bench.state.libraries[1].name = "Teens".to_owned();
        let (moved, text) = refused(&mut bench, planned, "library");
        assert_eq!(moved, json!(["libraries"]));
        assert!(text.starts_with("The libraries changed since this was planned"), "{text}");
        // The song to put in is another one now, by the same key.
        let mut bench = a_bench();
        let planned = plan_on(&bench, &parsed(&["library", "add", "River", "to", "Youth"])).expect("planned");
        let other = Arc::new(sp_model::parse_song_text("River", "[Verse 1]\nAnother river"));
        bench.show.replace_presentation(RIVER, other);
        let (moved, text) = refused(&mut bench, planned, "library");
        assert_eq!(moved, json!(["song"]));
        assert!(text.starts_with("River changed"), "{text}");
    }

    /// The newer version of a song on screen shows there at once, or takes the slide off when it
    /// has none at its place: the plan says which.
    #[test]
    fn a_newer_versions_plan_says_what_the_screens_do() {
        let words = parsed(&["catalog", "use-newer", "Morning"]);
        let go = |bench: &mut Bench, presentation: usize, slide: usize| {
            bench.show.apply(sp_engine::Command::GoTo(sp_engine::SlideRef { presentation, slide }));
        };
        let said = |bench: &Bench| {
            let plan = plan_on(bench, &words).expect("planned");
            (plan.data()["on_screen"].clone(), plan.words())
        };
        // Nothing on screen, then another song.
        let mut bench = a_bench();
        let (none, quiet) = said(&bench);
        assert!(none.is_null() && quiet.ends_with("Undo brings your version back."), "{none} {quiet}");
        go(&mut bench, RIVER, 0);
        assert_eq!(said(&bench), (Value::Null, quiet.clone()));
        // The song itself: the screens change as it is put.
        go(&mut bench, MORNING, 0);
        let (on, told) = said(&bench);
        assert_eq!(on, "now");
        assert_eq!(told, format!("{quiet} It is on the screens, which show the change at once."));
        let before = bench.show.live_presentation().map(|(song, _)| song.slide_count());
        let plan = plan_on(&bench, &words).expect("planned");
        apply_on(&mut bench, plan, "catalog").expect("carried out");
        let after = bench.show.live_presentation().map(|(song, _)| song.slide_count());
        assert_eq!((before, after), (Some(1), Some(3)), "what is on screen is of the newer version");
        // On a slide the newer version hasn't: it comes off.
        let mut bench = a_bench();
        let long = "[Verse 1]\nOne\n\n[Verse 2]\nTwo\n\n[Verse 3]\nThree\n\n[Verse 4]\nFour";
        let was = song(&bench, MORNING).clone();
        let longer = Presentation { id: was.id, catalog: was.catalog, ..sp_model::parse_song_text("Morning", long) };
        bench.show.replace_presentation(MORNING, Arc::new(longer));
        go(&mut bench, MORNING, 3);
        let (off, told) = said(&bench);
        assert_eq!(off, "taken_off");
        assert!(told.contains("The slide on the screens comes off"), "{told}");
        let plan = plan_on(&bench, &words).expect("planned");
        apply_on(&mut bench, plan, "catalog").expect("carried out");
        assert!(bench.show.live().is_none());
    }

    /// A song named twice in one `library remove` is taken out once, as `library add` puts it in
    /// once; one that isn't in the library still refuses them all.
    #[test]
    fn a_song_named_twice_is_taken_out_of_a_library_once() {
        let mut bench = a_bench();
        let twice = parsed(&["library", "remove", "Amazing Grace", "Amazing Grace", "from", "Hymns"]);
        let planned = plan_on(&bench, &twice).expect("planned");
        let Change::Library(Shelving::Remove { taken, .. }) = &planned.change else { panic!("a remove") };
        assert_eq!(taken.len(), 1, "{taken:?}");
        apply_on(&mut bench, planned, command(&twice)).expect("carried out");
        assert!(library(&bench, "Hymns").is_empty());
    }

    /// A song row refused for what its song holds, in a real call: the song is read again when
    /// its file changed outside the app, as its command read it before looking inside it, and the
    /// row planned once more finds what the file added. Every planned row that names a song
    /// finds it so; a row that names none, or a song that isn't there, reads nothing.
    #[test]
    fn a_song_refused_for_what_it_holds_is_read_again_and_planned_once_more() {
        let mut bench = a_bench();
        let mut outside = (*bench.show.presentations()[RIVER]).clone();
        let first = outside.groups[0].id;
        let evening = Uuid::from_u128(11);
        outside.arrangements.push(sp_model::Arrangement {
            id: evening,
            name: "Evening".to_owned(),
            groups: vec![first],
            auto: false,
        });
        bench.outside.push((RIVER, Arc::new(outside)));
        let use_it = parsed(&["song", "arrangement", "River", "use", "Evening"]);
        assert!(plan_on(&bench, &use_it).is_err(), "not in River as the app has it");
        let found = bench.found.take();
        assert!(read_again_named(&mut bench, &use_it, &found), "River's file changed outside the app");
        let planned = plan_on(&bench, &use_it).expect("found once River is read again");
        apply_on(&mut bench, planned, command(&use_it)).expect("carried out");
        assert_eq!(song(&bench, RIVER).arrangement, Some(evening));
        // Nothing has changed outside since: nothing new is read.
        assert!(!read_again_named(&mut bench, &use_it, &[RIVER]));
        // Each planned row that names a song finds it to read again.
        let file = crate::test_folder::folder().join("words.txt").to_string_lossy().into_owned();
        for words in [
            &["song", "rename", "River", "to", "Rivers"][..],
            &["song", "theme", "River", "Dark"],
            &["song", "transition", "River", "cut"],
            &["song", "info", "River", "artist=Ann"],
            &["song", "loop", "River", "on"],
            &["song", "words", "River", "[Verse 1]\nNew"],
            &["song", "text", "River", file.as_str()],
            &["song", "arrangement", "River", "set", "Short", "Chorus"],
            &["song", "arrangement", "River", "delete", "Short"],
            &["song", "arrangement", "River", "chorus-after"],
            &["song", "delete", "River", "--yes"],
        ] {
            bench.read_again.clear();
            let words = parsed(words);
            assert!(words.spec.run.is_some(), "{}", words.spec.id);
            bench.found.take();
            let _ = plan_on(&bench, &words);
            let found = bench.found.take();
            read_again_named(&mut bench, &words, &found);
            assert_eq!(bench.read_again, [RIVER], "{}", words.spec.id);
        }
        for words in [
            &["song", "arrangement", "Nowhere", "use", "Evening"][..],
            &["library", "add", "River", "to", "Youth"],
            &["library", "remove", "River", "from", "Youth"],
        ] {
            bench.read_again.clear();
            bench.found.take();
            let _ = plan_on(&bench, &parsed(words));
            let found = bench.found.take();
            assert!(!read_again_named(&mut bench, &parsed(words), &found), "{words:?}");
            assert!(bench.read_again.is_empty(), "{words:?}: nothing read again");
        }
    }

    /// Keep, and both Keep Mines, take the song as the app has it: refused, its file isn't read
    /// again for them, though it changed outside the app.
    #[test]
    fn a_row_that_keeps_the_apps_version_never_reads_the_songs_file_again() {
        for words in [
            &["song", "keep", "River"][..],
            &["catalog", "keep-mine", "River"],
            &["timelychurch", "keep-mine", "River"],
        ] {
            let mut bench = a_bench();
            bench.waiting.clear();
            let before = bench.show.presentations()[RIVER].clone();
            bench.outside.push((RIVER, Arc::new(sp_model::parse_song_text("River", "[Verse 1]\nAs the file says"))));
            let words = parsed(words);
            assert!(plan_on(&bench, &words).is_err(), "{}", words.spec.id);
            let found = bench.found.take();
            assert_eq!(found, [RIVER], "{}: refused after its song was found", words.spec.id);
            assert!(!read_again_named(&mut bench, &words, &found), "{}", words.spec.id);
            assert!(bench.read_again.is_empty(), "{}", words.spec.id);
            assert_eq!(bench.show.presentations()[RIVER], before, "{}", words.spec.id);
        }
    }

    /// `song text SONG FILE` reads its file at the computer when it is planned, a dry run's plan
    /// too. It is the computer's alone, so every page and assistant is refused it before any
    /// plan is made, dry run or not.
    #[test]
    fn a_words_file_is_read_for_the_computer_alone() {
        use crate::commands::policy::{Principal, decide};
        use crate::remote::policy::{Role, Via};
        let words: Vec<String> = ["song", "text", "River", "/etc/hosts"].map(str::to_owned).to_vec();
        assert_eq!(resolve(&words).map(|parsed| parsed.spec.id), Some("song.text-file"));
        assert!(decide(Principal::Computer, &words).is_ok());
        let mut others = vec![Principal::Assistant];
        for role in [Role::Control, Role::Buttons, Role::Room, Role::Main, Role::Read] {
            for via in [Via::Password, Via::Paired, Via::Deck] {
                others.push(Principal::Page { role, via });
            }
        }
        for who in others {
            assert!(decide(who, &words).is_err(), "{who:?}");
        }
        assert!(crate::mcp::policy::decide_full(&words).is_err(), "nor under Full control");
    }

    /// TimelyChurch's Keep Mine is the catalog's, for a song that came from TimelyChurch.
    #[test]
    fn a_timelychurch_song_is_kept_as_it_is() {
        let mut bench = a_bench();
        let mut morning = Presentation::clone(song(&bench, MORNING));
        if let Some(mark) = morning.catalog.as_mut() {
            mark.source = crate::timelychurch::SOURCE.to_owned();
        }
        bench.show.replace_presentation(MORNING, Arc::new(morning));
        let words = parsed(&["timelychurch", "keep-mine", "Morning"]);
        let planned = plan_on(&bench, &words).expect("planned");
        assert!(song(&bench, MORNING).catalog.as_ref().is_some_and(|mark| mark.newer.is_some()), "only planned");
        let answer = apply_on(&mut bench, planned, command(&words)).expect("carried out");
        assert_eq!(answer.text, "Morning stays as it is; the newer version won't be offered again.");
        assert!(song(&bench, MORNING).catalog.as_ref().is_some_and(|mark| mark.newer.is_none()));
        assert!(bench.read_again.is_empty(), "found as the app has it");
    }

    /// A song found by its name whose file changed outside the app is read again before it is
    /// changed, as finding it always did, and the change is worked out from what was read. A
    /// catalog song's Keep Mine, and Keep, find it as the app has it, and read nothing.
    #[test]
    fn a_song_read_again_is_changed_as_it_was_read() {
        let mut bench = a_bench();
        let planned = plan_on(&bench, &parsed(&["song", "rename", "River", "to", "Rivers"])).expect("planned");
        let read = sp_model::parse_song_text("River", "[Verse 1]\nAs the file says");
        bench.outside.push((RIVER, Arc::new(read)));
        let answer = apply_on(&mut bench, planned, "song").expect("carried out");
        assert_eq!(answer.text, "Renamed River to Rivers.");
        assert_eq!(bench.read_again, [RIVER]);
        assert_eq!((song(&bench, RIVER).title.as_str(), song(&bench, RIVER).slide_count()), ("Rivers", 1));
        for words in
            [&["catalog", "keep-mine", "Morning"][..], &["catalog", "use-newer", "Morning"], &["song", "keep", "River"]]
        {
            let mut bench = a_bench();
            let parsed = parsed(words);
            let planned = plan_on(&bench, &parsed).expect("planned");
            apply_on(&mut bench, planned, command(&parsed)).expect("carried out");
            assert!(bench.read_again.is_empty(), "{words:?}");
        }
        // Deleting reads it again too, and says the title it then has; without --yes, nothing
        // is deleted.
        let mut bench = a_bench();
        let planned = plan_on(&bench, &parsed(&["song", "delete", "River"])).expect("planned");
        let Err(Refusal(reply)) = apply_on(&mut bench, planned, "song") else { panic!("deleted") };
        assert!(reply.text.ends_with("Add --yes to do it. It comes out of 2 playlists too."), "{}", reply.text);
        assert!(bench.state.removed_songs.is_empty() && bench.read_again == [RIVER]);
    }
}
