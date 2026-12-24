//! What was deleted that Undo puts back. The owner's rule: anything Undo can bring back goes at
//! once, with no question and no notice; anything it can't asks first (see `home::cant_undo`).
//! Each delete here keeps what went, with its place, in `HomeState::removed`; the app moves it
//! into its one history with the songs' changes (`ShowHistory` in main.rs), so Undo puts it back
//! where it was, picked, and Redo deletes it again.

use std::collections::{HashMap, HashSet};

use sp_engine::Show;
use sp_model::{ThemeTemplate, ThemeVersion, Uuid};

use crate::announcements::Announce;
use crate::home::HomeState;
use crate::i18n::{t, tf, tn};
use crate::service::{Item, Service, Services};
use crate::studio::SongFinder;

/// A kind of thing, as [`Removed::named`] gives it, in the language set: for what the window
/// says.
fn kind_shown(kind: &'static str) -> &'static str {
    match kind {
        "playlist" => t("notices.undo.kind.playlist", "playlist"),
        "library" => t("notices.undo.kind.library", "library"),
        "audio playlist" => t("notices.undo.kind.audio_playlist", "audio playlist"),
        "timer" => t("notices.undo.kind.timer", "timer"),
        "live value" => t("notices.undo.kind.live_value", "live value"),
        "message" => t("notices.undo.kind.message", "message"),
        "prop" => t("notices.undo.kind.prop", "prop"),
        "macro" => t("notices.undo.kind.macro", "macro"),
        "stage layout" => t("notices.undo.kind.stage_layout", "stage layout"),
        "template" => t("notices.undo.kind.template", "template"),
        "version" => t("notices.undo.kind.version", "version"),
        "media playlist" => t("notices.undo.kind.media_playlist", "media playlist"),
        "media" => t("notices.undo.kind.media", "media"),
        "backdrop" => t("notices.undo.kind.backdrop", "backdrop"),
        _ => kind,
    }
}

/// What Undo says of something it leaves as it is, changed since.
pub fn changed(name: &str) -> String {
    tf("notices.undo.changed", "{name} has changed since, so that can't be undone.", &[("name", name)])
}

/// What Undo of an import says of its songs that stayed (`App::import_songs_staying`), by their
/// titles.
pub fn stayed_words(titles: &[String]) -> String {
    titles.iter().map(|title| changed(&crate::i18n::quoted(title))).collect::<Vec<_>>().join(" ")
}

/// Items taken out of a playlist: the playlist (by its place, and its name, so that a playlist
/// since renamed or deleted is left alone), and each item with the place it had.
#[derive(Clone, Debug, PartialEq)]
pub struct RemovedItems {
    pub playlist: usize,
    pub name: String,
    pub items: Vec<(usize, Item)>,
    pub live_item: Option<usize>,
    pub chosen: Option<usize>,
}

impl RemovedItems {
    /// As [`Removed::forget_gone`]; `puts_back` is whether taking the step puts its items into
    /// the playlist, not out of it.
    fn forget_gone(&mut self, gone: &impl Gone, places: &mut [TheirPlaces], puts_back: bool) -> bool {
        // Its playlist by its name, the one at its place first: it may have been moved among the
        // playlists since, and moved back before the step is taken. When it can't be told, the
        // step's places can't be put right either: then it names no playlist, so taking it says
        // it can't be done ([`redo_items`]).
        let there = places.get(self.playlist).filter(|list| list.name == self.name).map(|_| self.playlist);
        let found = there.or_else(|| {
            let mut named = (0..places.len()).filter(|at| places[*at].name == self.name);
            named.next().filter(|_| named.next().is_none())
        });
        if found.is_none() {
            self.playlist = usize::MAX;
        }
        let all: Vec<usize> = self.items.iter().map(|(at, _)| *at).collect();
        // Where the items that name what is gone are while this step's items are in the playlist, its own included.
        let mut theirs: Vec<usize> =
            self.items.iter().filter(|(_, item)| gone.names(item)).map(|(at, _)| *at).collect();
        let others = found.map(|at| &mut places[at].at);
        theirs.extend(
            others
                .iter()
                .flat_map(|others| others.iter())
                .map(|at| if puts_back { place_after_putting_back(*at, &all) } else { *at }),
        );
        theirs.sort_unstable();
        theirs.dedup();
        self.items.retain(|(_, item)| !gone.names(item));
        for (at, _) in &mut self.items {
            *at -= theirs.partition_point(|gone| gone < at);
        }
        let now = |at| crate::service::place_after_taking_out(at, &theirs);
        self.live_item = self.live_item.and_then(now);
        self.chosen = self.chosen.and_then(now);
        if let Some(others) = others {
            let without = |at: &usize| crate::service::place_after_taking_out(*at, &all);
            *others = if puts_back { theirs } else { theirs.iter().filter_map(without).collect() };
        }
        !self.items.is_empty()
    }
}

/// Where the playlist is that a [`Removed::PlaylistReplaced`] step left as `from`: the one just so,
/// or the one with its mark that the church hasn't changed since. To put the church's `back`, that
/// is one still as TimelyChurch's service made it, whether made again meanwhile (TimelyChurch
/// changed it once more) or with a song's new title in it; to redo, one with the same items.
fn replaced_at(services: &Services, from: &Service, back: bool) -> Option<usize> {
    let list = &services.list;
    list.iter().position(|list| list == from).or_else(|| {
        let mark = from.origin.as_ref()?;
        list.iter().position(|list| {
            list.origin.as_ref().is_some_and(|origin| {
                let as_left =
                    if back { origin.made == list.fingerprint() } else { list.fingerprint() == from.fingerprint() };
                origin.source == mark.source && origin.key == mark.key && as_left
            })
        })
    })
}

/// What goes for good, so that no step of Undo or Redo is to bring it back: songs being deleted
/// ([`GoneSongs`]), or files the media bin turned away ([`GoneMedia`]).
pub trait Gone {
    /// Whether an item of a playlist names one of them.
    fn names(&self, item: &Item) -> bool;

    /// Whether the song at this place is one of them.
    fn has_song(&self, _song: usize) -> bool {
        false
    }

    /// Whether this key of a library's list names one of them.
    fn names_key(&self, _key: &str) -> bool {
        false
    }

    /// Where their items are in each playlist, in order.
    fn places_in(&self, services: &Services) -> Vec<TheirPlaces> {
        services.list.iter().map(|list| self.places_of(list)).collect()
    }

    fn places_of(&self, list: &Service) -> TheirPlaces {
        let at = (0..list.items.len()).filter(|at| self.names(&list.items[*at])).collect();
        TheirPlaces { name: list.name.clone(), at }
    }
}

/// Files added to the media bin by hand that couldn't be read, by their items' ids: they were never let
/// into it, so what they were put in meanwhile lets go of them. (The media playlists and their steps do
/// as the items leave the bin: [`Removed::forget_media`].)
pub struct GoneMedia<'a>(pub &'a [Uuid]);

impl Gone for GoneMedia<'_> {
    fn names(&self, item: &Item) -> bool {
        matches!(item, Item::Media { id, .. } if self.0.contains(id))
    }
}

/// Songs being deleted for good, while the song list still has them: which items name one of
/// them, told as opening an item finds its song ([`SongFinder`]). So an item saved under a song's
/// title goes with it, one that means another song of that title stays, and so does one whose
/// song is only missing (a library on a drive that isn't there). A title several songs have says
/// none of them; when all of them are deleted, its item goes too, as it does one by one.
pub struct GoneSongs<'a> {
    songs: HashSet<usize>,
    finder: SongFinder<'a>,
    /// The titles only they have.
    titles: HashSet<&'a str>,
}

impl<'a> GoneSongs<'a> {
    pub fn new(show: &'a Show, state: &'a HomeState, songs: &[usize]) -> GoneSongs<'a> {
        let songs: HashSet<usize> = songs.iter().copied().collect();
        let finder = SongFinder::new(show, state);
        let (mut titles, mut stay) = (HashSet::new(), HashSet::new());
        for (at, song) in show.presentations().iter().enumerate().filter(|(at, _)| finder.lists(*at)) {
            if songs.contains(&at) { &mut titles } else { &mut stay }.insert(song.title.as_str());
        }
        titles.retain(|title| !stay.contains(title));
        GoneSongs { songs, finder, titles }
    }
}

impl Gone for GoneSongs<'_> {
    fn names(&self, item: &Item) -> bool {
        matches!(item, Item::Song { key, .. } if self.names_key(key))
    }

    fn has_song(&self, song: usize) -> bool {
        self.songs.contains(&song)
    }

    fn names_key(&self, key: &str) -> bool {
        match self.finder.find(key) {
            Some(at) => self.has_song(at),
            None => key.strip_prefix("title:").is_some_and(|title| self.titles.contains(title)),
        }
    }
}

/// Where the items of what goes for good are in a playlist, in order, with the playlist's name,
/// which is how a step knows it again.
#[derive(Clone, Debug, PartialEq)]
pub struct TheirPlaces {
    pub name: String,
    pub at: Vec<usize>,
}

/// What the question asked before songs are deleted says of the playlists they are in, as they
/// come out of them for good: the one playlist by its name, several by how many. `None` when no
/// playlist has one.
pub fn out_of_playlists(show: &Show, state: &HomeState, songs: &[usize]) -> Option<String> {
    out_of_playlists_as(show, state, songs, crate::i18n::quoted)
}

/// The same, the playlist's name as `quoted` puts it: an AI assistant's question cleans and cuts
/// short every name in it (`asks::Names`).
pub(crate) fn out_of_playlists_as(
    show: &Show,
    state: &HomeState,
    songs: &[usize],
    quoted: impl Fn(&str) -> String,
) -> Option<String> {
    let gone = GoneSongs::new(show, state, songs);
    let lists: Vec<&Service> =
        state.services.list.iter().filter(|list| list.items.iter().any(|item| gone.names(item))).collect();
    Some(match (lists.as_slice(), songs.len()) {
        ([], _) => return None,
        ([one], 1) => tf(
            "dialogs.delete_song.playlist",
            "It comes out of the playlist {playlist} too.",
            &[("playlist", &quoted(&one.name))],
        ),
        ([one], _) => tf(
            "dialogs.delete_songs.playlist",
            "They come out of the playlist {playlist} too.",
            &[("playlist", &quoted(&one.name))],
        ),
        (many, 1) => tn(
            "dialogs.delete_song.playlists",
            many.len() as u64,
            "It comes out of {n} playlist too.",
            "It comes out of {n} playlists too.",
            &[],
        ),
        (many, _) => tn(
            "dialogs.delete_songs.playlists",
            many.len() as u64,
            "They come out of {n} playlist too.",
            "They come out of {n} playlists too.",
            &[],
        ),
    })
}

/// Where these items of the media bin are still used, with how many of each: songs (behind a
/// slide, announced by one, or placed on one), playlists, media playlists, macros, props, themes
/// and stage layouts. `None` when nowhere. Said before they are deleted, as nothing puts them back.
pub fn media_still_used(show: &Show, themes: &[sp_model::Theme], state: &HomeState, items: &[usize]) -> Option<String> {
    use sp_model::{Announced, ShowAction};
    let items: Vec<&sp_model::MediaItem> = items.iter().filter_map(|at| show.media().get(*at)).collect();
    let named = |id: &Uuid| items.iter().any(|item| item.id == *id);
    let acts = |actions: &[ShowAction]| {
        actions.iter().any(|action| match action {
            ShowAction::Media { id } | ShowAction::Announce { what: Announced::Media { id } } => named(id),
            _ => false,
        })
    };
    let files: Vec<&std::path::Path> =
        items.iter().filter(|item| item.ndi.is_none()).map(|item| item.path.as_path()).collect();
    let placed = |slide: &sp_model::Slide| {
        slide.objects.iter().any(|object| files.iter().any(|file| crate::images::shows_file(object, file)))
    };
    // Themes and layouts keep a file by its path, in many places: looked for as it is written.
    let written: Vec<String> =
        files.iter().filter_map(|file| serde_json::to_string(&file.to_string_lossy()).ok()).collect();
    let kept = |json: serde_json::Result<String>| json.is_ok_and(|json| written.iter().any(|path| json.contains(path)));

    let songs = show
        .presentations()
        .iter()
        .filter(|song| song.slides().any(|(_, slide)| acts(&slide.actions) || placed(slide)))
        .count() as u64;
    let playlists = state
        .services
        .list
        .iter()
        .filter(|list| list.items.iter().any(|item| matches!(item, Item::Media { id, .. } if named(id))))
        .count() as u64;
    let media_playlists =
        state.media_playlists.iter().filter(|list| files.iter().any(|file| list.has(file))).count() as u64;
    let macros = state.macros.iter().filter(|one| acts(&one.actions)).count() as u64;
    let props = state.props.iter().filter(|prop| placed(&prop.slide)).count() as u64;
    let themes = themes.iter().filter(|theme| kept(serde_json::to_string(theme))).count() as u64;
    let layouts = state.stage_layouts.iter().filter(|layout| kept(serde_json::to_string(layout))).count() as u64;
    let n = |n: u64, said: String| (n > 0).then_some(said);
    let places: Vec<String> = [
        n(songs, tn("dialogs.media_used.songs", songs, "{n} song", "{n} songs", &[])),
        n(playlists, tn("dialogs.media_used.playlists", playlists, "{n} playlist", "{n} playlists", &[])),
        n(
            media_playlists,
            tn("dialogs.media_used.media_playlists", media_playlists, "{n} media playlist", "{n} media playlists", &[]),
        ),
        n(macros, tn("dialogs.media_used.macros", macros, "{n} macro", "{n} macros", &[])),
        n(props, tn("dialogs.media_used.props", props, "{n} prop", "{n} props", &[])),
        n(themes, tn("dialogs.media_used.themes", themes, "{n} theme", "{n} themes", &[])),
        n(layouts, tn("dialogs.media_used.stage_layouts", layouts, "{n} stage layout", "{n} stage layouts", &[])),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!places.is_empty()).then(|| tf("dialogs.media_used", "Still used: {places}.", &[("places", &places.join(", "))]))
}

/// What the question asked before songs are deleted says of the screens, as the songs come off
/// them: the slide on screen, and the song on the Announcements layer. `None` when none is up.
pub fn off_the_screens(show: &Show, state: &HomeState, songs: &[usize]) -> Option<String> {
    off_the_screens_said(show, state, songs, songs.len() == 1)
}

/// The same where `songs` are some of the many that go (a songbook's).
pub fn some_off_the_screens(show: &Show, state: &HomeState, songs: &[usize]) -> Option<String> {
    off_the_screens_said(show, state, songs, false)
}

fn off_the_screens_said(show: &Show, state: &HomeState, songs: &[usize], one: bool) -> Option<String> {
    let slide = show.live().is_some_and(|live| songs.contains(&live.presentation)).then(|| {
        if one {
            t("dialogs.delete_song.live", "It\u{2019}s on the screens now; it comes off.")
        } else {
            t("dialogs.delete_songs.live", "One of them is on the screens now; it comes off.")
        }
    });
    let announces = |what: &Announce| matches!(what, Announce::Song(song) if songs.contains(song));
    let announced = state.announcement_live.as_ref().is_some_and(|(what, _)| announces(what)).then(|| {
        if one {
            t("dialogs.delete_song.announced", "It\u{2019}s playing on the Announcements layer; that stops.")
        } else {
            t("dialogs.delete_songs.announced", "One of them is playing on the Announcements layer; that stops.")
        }
    });
    let said: Vec<&str> = [slide, announced].into_iter().flatten().collect();
    (!said.is_empty()).then(|| said.join(" "))
}

/// Something deleted, as it was, with its place in its list.
#[derive(Clone, Debug, PartialEq)]
pub enum Removed {
    Items(RemovedItems),
    Playlist {
        at: usize,
        playlist: Service,
    },
    /// Not a delete but a change, kept the same way so one Undo takes it back (and Redo makes it
    /// again): the church's version of a playlist from TimelyChurch replaced by TimelyChurch's
    /// newer one (`timelychurch use-newer`), with the whole playlist before and after.
    PlaylistReplaced {
        was: Box<Service>,
        now: Box<Service>,
    },
    Library {
        at: usize,
        library: crate::libraries::Library,
    },
    AudioPlaylist {
        at: usize,
        playlist: crate::audio::Playlist,
    },
    Timer {
        at: usize,
        timer: crate::timers::Timer,
    },
    LiveValue {
        at: usize,
        entry: crate::live_values::Entry,
    },
    Message {
        at: usize,
        message: crate::messages::Message,
    },
    Prop {
        at: usize,
        prop: crate::props::Prop,
    },
    Macro {
        at: usize,
        made: crate::macros::Macro,
    },
    StageLayout {
        at: usize,
        layout: ThemeTemplate,
    },
    /// A template of a theme (by its id), from its usual templates (`set` `None`) or a version's.
    /// The last template of a version takes the version out of the theme: `version` keeps it
    /// then, with its place among the theme's versions, to put back with it.
    Template {
        theme: Uuid,
        set: Option<Uuid>,
        at: usize,
        template: ThemeTemplate,
        version: Option<(usize, ThemeVersion)>,
    },
    /// A version taken out of a theme (by its id), with its templates.
    Version {
        theme: Uuid,
        at: usize,
        version: ThemeVersion,
    },
    /// Pictures and videos taken out of a media playlist (by its id, and its name), each with
    /// its place in it; they stayed in the media bin.
    MediaPlaylistFiles {
        playlist: Uuid,
        name: String,
        files: Vec<(usize, std::path::PathBuf)>,
    },
    /// Not a delete but an add, kept the same way so one Undo takes it away (and Redo puts it
    /// back): the sample backgrounds that were added to the media bin, with their playlist.
    Samples(Box<crate::samples::Added>),
    Import(Box<crate::file_import::Added>),
    /// Not a delete but a change, kept the same way so one Undo takes it back (and Redo makes it
    /// again): a prop (by its id, and its name) given a picture from its tab's Picture choice,
    /// with what it showed before and after.
    PropDesign {
        prop: Uuid,
        name: String,
        was: Box<sp_model::Slide>,
        now: Box<sp_model::Slide>,
    },
    /// A change too, made by `object …` to the objects of a prop, a stage layout or a theme's
    /// template (a song's slide is in the song's own history): what they were and what they
    /// are now, so one Undo puts them back (and Redo makes the change again), while they are
    /// still as the step left them. `name` is the prop's, the layout's or the template's.
    Objects {
        name: String,
        of: Box<ObjectsOf>,
    },
    /// A change of a prop's, as `PropDesign` is: what live values its objects follow, changed by
    /// `prop link`, with what it showed before and after. Unlike a picture chosen, a page may make it,
    /// and may undo it; a prop on screen shows the step at once, as the change did.
    PropLinks {
        prop: Uuid,
        name: String,
        was: Box<sp_model::Slide>,
        now: Box<sp_model::Slide>,
    },
    /// A change too: the Backdrop given another picture, or taken away, with the one before
    /// and the one after (none: black). Each one's own copy of its picture is kept until the
    /// app quits (`backdrop.rs`), so either can come back.
    Backdrop {
        was: Option<Box<crate::backdrop::Backdrop>>,
        now: Option<Box<crate::backdrop::Backdrop>>,
    },
}

/// What `Removed::Objects` changed the objects of, with them before and after.
#[derive(Clone, Debug, PartialEq)]
pub enum ObjectsOf {
    Prop {
        prop: Uuid,
        was: Box<sp_model::Slide>,
        now: Box<sp_model::Slide>,
    },
    StageLayout {
        layout: Uuid,
        was: Box<ThemeTemplate>,
        now: Box<ThemeTemplate>,
    },
    /// A theme's template (by the theme's id), of its usual templates (`set` `None`) or a
    /// version's.
    Template {
        theme: Uuid,
        set: Option<Uuid>,
        was: Box<ThemeTemplate>,
        now: Box<ThemeTemplate>,
    },
}

/// What a change of a song from `now` to `then` deletes, as the command that would, by its row in
/// the command list: slides, an arrangement, or objects of a slide that stays.
pub fn deleted_from_song(now: &sp_model::Presentation, then: &sp_model::Presentation) -> Option<&'static str> {
    let slides = |song: &sp_model::Presentation| -> HashMap<Uuid, sp_model::Slide> {
        song.groups.iter().flat_map(|group| &group.slides).map(|slide| (slide.id, slide.clone())).collect()
    };
    let after = slides(then);
    let mut objects = false;
    for (id, slide) in slides(now) {
        match after.get(&id) {
            None => return Some("slide.delete"),
            Some(stays) => objects |= loses(&slide.objects, &stays.objects),
        }
    }
    if now.arrangements.iter().any(|one| !then.arrangements.iter().any(|other| other.id == one.id)) {
        return Some("song.arrangement.delete");
    }
    objects.then_some("object.delete")
}

/// Whether an object of `was` isn't in `now`.
fn loses(was: &[sp_model::Object], now: &[sp_model::Object]) -> bool {
    was.iter().any(|object| !now.iter().any(|other| other.id == object.id))
}

impl ObjectsOf {
    /// Whether the change took an object away, so that doing it again does.
    fn loses_objects(&self) -> bool {
        match self {
            ObjectsOf::Prop { was, now, .. } => loses(&was.objects, &now.objects),
            ObjectsOf::StageLayout { was, now, .. } => loses(&was.objects, &now.objects),
            ObjectsOf::Template { was, now, .. } => loses(&was.objects, &now.objects),
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            ObjectsOf::Prop { .. } => "prop",
            ObjectsOf::StageLayout { .. } => "stage layout",
            ObjectsOf::Template { .. } => "template",
        }
    }
}

/// Puts `thing` back at `at` in `list` (at its end if the list has since grown shorter).
fn put_back<T: Clone>(list: &mut Vec<T>, at: usize, thing: &T) -> usize {
    let at = at.min(list.len());
    list.insert(at, thing.clone());
    at
}

/// Takes the one with this id out of `list` again (a redo). False when it isn't there.
fn take_again<T>(list: &mut Vec<T>, is_it: impl Fn(&T) -> bool) -> Option<T> {
    let at = list.iter().position(is_it)?;
    Some(list.remove(at))
}

fn items_words(count: usize) -> String {
    tn("notices.undo.items", count as u64, "{n} item", "{n} items", &[])
}

fn items_taken_out(name: &str, count: usize) -> String {
    tf("notices.undo.label.items", "{items} taken out of {name}", &[("items", &items_words(count)), ("name", name)])
}

impl Removed {
    /// The policy refusal for a history step a remote page could never make.
    pub fn at_computer(&self) -> Option<crate::remote::policy::AtComputer> {
        use crate::remote::policy::AtComputer;
        match self {
            Self::LiveValue { .. } => Some(AtComputer::LiveValues),
            Self::Backdrop { .. } => Some(AtComputer::Backdrop),
            Self::Samples(_) => Some(AtComputer::Samples),
            Self::Import(_) => Some(AtComputer::ImportSongs),
            Self::PropDesign { .. } => Some(AtComputer::PropDesign),
            _ => None,
        }
    }

    /// The command that deletes such a thing, by its row in the command list: who may not send it
    /// may not delete the thing again by a Redo either (`App::redo_deletes`). `None` for most changes
    /// and adds kept the same way, and for what [`at_computer`](Self::at_computer) keeps.
    pub fn deleted_by(&self) -> Option<&'static str> {
        match self {
            Self::Items(_) => Some("playlist.remove"),
            Self::Playlist { .. } => Some("playlist.delete"),
            // A change, but one that takes out what the church had put in.
            Self::PlaylistReplaced { .. } => Some("timelychurch.use-newer"),
            Self::Library { .. } => Some("library.delete"),
            Self::AudioPlaylist { .. } => Some("audio.playlist.delete"),
            Self::Timer { .. } => Some("timer.delete"),
            Self::Message { .. } => Some("message.delete"),
            Self::Prop { .. } => Some("prop.delete"),
            Self::Macro { .. } => Some("macro.delete"),
            Self::StageLayout { .. } => Some("stage.layout-delete"),
            Self::Template { .. } => Some("theme.template-delete"),
            Self::Version { .. } => Some("version.remove"),
            Self::MediaPlaylistFiles { .. } => Some("media-playlist.remove"),
            Self::Objects { of, .. } => of.loses_objects().then_some("object.delete"),
            Self::LiveValue { .. }
            | Self::Samples(_)
            | Self::Import(_)
            | Self::PropDesign { .. }
            | Self::PropLinks { .. }
            | Self::Backdrop { .. } => None,
        }
    }

    /// What kind of thing it is and its name, as a reply names it.
    fn named(&self) -> (&'static str, &str) {
        match self {
            Removed::Items(removed) => ("playlist", &removed.name),
            Removed::Playlist { playlist, .. } => ("playlist", &playlist.name),
            Removed::PlaylistReplaced { was, .. } => ("playlist", &was.name),
            Removed::Library { library, .. } => ("library", &library.name),
            Removed::AudioPlaylist { playlist, .. } => ("audio playlist", &playlist.name),
            Removed::Timer { timer, .. } => ("timer", &timer.name),
            Removed::LiveValue { entry, .. } => ("live value", &entry.definition.name),
            Removed::Message { message, .. } => ("message", &message.name),
            Removed::Prop { prop, .. } => ("prop", &prop.name),
            Removed::PropDesign { name, .. } | Removed::PropLinks { name, .. } => ("prop", name),
            Removed::Objects { name, of } => (of.kind(), name),
            Removed::Backdrop { was, now } => {
                ("backdrop", now.as_ref().or(was.as_ref()).map_or("", |backdrop| backdrop.name.as_str()))
            }
            Removed::Macro { made, .. } => ("macro", &made.name),
            Removed::StageLayout { layout, .. } => ("stage layout", &layout.name),
            Removed::Template { template, .. } => ("template", &template.name),
            Removed::Version { version, .. } => ("version", &version.name),
            Removed::MediaPlaylistFiles { name, .. } => ("media playlist", name),
            Removed::Samples(_) => ("media", crate::samples::PLAYLIST_NAME),
            Removed::Import(_) => ("import", ""),
        }
    }

    /// Whether it is the sample backgrounds added, which the app keeps (they are in its media
    /// bin): the app takes them away and puts them back (`App::redo_samples`), not
    /// [`redo`](Self::redo).
    pub fn is_samples(&self) -> bool {
        matches!(self, Removed::Samples(_))
    }

    /// The kind of thing it changed, for undoing one assistant session's changes
    /// (`agents_cli`): a later step by anyone else that changed the same kind stops it there,
    /// so nothing a person did since is undone or lost. `None` for an import and the sample
    /// backgrounds, which add to everything.
    pub fn subject(&self) -> Option<&'static str> {
        Some(match self {
            Removed::Items(_) | Removed::Playlist { .. } | Removed::PlaylistReplaced { .. } => "playlists",
            Removed::Library { .. } => "libraries",
            Removed::AudioPlaylist { .. } => "audio playlists",
            Removed::Timer { .. } => "timers",
            Removed::LiveValue { .. } => "live values",
            Removed::Message { .. } => "messages",
            Removed::Prop { .. } | Removed::PropDesign { .. } | Removed::PropLinks { .. } => "props",
            Removed::Macro { .. } => "macros",
            Removed::StageLayout { .. } => "stage layouts",
            Removed::Template { .. } | Removed::Version { .. } => "themes",
            Removed::Objects { of, .. } => match **of {
                ObjectsOf::Prop { .. } => "props",
                ObjectsOf::StageLayout { .. } => "stage layouts",
                ObjectsOf::Template { .. } => "themes",
            },
            Removed::MediaPlaylistFiles { .. } => "media playlists",
            Removed::Backdrop { .. } => "backdrop",
            Removed::Samples(_) | Removed::Import(_) => return None,
        })
    }

    /// Whether it was in a theme, which the app keeps: the app puts it back
    /// (`App::redo_theme_removed`), not [`redo`](Self::redo).
    pub fn in_a_theme(&self) -> bool {
        matches!(self, Removed::Template { .. } | Removed::Version { .. })
            || matches!(self, Removed::Objects { of, .. } if matches!(**of, ObjectsOf::Template { .. }))
    }

    /// What the history can take back or do again.
    pub fn label(&self) -> String {
        match self {
            Removed::Items(removed) => items_taken_out(&removed.name, removed.items.len()),
            Removed::MediaPlaylistFiles { name, files, .. } => items_taken_out(name, files.len()),
            Removed::Import(_) => t("notices.undo.label.import", "the import").to_owned(),
            Removed::Samples(_) => t("notices.undo.label.samples", "the sample backgrounds added").to_owned(),
            Removed::PropDesign { name, .. } => {
                tf("notices.undo.label.prop_picture", "a picture change to the prop {name}", &[("name", name)])
            }
            Removed::PropLinks { name, .. } => {
                tf("notices.undo.label.prop_links", "a live value change to the prop {name}", &[("name", name)])
            }
            Removed::PlaylistReplaced { was, .. } => tf(
                "notices.undo.label.playlist_newer",
                "TimelyChurch's newer version of {name}",
                &[("name", &was.name)],
            ),
            Removed::Backdrop { .. } => t("notices.undo.label.backdrop", "a change to the backdrop").to_owned(),
            Removed::Objects { name, of } => tf(
                "notices.undo.label.objects",
                "a change to the objects of the {kind} {name}",
                &[("kind", kind_shown(of.kind())), ("name", name)],
            ),
            _ => {
                let (kind, name) = self.named();
                tf(
                    "notices.undo.label.deleted",
                    "the {kind} {name} deleted",
                    &[("kind", kind_shown(kind)), ("name", name)],
                )
            }
        }
    }

    /// What `sp undo` (or `sp redo`) says it did: put it back (`back`), or deleted it again. The
    /// window says nothing: what is put back is there to see.
    pub fn said(&self, back: bool) -> String {
        let taken_out = match self {
            Removed::Items(removed) => Some((
                match removed.items.as_slice() {
                    [(_, one)] => one.title().to_owned(),
                    many => items_words(many.len()),
                },
                &removed.name,
            )),
            Removed::MediaPlaylistFiles { name, files, .. } => Some((
                match files.as_slice() {
                    [(_, one)] => one.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
                    many => items_words(many.len()),
                },
                name,
            )),
            _ => None,
        };
        if matches!(self, Removed::Import(_)) {
            return if back {
                t("control.undo.undid_import", "Undid the import.")
            } else {
                t("control.undo.redid_import", "Redid the import.")
            }
            .to_owned();
        }
        if let Removed::PropDesign { name, .. } = self {
            return if back {
                tf(
                    "control.undo.prop_before",
                    "Put back what the prop {name} showed before its picture was chosen.",
                    &[("name", name)],
                )
            } else {
                tf("control.undo.prop_again", "Gave the prop {name} the picture chosen again.", &[("name", name)])
            };
        }
        if let Removed::PlaylistReplaced { was, .. } = self {
            let name = [("name", was.name.as_str())];
            return if back {
                tf("control.undo.playlist_yours", "{name} is your version again.", &name)
            } else {
                tf("control.undo.playlist_newer_again", "{name} is as TimelyChurch has it again.", &name)
            };
        }
        if let Removed::Objects { name, of } = self {
            let args = [("kind", kind_shown(of.kind())), ("name", name.as_str())];
            return if back {
                tf("control.undo.objects_back", "Put the objects of the {kind} {name} back as they were.", &args)
            } else {
                tf("control.undo.objects_again", "Made the change to the objects of the {kind} {name} again.", &args)
            };
        }
        if let Removed::PropLinks { name, .. } = self {
            return if back {
                tf(
                    "control.undo.prop_links_before",
                    "Put back the live values the prop {name} followed before.",
                    &[("name", name)],
                )
            } else {
                tf("control.undo.prop_links_again", "Gave the prop {name} its live values again.", &[("name", name)])
            };
        }
        if let Removed::Backdrop { was, now } = self {
            let to = if back { was } else { now };
            return match to {
                Some(backdrop) => tf(
                    "control.undo.backdrop_again",
                    "{name} is the backdrop again.",
                    &[("name", &backdrop.bare_name())],
                ),
                None => t(
                    "control.undo.no_backdrop_again",
                    "No backdrop again: the screens are black when nothing is showing.",
                )
                .to_owned(),
            };
        }
        if self.is_samples() {
            // An add: Undo (`back`) takes it away, and Redo puts it back.
            return if back {
                t("control.undo.samples_away", "Took the sample backgrounds away.")
            } else {
                t("control.undo.samples_back", "Put the sample backgrounds back.")
            }
            .to_owned();
        }
        if let Some((what, name)) = taken_out {
            return if back {
                tf("control.undo.items_back", "Put {what} back in {name}.", &[("what", &what), ("name", name)])
            } else {
                tf(
                    "control.undo.items_out_again",
                    "Took {what} out of {name} again.",
                    &[("what", &what), ("name", name)],
                )
            };
        }
        let (kind, name) = self.named();
        let args = [("kind", kind_shown(kind)), ("name", name)];
        if back {
            tf("control.undo.deleted_back", "Put the {kind} {name} back.", &args)
        } else {
            tf("control.undo.deleted_again", "Deleted the {kind} {name} again.", &args)
        }
    }

    /// Why Undo (or Redo) couldn't: what it was in has changed too much since.
    pub fn changed_since(&self) -> String {
        let (kind, name) = self.named();
        match self {
            Removed::Items(_) | Removed::MediaPlaylistFiles { .. } => changed(name),
            Removed::Import(_) => t(
                "notices.undo.import_changed",
                "The playlist or library the import went into has changed since, so that can't be done.",
            )
            .to_owned(),
            Removed::Samples(_) => {
                t("notices.undo.samples_changed", "The sample backgrounds have changed since, so that can't be done.")
                    .to_owned()
            }
            _ => tf(
                "notices.undo.kind_changed",
                "The {kind} {name} has changed since, so that can't be undone.",
                &[("kind", kind_shown(kind)), ("name", name)],
            ),
        }
    }

    /// As [`Removed::redo`], for `undo` and `redo` from a page, a button, an assistant or `sp`: a
    /// playlist, library, prop or stage layout put back is in its list again, and the window stays
    /// on the playlist or library it lists, its open item, and the prop or layout in the editor.
    pub fn redo_by_command(&self, state: &mut HomeState, back: bool) -> bool {
        // What the editor has open keeps its place in a list that something was put into at `at`.
        let past = |place: &mut usize, at: usize| *place += usize::from(at <= *place);
        match self {
            Removed::Playlist { at, playlist } if back => {
                let services = &mut state.services;
                let mut front = services.front_at();
                let at = put_back(&mut services.list, *at, playlist);
                past(&mut front, at);
                services.current = front;
                services.changed = true;
                state.playlists_moved(|place| Some(place + usize::from(at <= place)));
                true
            }
            Removed::Library { at, library } if back => {
                put_back(&mut state.libraries, *at, library);
                state.libraries_changed = true;
                true
            }
            Removed::Prop { at, prop } if back && state.editing.is_some() => {
                let at = put_back(&mut state.props, *at, prop);
                state.props_changed = true;
                if let Some(draft) =
                    state.editing.as_mut().filter(|draft| draft.at.presentation == crate::props::PROP_SLOT)
                {
                    past(&mut draft.at.slide, at);
                }
                true
            }
            Removed::StageLayout { at, layout } if back => {
                let at = put_back(&mut state.stage_layouts, *at, layout);
                state.stage_layouts_changed = true;
                if let Some(draft) = state.editing.as_mut().filter(|draft| crate::stage_editor::is_stage(draft)) {
                    past(&mut draft.at.slide, at);
                    past(&mut state.stage_edit.0, at);
                }
                true
            }
            _ => self.redo(state, back),
        }
    }

    /// Puts it back where it was, picked where its list picks (`back`), or deletes it again (a
    /// redo), as the app's history asks. False, changing nothing, when what it was in has
    /// changed so much that it can't be.
    pub fn redo(&self, state: &mut HomeState, back: bool) -> bool {
        match self {
            Removed::Items(removed) => redo_items(state, removed, back),
            Removed::Playlist { at, playlist } => {
                let services = &mut state.services;
                if back {
                    let at = put_back(&mut services.list, *at, playlist);
                    // It is in front again, and listed.
                    services.current = at;
                    services.chosen = None;
                    services.changed = true;
                    state.playlist_open = true;
                    state.playlists_moved(|place| Some(place + usize::from(at <= place)));
                    true
                } else {
                    let gone = services.list.get(*at) == Some(playlist) && services.remove_at(*at);
                    if gone {
                        state.playlists_moved(|place| crate::service::place_after_taking_out(place, &[*at]));
                    }
                    gone
                }
            }
            Removed::PlaylistReplaced { was, now } => {
                // Only while the church hasn't changed it since: a change isn't undone with it.
                let (from, to) = if back { (now, was) } else { (was, now) };
                let Some(at) = replaced_at(&state.services, from, back) else { return false };
                let live = state.live_item;
                crate::timelychurch::replace_playlist(state, at, (**to).clone(), live);
                true
            }
            Removed::Library { at, library } => {
                let gone = if back {
                    put_back(&mut state.libraries, *at, library);
                    // It is the library shown again.
                    state.library_shown = Some(library.id);
                    state.playlist_open = false;
                    true
                } else {
                    let gone = take_again(&mut state.libraries, |have| have.id == library.id).is_some();
                    if state.library_shown == Some(library.id) {
                        state.library_shown = None;
                    }
                    gone
                };
                state.libraries_changed |= gone;
                gone
            }
            Removed::AudioPlaylist { at, playlist } => {
                let playing = state.audio_playing.track;
                let audio = &mut state.audio;
                if back {
                    audio.current = put_back(&mut audio.playlists, *at, playlist);
                    // A track of it that was playing is in its playlist again.
                    if audio.leaving.as_ref().is_some_and(|leaving| leaving.playlist == playlist.id) {
                        audio.leaving = None;
                    }
                } else {
                    let Some(at) = audio.playlists.iter().position(|have| have.id == playlist.id) else { return false };
                    if !audio.remove_playlist(at, playing) {
                        return false;
                    }
                    audio.current = audio.current.min(audio.playlists.len() - 1);
                }
                state.audio_changed = true;
                true
            }
            Removed::Timer { at, timer } => {
                let done = if back {
                    put_back(&mut state.timers, *at, timer);
                    true
                } else {
                    take_again(&mut state.timers, |have| have.id == timer.id).is_some()
                };
                state.timers_changed |= done;
                done
            }
            Removed::LiveValue { at, entry } => {
                let store = &mut state.live_values;
                let id = entry.definition.id;
                if back {
                    if store.find(&entry.definition.name).is_some()
                        || store.entries.iter().any(|have| have.definition.id == id)
                    {
                        return false;
                    }
                    put_back(&mut store.entries, *at, entry);
                } else if take_again(&mut store.entries, |have| have.definition.id == id).is_none() {
                    return false;
                }
                store.changed();
                true
            }
            Removed::Message { at, message } => {
                let done = if back {
                    put_back(&mut state.messages, *at, message);
                    true
                } else {
                    let gone = take_again(&mut state.messages, |have| have.id == message.id).is_some();
                    if state.message_live.take_if(|(live, _)| live.id == message.id).is_some() {
                        crate::showstate::overlay("message", false, message.id, &message.name);
                    }
                    gone
                };
                state.messages_changed |= done;
                done
            }
            Removed::Prop { at, prop } => {
                if back {
                    let at = put_back(&mut state.props, *at, prop);
                    state.props_changed = true;
                    // In the Edit view's props (or their empty list), it is the one open again.
                    let props_open =
                        state.editing.as_ref().is_some_and(|draft| draft.at.presentation == crate::props::PROP_SLOT);
                    if props_open || (state.props_editor_open && state.editing.is_none()) {
                        state.editing = crate::studio::prop_draft(state, at);
                        state.props_editor_open = false;
                    }
                    true
                } else {
                    let at = state.props.iter().position(|have| have.id == prop.id);
                    at.and_then(|at| state.take_prop(at)).is_some()
                }
            }
            Removed::PropDesign { prop, was, now, .. } | Removed::PropLinks { prop, was, now, .. } => {
                // Only while it shows what the step left: a later change isn't undone with it.
                let (from, to) = if back { (now, was) } else { (was, now) };
                let Some(at) = state.props.iter().position(|have| have.id == *prop) else { return false };
                if state.props[at].slide != **from {
                    return false;
                }
                let on_screen = matches!(self, Removed::PropLinks { .. });
                state.redesign_prop(at, (**to).clone(), on_screen);
                true
            }
            Removed::Macro { at, made } => {
                let done = if back {
                    put_back(&mut state.macros, *at, made);
                    true
                } else {
                    take_again(&mut state.macros, |have| have.id == made.id).is_some()
                };
                state.macros_changed |= done;
                done
            }
            Removed::StageLayout { at, layout } => {
                if back {
                    let at = put_back(&mut state.stage_layouts, *at, layout);
                    state.stage_layouts_changed = true;
                    // In Edit › Stage, it is the one open again.
                    if state.editing.as_ref().is_some_and(crate::stage_editor::is_stage) {
                        state.stage_edit = (at, None);
                        state.editing = crate::stage_editor::draft(state, at);
                    }
                    true
                } else {
                    let at = state.stage_layouts.iter().position(|have| have.id == layout.id);
                    at.and_then(|at| crate::stage_editor::take_out(state, at)).is_some()
                }
            }
            Removed::MediaPlaylistFiles { playlist, files, .. } => {
                let Some(list) = state.media_playlists.iter_mut().find(|have| have.id == *playlist) else {
                    return false;
                };
                if back {
                    // Each at its old place, the earliest first, so every place is as it was.
                    for (at, file) in files {
                        let at = (*at).min(list.files.len());
                        list.files.insert(at, file.clone());
                    }
                } else {
                    let there = files.iter().all(|(at, file)| list.files.get(*at) == Some(file));
                    if !there {
                        return false;
                    }
                    for (at, _) in files.iter().rev() {
                        list.files.remove(*at);
                    }
                }
                state.media_playlists_changed = true;
                true
            }
            Removed::Backdrop { was, now } => {
                let (from, to) = if back { (now, was) } else { (was, now) };
                // Changed since by another road, or its copy is gone: left as it is.
                let copy_there = to.as_ref().is_none_or(|b| b.path().is_some_and(|path| path.is_file()));
                if state.backdrop.as_ref().map(|b| b.id) != from.as_ref().map(|b| b.id) || !copy_there {
                    return false;
                }
                // Size and Always Stays Up are as they are now: they belong to no one picture.
                let (fit, keep) = state.backdrop.as_ref().map_or((None, None), |b| (Some(b.fit), Some(b.keep)));
                state.backdrop = to.as_ref().map(|b| crate::backdrop::Backdrop {
                    fit: fit.unwrap_or(b.fit),
                    keep: keep.unwrap_or(b.keep),
                    ..(**b).clone()
                });
                state.backdrop_missing = false;
                true
            }
            Removed::Objects { of, .. } => redo_objects(state, of, back),
            // The app keeps the themes, and puts these back itself (see `redo_in_theme`).
            Removed::Template { .. } | Removed::Version { .. } | Removed::Samples(_) | Removed::Import(_) => false,
        }
    }

    /// Whether an item the step holds names what goes for good.
    pub fn names(&self, gone: &impl Gone) -> bool {
        use crate::file_import::Added;
        let items = |items: &RemovedItems| items.items.iter().any(|(_, item)| gone.names(item));
        match self {
            Removed::Items(taken) => items(taken),
            Removed::Playlist { playlist, .. } => !gone.places_of(playlist).at.is_empty(),
            Removed::PlaylistReplaced { was, now } => {
                [was, now].into_iter().any(|list| !gone.places_of(list).at.is_empty())
            }
            Removed::Import(added) => {
                let put = match &**added {
                    // (All of it, where Redo has only what went.)
                    Added::Whole(whole) => whole.all.as_deref().unwrap_or(whole).by_hand.as_deref(),
                    added => Some(added),
                };
                matches!(put, Some(Added::Playlist(added)) if items(added))
            }
            _ => false,
        }
    }

    /// Takes the items of what goes for good out of the step, so Undo (or Redo, for a
    /// step to `redo`) brings none of them back, and moves the places of its other items past
    /// them. `places` are where such items are in each playlist as the playlists are before this
    /// step is taken; they are left as they are after it, for the step before it. False when
    /// nothing is left of the step.
    pub fn forget_gone(&mut self, gone: &impl Gone, places: &mut Vec<TheirPlaces>, redo: bool) -> bool {
        use crate::file_import::Added;
        match self {
            Removed::Items(items) => items.forget_gone(gone, places, !redo),
            Removed::Playlist { at, playlist } => {
                let theirs = gone.places_of(playlist);
                if !theirs.at.is_empty() {
                    playlist.edit(|items| items.retain(|(item, _)| !gone.names(item)));
                }
                if !redo {
                    places.insert((*at).min(places.len()), theirs);
                } else if places.get(*at).is_some_and(|list| list.name == playlist.name) {
                    places.remove(*at);
                }
                true
            }
            Removed::PlaylistReplaced { was, now } => {
                // The playlist is as the step left it, or was made again since (then it is known by
                // its name, if only one has it), and is the other one once the step is taken.
                let (from, to) = if redo { (&*was, &*now) } else { (&*now, &*was) };
                let (there, then) = (gone.places_of(from), gone.places_of(to));
                let at = places.iter().position(|list| *list == there).or_else(|| {
                    let mut named = (0..places.len()).filter(|at| places[*at].name == there.name);
                    named.next().filter(|_| named.next().is_none())
                });
                if let Some(at) = at {
                    places[at] = then;
                }
                for playlist in [was, now] {
                    if !gone.places_of(playlist).at.is_empty() {
                        playlist.edit(|items| items.retain(|(item, _)| !gone.names(item)));
                    }
                }
                true
            }
            Removed::Library { library, .. } => {
                library.songs.retain(|key| !gone.names_key(key));
                true
            }
            // Adds: Redo puts the songs in, Undo takes them out.
            Removed::Import(added) => match added.as_mut() {
                Added::Whole(whole) => {
                    let still_put = whole.by_hand.as_mut().is_some_and(|added| added.forget_gone(gone, places, redo));
                    // All of it is there once Redo has put back what went, which `places` are now as after.
                    if let Some(all) = &mut whole.all {
                        if let Some(added) = &mut all.by_hand {
                            added.forget_gone(gone, &mut places.clone(), false);
                        }
                        all.forget(|at| gone.has_song(at), |key| gone.names_key(key));
                    }
                    // Its playlists come after the others, and are there only once it is in.
                    if redo {
                        places.extend(whole.lists.iter().map(|list| gone.places_of(list)));
                    } else {
                        for list in whole.lists.iter().rev() {
                            if let Some(at) = places.iter().rposition(|have| have.name == list.name) {
                                places.remove(at);
                            }
                        }
                    }
                    for list in &mut whole.lists {
                        list.edit(|items| items.retain(|(item, _)| !gone.names(item)));
                    }
                    whole.forget(|at| gone.has_song(at), |key| gone.names_key(key)) || still_put
                }
                added => added.forget_gone(gone, places, redo),
            },
            _ => true,
        }
    }

    /// Takes a file whose item is deleted from the media bin for good out of the step, so Undo (or Redo,
    /// for a step to `redo`) doesn't put it back in a media playlist, and moves the places of its other
    /// files past it. `places` is where the file is in each media playlist (by its id) as they are before
    /// this step is taken, and is left as it is after it. False when nothing is left of the step.
    pub fn forget_media(&mut self, file: &std::path::Path, places: &mut HashMap<Uuid, usize>, redo: bool) -> bool {
        let Removed::MediaPlaylistFiles { playlist, files, .. } = self else { return true };
        let all: Vec<usize> = files.iter().map(|(at, _)| *at).collect();
        // Where it is while this step's files are in the playlist.
        let own = files.iter().find(|(_, have)| have == file).map(|(at, _)| *at);
        let at = own.or_else(|| {
            let now = places.get(playlist).copied()?;
            Some(if redo { now } else { place_after_putting_back(now, &all) })
        });
        let Some(at) = at else { return true };
        let after = if redo { crate::service::place_after_taking_out(at, &all) } else { Some(at) };
        match after {
            Some(after) => places.insert(*playlist, after),
            None => places.remove(playlist),
        };
        files.retain(|(_, have)| have != file);
        for (place, _) in files.iter_mut().filter(|(place, _)| *place > at) {
            *place -= 1;
        }
        !files.is_empty()
    }

    /// Whether Undo or Redo of the step can bring back an object that shows this file.
    pub fn shows_file(&self, path: &std::path::Path) -> bool {
        let on = |slide: &sp_model::Slide| crate::images::on_slide(slide, path);
        let of = |template: &ThemeTemplate| template.objects.iter().any(|o| crate::images::shows_file(o, path));
        match self {
            Removed::Prop { prop, .. } => on(&prop.slide),
            Removed::PropDesign { was, now, .. } | Removed::PropLinks { was, now, .. } => on(was) || on(now),
            Removed::StageLayout { layout, .. } => of(layout),
            Removed::Template { template, version, .. } => {
                of(template) || version.as_ref().is_some_and(|(_, version)| version.templates.iter().any(of))
            }
            Removed::Version { version, .. } => version.templates.iter().any(of),
            Removed::Objects { of: changed, .. } => match &**changed {
                ObjectsOf::Prop { was, now, .. } => on(was) || on(now),
                ObjectsOf::StageLayout { was, now, .. } | ObjectsOf::Template { was, now, .. } => of(was) || of(now),
            },
            // (An import's songs stay among the show's. The Backdrop has a copy of its own.)
            Removed::Items(_)
            | Removed::Playlist { .. }
            | Removed::PlaylistReplaced { .. }
            | Removed::Library { .. }
            | Removed::AudioPlaylist { .. }
            | Removed::Timer { .. }
            | Removed::LiveValue { .. }
            | Removed::Message { .. }
            | Removed::Macro { .. }
            | Removed::MediaPlaylistFiles { .. }
            | Removed::Samples(_)
            | Removed::Import(_)
            | Removed::Backdrop { .. } => false,
        }
    }

    /// Whether a command may put this back as it was (`back`), or do it again: refused when that
    /// would delete the prop, stage layout or template open in the editor, or the box held there, or
    /// a prop, layout, message, timer or macro whose name or words are being typed.
    pub fn leaves_open(&self, state: &HomeState, themes: &[sp_model::Theme], back: bool) -> Result<(), String> {
        let in_theme = |id: Uuid| {
            let Some(mut after) = themes.iter().find(|theme| theme.id == id).cloned() else { return Ok(()) };
            self.redo_in_theme(&mut after, back).map_or(Ok(()), |_| state.leaves_open_template(&after))
        };
        match self {
            Removed::Prop { prop, .. } if !back => state.leaves_open_item(prop.id, &prop.name),
            Removed::StageLayout { layout, .. } if !back => state.leaves_open_item(layout.id, &layout.name),
            Removed::Message { message, .. } if !back => state.leaves_open_item(message.id, &message.name),
            Removed::Timer { timer, .. } if !back => state.leaves_open_item(timer.id, &timer.name),
            Removed::Macro { made, .. } if !back => state.leaves_open_item(made.id, &made.name),
            Removed::PropDesign { prop, name, was, now } | Removed::PropLinks { prop, name, was, now } => {
                state.keeps_box_of_item(*prop, name, if back { was } else { now })
            }
            Removed::Template { theme, .. } | Removed::Version { theme, .. } => in_theme(*theme),
            Removed::Objects { name, of } => match &**of {
                ObjectsOf::Prop { prop, was, now } => {
                    state.keeps_box_of_item(*prop, name, if back { was } else { now })
                }
                ObjectsOf::StageLayout { layout, was, now } => {
                    let after = crate::stage::as_slide(if back { was } else { now });
                    state.keeps_box_of_item(*layout, name, &after)
                }
                ObjectsOf::Template { theme, .. } => in_theme(*theme),
            },
            _ => Ok(()),
        }
    }

    /// For a template or a version: puts it back in its theme where it was (`back`; a version's
    /// last template comes back with its version), or deletes it again. Returns the set and the
    /// template the Theme Editor then shows, or `None`, changing nothing, when the theme has
    /// changed so much that it can't be.
    pub fn redo_in_theme(&self, theme: &mut sp_model::Theme, back: bool) -> Option<(Option<Uuid>, usize)> {
        let has = |theme: &sp_model::Theme, id: Uuid| theme.versions.iter().any(|have| have.id == id);
        Some(match (self, back) {
            (Removed::Template { version: Some((place, version)), .. }, true) if !has(theme, version.id) => {
                theme.versions.insert((*place).min(theme.versions.len()), version.clone());
                (Some(version.id), 0)
            }
            (Removed::Template { set, at, template, .. }, true) => {
                let templates = theme.set_mut(*set)?;
                let at = (*at).min(templates.len());
                templates.insert(at, template.clone());
                (*set, at)
            }
            (Removed::Template { set, template, .. }, false) => {
                let at = theme.set(*set).iter().position(|have| have.id == template.id)?;
                if !theme.remove_template_in(*set, at) {
                    return None;
                }
                (set.filter(|id| theme.has_version(*id)), at.saturating_sub(1))
            }
            (Removed::Version { at, version, .. }, true) if !has(theme, version.id) => {
                theme.versions.insert((*at).min(theme.versions.len()), version.clone());
                (Some(version.id), 0)
            }
            (Removed::Version { version, .. }, false) if theme.remove_version(version.id) => (None, 0),
            (Removed::Objects { of, .. }, back) => {
                let ObjectsOf::Template { set, was, now, .. } = &**of else { return None };
                // Only while it is as the step left it: a later change isn't undone with it.
                let (from, to) = if back { (now, was) } else { (was, now) };
                let templates = theme.set_mut(*set)?;
                let at = templates.iter().position(|have| have.id == from.id && *have == **from)?;
                templates[at] = (**to).clone();
                (*set, at)
            }
            _ => return None,
        })
    }
}

/// Puts a prop's or a stage layout's objects back as they were (`back`), or as the change left
/// them (a redo), only while they are as the step left them; an editor open on it shows them as
/// they now are. A template's are put back by the app (`redo_in_theme`).
fn redo_objects(state: &mut HomeState, of: &ObjectsOf, back: bool) -> bool {
    match of {
        ObjectsOf::Prop { prop, was, now } => {
            let (from, to) = if back { (now, was) } else { (was, now) };
            let Some(at) = state.props.iter().position(|have| have.id == *prop) else { return false };
            if state.props[at].slide != **from {
                return false;
            }
            state.redesign_prop(at, (**to).clone(), false).is_some()
        }
        ObjectsOf::StageLayout { layout, was, now } => {
            let (from, to) = if back { (now, was) } else { (was, now) };
            let Some(at) = state.stage_layouts.iter().position(|have| have.id == *layout) else { return false };
            if state.stage_layouts[at] != **from {
                return false;
            }
            state.stage_layouts[at] = (**to).clone();
            state.stage_layouts_changed = true;
            let open_there =
                state.editing.as_ref().is_some_and(|d| crate::stage_editor::is_stage(d) && d.at.slide == at);
            if open_there && let Some(open) = state.editing.take() {
                state.editing = crate::stage_editor::draft(state, at).map(|draft| draft.going_on(&open));
            }
            true
        }
        ObjectsOf::Template { .. } => false,
    }
}

impl crate::file_import::Added {
    /// As [`Removed::forget_gone`], of what an import by hand put into a playlist, a library or the
    /// song list.
    fn forget_gone(&mut self, gone: &impl Gone, places: &mut [TheirPlaces], redo: bool) -> bool {
        match self {
            Self::Playlist(items) => items.forget_gone(gone, places, redo),
            Self::Library { songs, .. } => {
                songs.retain(|key| !gone.names_key(key));
                !songs.is_empty()
            }
            Self::AllSongs(songs) => {
                songs.retain(|at| !gone.has_song(*at));
                !songs.is_empty()
            }
            Self::Whole(_) => true,
        }
    }
}

/// Puts items taken out of a playlist back where they were (`back`), picked out again in the
/// playlist in front, or takes them out again (a redo). False when the playlist has changed so
/// much that they can't be (it is gone, renamed, or the items aren't where they were).
pub(crate) fn redo_items(state: &mut HomeState, removed: &RemovedItems, back: bool) -> bool {
    let Some(playlist) = state.services.list.get(removed.playlist).filter(|list| list.name == removed.name) else {
        return false;
    };
    if back {
        if !state.services.put_back(removed.playlist, &removed.items) {
            return false;
        }
        if removed.playlist == state.services.current {
            // Each item put back pushes those from its place down, the earliest first.
            let places: Vec<usize> = removed.items.iter().map(|(at, _)| *at).collect();
            state.items_moved(|place| Some(place_after_putting_back(place, &places)));
            state.live_item = state.live_item.or(removed.live_item);
            state.services.chosen = state.services.chosen.or(removed.chosen);
            state.item_picks.places = places;
            state.item_picks.anchor = state.item_picks.places.first().copied();
            state.item_picks.made_in(&state.services);
        }
    } else {
        let there = removed.items.iter().all(|(at, item)| playlist.items.get(*at) == Some(item));
        if !there {
            return false;
        }
        let places: Vec<usize> = removed.items.iter().map(|(at, _)| *at).collect();
        state.services.remove_items(removed.playlist, &places);
        if removed.playlist == state.services.current {
            state.items_moved(|place| crate::service::place_after_taking_out(place, &places));
        }
        state.item_picks = crate::home::ItemPicks::default();
    }
    true
}

/// Where an item at `place` is once items were put back at `put` (the places they have now, in
/// order, as [`crate::service::Services::put_back`] puts them, the earliest first).
fn place_after_putting_back(place: usize, put: &[usize]) -> usize {
    put.iter().fold(place, |place, at| if place >= *at { place + 1 } else { place })
}

/// The deletes Undo covers, each keeping what went for the app's history. The window's menus,
/// keys and cards and the command line all delete through these.
impl HomeState {
    /// Takes items out of a playlist (by its place among the playlists) at once: no song is
    /// deleted, so nothing is asked, and nothing is said. Nothing on the screens changes, even
    /// when the item taken out is the one on screen. Returns what went.
    pub fn take_out_items(&mut self, playlist: usize, places: &[usize]) -> Vec<(usize, Item)> {
        let chosen = self.services.chosen;
        let items = self.services.remove_items(playlist, places);
        if items.is_empty() {
            return items;
        }
        let name = self.services.list.get(playlist).map_or_else(String::new, |list| list.name.clone());
        let was_taken = |at: &usize| playlist == self.services.current && items.iter().any(|(place, _)| place == at);
        self.removed.push(Removed::Items(RemovedItems {
            playlist,
            name,
            items: items.clone(),
            live_item: self.live_item.filter(was_taken),
            chosen: chosen.filter(was_taken),
        }));
        if playlist == self.services.current {
            self.item_picks = crate::home::ItemPicks::default();
            // What names an item by its place follows it (the other copy of a song taken out
            // is still known as itself); what named one taken out names none.
            let taken: Vec<usize> = items.iter().map(|(at, _)| *at).collect();
            self.items_moved(|place| crate::service::place_after_taking_out(place, &taken));
        }
        items
    }

    /// Deletes songs for good: out of the song list, every library and every playlist, with no
    /// step for Undo. `places` are where their items are in each playlist
    /// ([`GoneSongs::places_in`]). In the playlist in front, everything that names an item by its
    /// place follows it, and the slides stay where they were scrolled to.
    pub fn delete_songs(&mut self, songs: &[usize], places: &[TheirPlaces]) {
        for (playlist, TheirPlaces { at: places, .. }) in
            places.iter().enumerate().filter(|(_, list)| !list.at.is_empty())
        {
            let front = playlist == self.services.current;
            if front {
                self.item_picks.check(&self.services);
            }
            self.services.remove_items(playlist, places);
            if !front {
                continue;
            }
            let now = |place| crate::service::place_after_taking_out(place, places);
            let top = self.slides_top;
            self.items_moved(now);
            self.item_picks.kept_without(now, &self.services);
            // The item at the top of the slides stays there, or the one after it when it went.
            let last = self.services.front().items.len().checked_sub(1);
            if let (Some((was, _)), Some(last)) = (top.filter(|(was, _)| places[0] <= *was), last) {
                let after = was - places.partition_point(|at| *at < was);
                let (item, into) = self.slides_top.unwrap_or((after.min(last), 0.0));
                self.slides_hold = Some((item, into, crate::home::SLIDES_HOLD_PASSES));
            }
        }
        let keys: HashSet<&String> = songs.iter().filter_map(|at| self.song_keys.get(*at)).collect();
        for library in &mut self.libraries {
            let before = library.songs.len();
            library.songs.retain(|key| !keys.contains(key));
            self.libraries_changed |= library.songs.len() != before;
        }
        self.removed_songs.extend_from_slice(songs);
    }

    /// Deletes a playlist, by its place: the playlist in front stays in front, unless it is
    /// this one. The last playlist can't go. True when it went.
    pub fn delete_playlist(&mut self, at: usize) -> bool {
        let Some(playlist) = self.services.list.get(at).cloned() else { return false };
        if !self.services.remove_at(at) {
            return false;
        }
        // Another playlist's name being typed goes on: the next keys would run the show.
        self.playlists_moved(|place| crate::service::place_after_taking_out(place, &[at]));
        self.removed.push(Removed::Playlist { at, playlist });
        true
    }

    /// Deletes a song library (its presentations stay in All Presentations). True when it went.
    pub fn delete_library(&mut self, id: sp_model::Uuid) -> bool {
        let Some(at) = self.libraries.iter().position(|library| library.id == id) else { return false };
        let library = self.libraries.remove(at);
        if self.library_shown == Some(id) {
            self.library_shown = None;
        }
        self.libraries_changed = true;
        self.removed.push(Removed::Library { at, library });
        true
    }

    /// Deletes an audio playlist, by its place (not the last); a track of it that is playing
    /// plays on to its end. The one before it is shown. True when it went.
    pub fn delete_audio_playlist(&mut self, at: usize) -> bool {
        let Some(playlist) = self.audio.playlists.get(at).cloned() else { return false };
        if !self.audio.remove_playlist(at, self.audio_playing.track) {
            return false;
        }
        self.audio.current = at.saturating_sub(1).min(self.audio.playlists.len() - 1);
        self.audio_changed = true;
        self.removed.push(Removed::AudioPlaylist { at, playlist });
        true
    }

    /// Deletes a timer, by its place. Returns it.
    pub fn delete_timer(&mut self, at: usize) -> Option<crate::timers::Timer> {
        (at < self.timers.len()).then(|| {
            let timer = self.timers.remove(at);
            self.timers_changed = true;
            self.removed.push(Removed::Timer { at, timer: timer.clone() });
            timer
        })
    }

    /// Deletes a message, by its place; it comes off the screens if it is showing. Returns it.
    pub fn delete_message(&mut self, at: usize) -> Option<crate::messages::Message> {
        (at < self.messages.len()).then(|| {
            let message = self.messages.remove(at);
            if self.message_live.take_if(|(live, _)| live.id == message.id).is_some() {
                crate::showstate::overlay("message", false, message.id, &message.name);
            }
            self.messages_changed = true;
            self.removed.push(Removed::Message { at, message: message.clone() });
            message
        })
    }

    /// Gives a prop what it shows now (`slide`), to be saved; the Edit view, open on it, shows
    /// it as it now is, with what is typed there going on. With `on_screen`, a prop on the screens shows it at once, keeping its
    /// time there (as a slide on screen does a change made from the command line); otherwise it
    /// shows there once it is shown again, as the window's own changes do. What it showed before;
    /// `None` when there is no such prop.
    pub fn redesign_prop(&mut self, at: usize, slide: sp_model::Slide, on_screen: bool) -> Option<sp_model::Slide> {
        let prop = self.props.get_mut(at)?;
        let was = std::mem::replace(&mut prop.slide, slide);
        self.props_changed = true;
        if on_screen && let Some((live, _)) = self.props_live.iter_mut().find(|(live, _)| live.id == prop.id) {
            live.slide = prop.slide.clone();
        }
        let open_there = |draft: &mut crate::editor::EditDraft| {
            draft.at.presentation == crate::props::PROP_SLOT && draft.at.slide == at
        };
        if let Some(open) = self.editing.take_if(open_there) {
            self.editing = crate::studio::prop_draft(self, at).map(|draft| draft.going_on(&open));
        }
        Some(was)
    }

    /// Deletes a prop, by its place; it comes off the screens if it is showing, and the Edit
    /// view stays on a prop (see `take_prop`). Returns it.
    pub fn delete_prop(&mut self, at: usize) -> Option<crate::props::Prop> {
        let in_editor = self.editing.as_ref().is_some_and(|draft| draft.at.presentation == crate::props::PROP_SLOT);
        let prop = self.take_prop(at)?;
        self.removed.push(Removed::Prop { at, prop: prop.clone() });
        if in_editor {
            self.note_deleted_in_editor();
        }
        Some(prop)
    }

    /// Takes a prop out of the list (it comes off the screens), keeping the Edit view's props on
    /// a prop when they are open: the one open, wherever it went, or the one now in its place
    /// (the one before, for the last); with none left, the empty list of props stays open.
    pub fn take_prop(&mut self, at: usize) -> Option<crate::props::Prop> {
        if at >= self.props.len() {
            return None;
        }
        let editing_props = self.editing.as_ref().is_some_and(|draft| draft.at.presentation == crate::props::PROP_SLOT);
        let open = self.editing.as_ref().filter(|_| editing_props).map(|draft| draft.at.slide);
        let open_id = open.and_then(|open| self.props.get(open)).map(|prop| prop.id);
        let prop = self.props.remove(at);
        if self.props_live.iter().any(|(live, _)| live.id == prop.id) {
            crate::showstate::overlay("prop", false, prop.id, &prop.name);
        }
        self.props_live.retain(|(live, _)| live.id != prop.id);
        self.prop_rename.take_if(|(id, _)| *id == prop.id);
        self.props_changed = true;
        if editing_props {
            if self.props.is_empty() {
                self.editing = None;
                self.props_editor_open = true;
            } else {
                match open_id.and_then(|id| self.props.iter().position(|prop| prop.id == id)) {
                    Some(still) => {
                        if let Some(draft) = self.editing.as_mut() {
                            draft.at.slide = still;
                        }
                    }
                    None => self.editing = crate::studio::prop_draft(self, at.min(self.props.len() - 1)),
                }
            }
        }
        Some(prop)
    }

    /// Something was just deleted from one of the Edit view's lists: it takes its turn in the
    /// Edit view's undo order, so Command-Z there puts it back (from the app's history).
    pub fn note_deleted_in_editor(&mut self) {
        if self.editing.is_some() {
            self.edit_steps.push(crate::home::EditStep::Deleted);
            self.edit_redo.clear();
        }
    }

    /// Deletes a macro, by its place. Returns it.
    pub fn delete_macro(&mut self, at: usize) -> Option<crate::macros::Macro> {
        (at < self.macros.len()).then(|| {
            let made = self.macros.remove(at);
            self.macros_changed = true;
            self.removed.push(Removed::Macro { at, made: made.clone() });
            made
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A prop's name being typed ends when that prop goes, open in the editor or not: with no field
    /// left to end it, every key would go on as typing. Another prop going leaves it.
    #[test]
    fn a_props_name_being_typed_ends_only_with_its_own_prop() {
        let props = ["Logo", "Banner", "Clock"].into_iter().map(|name| crate::props::Prop::new(name.to_owned()));
        let mut state = HomeState { props: props.collect(), ..HomeState::default() };
        state.editing = crate::studio::prop_draft(&state, 0);
        let typed = Some((state.props[1].id, "Half a na".to_owned()));
        state.prop_rename.clone_from(&typed);
        assert!(state.take_prop(2).is_some());
        assert_eq!(state.prop_rename, typed, "another one gone");
        assert!(state.take_prop(1).is_some());
        assert_eq!(state.prop_rename, None);
    }

    /// Deleting media names every place that still uses it, once each, before it is gone.
    #[test]
    fn media_about_to_be_deleted_says_where_it_is_still_used() {
        use sp_model::{Announced, MediaItem, ShowAction, Slide};
        let mut show = Show::new(Vec::new());
        let sky = MediaItem::new("Sky.mp4".to_owned(), std::path::PathBuf::from("/media/Sky.mp4"));
        let sea = MediaItem::new("Sea.png".to_owned(), std::path::PathBuf::from("/media/Sea.png"));
        let (sky_id, sky_path) = (sky.id, sky.path.clone());
        let (sky, sea) = (show.add_media(sky), show.add_media(sea));
        let mut state = HomeState::default();
        assert_eq!(media_still_used(&show, &[], &state, &[sky, sea]), None);

        let twice = vec![Item::Media { id: sky_id, name: "Sky.mp4".to_owned() }; 2];
        state.services.list =
            vec![Service { name: "Sunday".to_owned(), items: twice, uids: Default::default(), origin: None }];
        let mut round = crate::media::Playlist::new("Walk-in".to_owned());
        round.toggle(&sky_path);
        state.media_playlists = vec![round];
        let mut one = crate::macros::Macro::new("Start".to_owned());
        one.actions = vec![ShowAction::Announce { what: Announced::Media { id: sky_id } }];
        state.macros = vec![one];
        let theme = sp_model::Theme {
            background_picture: Some(sky_path.to_string_lossy().into_owned()),
            ..sp_model::Theme::builtin()
        };
        assert_eq!(
            media_still_used(&show, &[theme], &state, &[sky]).as_deref(),
            Some("Still used: 1 playlist, 1 media playlist, 1 macro, 1 theme.")
        );
        assert_eq!(media_still_used(&show, &[], &state, &[sea]), None, "the other is used nowhere");

        let mut slide = Slide::new(Vec::new());
        slide.actions = vec![ShowAction::Media { id: sky_id }];
        let mut song = sp_model::parse_song_text("Hymn", "Morning has broken");
        song.groups[0].slides = vec![slide];
        show.add_presentation(std::sync::Arc::new(song));
        assert_eq!(
            media_still_used(&show, &[], &state, &[sky, sea]).as_deref(),
            Some("Still used: 1 song, 1 playlist, 1 media playlist, 1 macro.")
        );
    }

    /// A change `object …` made to a prop's or a stage layout's objects is one step: Undo puts
    /// them back and Redo makes it again, only while they are as the step left them; a theme's
    /// template is put back by the app.
    #[test]
    fn a_change_to_the_objects_of_a_prop_or_a_stage_layout_is_one_step() {
        let mut state = three_of_each();
        let prop = state.props[1].id;
        let was = state.props[1].slide.clone();
        let now = sp_model::Slide::new(vec![sp_model::Object::shape(sp_model::Shape::Star)]);
        state.props[1].slide = now.clone();
        let of = Box::new(ObjectsOf::Prop { prop, was: Box::new(was.clone()), now: Box::new(now.clone()) });
        let step = Removed::Objects { name: "Two".to_owned(), of };
        assert!(!step.in_a_theme());
        assert_eq!(step.at_computer(), None, "a page that may change objects may undo it");
        assert_eq!(step.label(), "a change to the objects of the prop Two");
        assert!(step.redo(&mut state, true));
        assert_eq!(state.props[1].slide, was);
        assert!(state.props_changed);
        assert_eq!(step.said(true), "Put the objects of the prop Two back as they were.");
        assert!(step.redo(&mut state, false));
        assert_eq!(state.props[1].slide, now);
        assert_eq!(step.said(false), "Made the change to the objects of the prop Two again.");
        // Changed since, it is left as it is.
        state.props[1].slide = sp_model::Slide::new(Vec::new());
        assert!(!step.redo(&mut state, true));
        assert!(state.props[1].slide.objects.is_empty());
        assert_eq!(step.changed_since(), "The prop Two has changed since, so that can't be undone.");

        let layout = crate::stage::new_layout("Band".to_owned());
        let mut moved = layout.clone();
        moved.name = "Moved".to_owned();
        state.stage_layouts = vec![moved.clone()];
        let of = Box::new(ObjectsOf::StageLayout {
            layout: layout.id,
            was: Box::new(layout.clone()),
            now: Box::new(moved.clone()),
        });
        let step = Removed::Objects { name: layout.name.clone(), of };
        assert!(step.redo(&mut state, true));
        assert_eq!(state.stage_layouts[0], layout);
        assert!(state.stage_layouts_changed);
        assert!(!step.redo(&mut state, true), "already put back");
        assert!(step.redo(&mut state, false));
        assert_eq!(state.stage_layouts[0], moved);

        let template = crate::stage::new_layout("Band".to_owned());
        let of = Box::new(ObjectsOf::Template {
            theme: sp_model::Uuid::from_u128(9),
            set: None,
            was: Box::new(template.clone()),
            now: Box::new(template),
        });
        let step = Removed::Objects { name: "Lyrics".to_owned(), of };
        assert!(step.in_a_theme());
        assert!(!step.redo(&mut state, true), "the app puts a template back");
    }

    /// TimelyChurch's newer version of a playlist taken in place of the church's is one step: Undo
    /// brings the church's back, the song on screen still known, and Redo takes the newer again,
    /// only while the playlist is as the step left it. A song deleted for good comes back with
    /// neither.
    #[test]
    fn a_playlist_replaced_by_a_newer_version_is_one_step() {
        struct Song(&'static str);
        impl Gone for Song {
            fn names(&self, item: &Item) -> bool {
                matches!(item, Item::Song { key, .. } if key == self.0)
            }
        }
        let list = |songs: &[&str]| Service {
            name: "Sunday".to_owned(),
            items: songs
                .iter()
                .map(|key| Item::Song { key: (*key).to_owned(), title: String::new(), show_with: None })
                .collect(),
            uids: Default::default(),
            origin: None,
        };
        let (was, now) = (list(&["a", "b", "ours"]), list(&["b", "a", "gone"]));
        let mut state = three_of_each();
        state.services.list[1] = now.clone();
        state.services.current = 1;
        (state.live_item, state.services.chosen) = (Some(0), Some(0));
        let mut step = Removed::PlaylistReplaced { was: Box::new(was.clone()), now: Box::new(now.clone()) };
        assert_eq!((step.label().as_str(), step.at_computer()), ("TimelyChurch's newer version of Sunday", None));
        assert!(step.redo_by_command(&mut state, true));
        assert_eq!(state.services.list[1], was);
        assert!(state.services.changed);
        assert_eq!((state.live_item, state.services.chosen), (Some(1), Some(1)), "the song on screen");
        assert_eq!(step.said(true), "Sunday is your version again.");
        assert!(step.redo(&mut state, false));
        assert_eq!(state.services.list[1], now);
        assert_eq!(step.said(false), "Sunday is as TimelyChurch has it again.");
        // Changed since, it is left as it is.
        state.services.list[1] = list(&["b"]);
        assert!(!step.redo(&mut state, true));
        assert_eq!(state.services.list[1], list(&["b"]));
        // A song deleted for good goes out of both, and the step before finds the playlist as it is.
        let gone = Song("gone");
        assert!(step.names(&gone));
        let mut places = vec![TheirPlaces { name: "Sunday".to_owned(), at: vec![2] }];
        assert!(step.forget_gone(&gone, &mut places, false));
        assert_eq!(places[0].at, Vec::<usize>::new());
        assert_eq!(step, Removed::PlaylistReplaced { was: Box::new(was), now: Box::new(list(&["b", "a"])) });
    }

    /// Undo of a newer playlist taken goes on working after a song in it got another title, and after
    /// TimelyChurch changed the service again and it was made anew: nobody here has changed it. Once
    /// somebody has, it is left alone.
    #[test]
    fn a_newer_playlist_made_again_since_can_still_be_undone() {
        let list = |key: &str, songs: &[(&str, &str)]| {
            let mut made = Service {
                name: "Sunday".to_owned(),
                items: songs.iter().map(|(key, title)| Item::song(*key, *title)).collect(),
                uids: Default::default(),
                origin: None,
            };
            made.origin = Some(crate::service::ServiceOrigin {
                source: "timelychurch".to_owned(),
                key: key.to_owned(),
                made: made.fingerprint(),
                keeps_repeats: true,
                date: None,
                newer: None,
                removed: false,
            });
            made
        };
        let mut was = list("c/setlist/1", &[("a", "A")]);
        was.items.push(Item::song("ours", "Ours"));
        let now = list("c/setlist/1", &[("b", "B")]);
        let step = Removed::PlaylistReplaced { was: Box::new(was.clone()), now: Box::new(now.clone()) };
        let mut state = three_of_each();
        // Another service's playlist, untouched too, is never taken for it.
        state.services.list[0] = list("c/setlist/2", &[("b", "B")]);
        let mut renamed = now;
        assert_eq!(renamed.refresh_song_titles(|_| Some("B, renamed")), 1);
        for since in [renamed, list("c/setlist/1", &[("b", "B"), ("c", "C")])] {
            state.services.list[1] = since;
            assert!(step.redo(&mut state, true));
            assert_eq!(state.services.list[1], was, "the church's own is back");
        }
        let mut changed = list("c/setlist/1", &[("b", "B")]);
        changed.items.push(Item::song("d", "D"));
        state.services.list[1] = changed.clone();
        assert!(!step.redo(&mut state, true));
        assert_eq!(state.services.list[1], changed);
    }

    /// A window with three of everything a delete here covers, each named One, Two, Three.
    fn three_of_each() -> HomeState {
        let names = ["One", "Two", "Three"];
        let mut state = HomeState::default();
        state.services.list = names
            .iter()
            .map(|name| Service { name: (*name).to_owned(), items: Vec::new(), uids: Default::default(), origin: None })
            .collect();
        state.libraries = names.iter().map(|name| crate::libraries::Library::new((*name).to_owned())).collect();
        state.audio.playlists = names.iter().map(|name| crate::audio::Playlist::new((*name).to_owned())).collect();
        state.timers = names.iter().map(|name| crate::timers::Timer::new((*name).to_owned())).collect();
        state.messages = names.iter().map(|name| crate::messages::Message::new((*name).to_owned())).collect();
        state.props = names.iter().map(|name| crate::props::Prop::new((*name).to_owned())).collect();
        state.macros = names.iter().map(|name| crate::macros::Macro::new((*name).to_owned())).collect();
        state
    }

    /// The names in every list, in order.
    fn names(state: &HomeState) -> Vec<Vec<String>> {
        vec![
            state.services.list.iter().map(|it| it.name.clone()).collect(),
            state.libraries.iter().map(|it| it.name.clone()).collect(),
            state.audio.playlists.iter().map(|it| it.name.clone()).collect(),
            state.timers.iter().map(|it| it.name.clone()).collect(),
            state.messages.iter().map(|it| it.name.clone()).collect(),
            state.props.iter().map(|it| it.name.clone()).collect(),
            state.macros.iter().map(|it| it.name.clone()).collect(),
        ]
    }

    /// Steps of an import, and a library deleted, forget a song deleted for good as well: Redo of
    /// the import brings in the others only, where they belong, and a step of that song alone goes.
    #[test]
    fn steps_of_an_import_and_of_a_library_forget_a_song_deleted() {
        use crate::file_import::Added;
        use crate::import_report::{IntoLibrary, Whole, WholeSong};
        let songs = ["Alpha", "Beta", "Gamma"].map(|title| sp_model::parse_song_text(title, "Words\n"));
        let show = Show::new(songs.map(std::sync::Arc::new).to_vec());
        let state = HomeState { song_keys: ["a", "b", "c"].map(str::to_owned).to_vec(), ..HomeState::default() };
        let gone = GoneSongs::new(&show, &state, &[1]);
        let item = |key: &str| Item::song(key, key);
        let import = |added: Added| Removed::Import(Box::new(added));
        // Imported into a playlist at 1, 2 and 4, and Beta is in it at 0 too, from before.
        let added = || RemovedItems {
            playlist: 0,
            name: "Service".to_owned(),
            items: vec![(1, item("a")), (2, item("b")), (4, item("c"))],
            live_item: None,
            chosen: Some(4),
        };
        let left = |step: &Removed| match step {
            Removed::Import(added) => match added.as_ref() {
                Added::Playlist(items) => (items.items.iter().map(|(at, _)| *at).collect::<Vec<_>>(), items.chosen),
                _ => unreachable!(),
            },
            _ => unreachable!(),
        };
        // To undo: they are in the playlist now, Beta at 0 and 2; before it, Beta was at 0.
        let list = |at: &[usize]| vec![TheirPlaces { name: "Service".to_owned(), at: at.to_vec() }];
        let (mut step, mut places) = (import(Added::Playlist(added())), list(&[0, 2]));
        assert!(step.forget_gone(&gone, &mut places, false));
        assert_eq!((left(&step), places), ((vec![0, 2], Some(2)), list(&[0])));
        // To redo: they aren't; after it, Beta would be at 0 and 2.
        let (mut step, mut places) = (import(Added::Playlist(added())), list(&[0]));
        assert!(step.forget_gone(&gone, &mut places, true));
        assert_eq!((left(&step), places), ((vec![0, 2], Some(2)), list(&[0, 2])));
        // Into a library, and into All Presentations.
        let id = Uuid::new_v4();
        let keys = |keys: &[&str]| keys.iter().map(|key| (*key).to_owned()).collect::<Vec<_>>();
        let whole = |at: &[usize]| {
            let song = |at: &usize| WholeSong { at: *at, was: show.presentations()[*at].clone(), print: String::new() };
            let (name, songs) = ("Youth".to_owned(), keys(&["b", "c"]));
            let into = IntoLibrary { id, name, made: true, songs, gone: Vec::new() };
            Added::Whole(Whole {
                report: id,
                songs: at.iter().map(song).collect(),
                libraries: vec![into],
                lists: Vec::new(),
                replaced: Vec::new(),
                by_hand: None,
                all: None,
            })
        };
        let by_hand = |songs: &[&str]| match whole(&[1]) {
            Added::Whole(whole) => {
                Added::Whole(Whole { by_hand: Some(Box::new(Added::Library { id, songs: keys(songs) })), ..whole })
            }
            _ => unreachable!(),
        };
        for (added, others) in [
            (Added::Library { id, songs: keys(&["a", "b"]) }, true),
            (Added::Library { id, songs: keys(&["b"]) }, false),
            (Added::AllSongs(vec![1, 2]), true),
            (Added::AllSongs(vec![1]), false),
            (whole(&[1, 2]), true),
            (whole(&[1]), false),
            // One by hand, of a song that is gone: others it put into the library are left.
            (by_hand(&["a", "b"]), true),
            (by_hand(&["b"]), false),
        ] {
            let mut step = import(added);
            assert_eq!(step.forget_gone(&gone, &mut list(&[]), true), others, "{step:?}");
            match step {
                Removed::Import(added) => match *added {
                    Added::Library { songs, .. } => assert!(!songs.contains(&"b".to_owned())),
                    Added::AllSongs(songs) => assert!(!songs.contains(&1)),
                    Added::Whole(whole) => {
                        assert!(whole.songs.iter().all(|song| song.at != 1));
                        assert_eq!(whole.libraries[0].songs, ["c"]);
                    }
                    Added::Playlist(_) => unreachable!(),
                },
                _ => unreachable!(),
            }
        }
        // One by hand taken back without Beta, now at 1: Undo, once Redo has put the others back, has neither
        // Beta nor its place.
        let onto = |items: RemovedItems| match whole(&[0, 1, 2]) {
            Added::Whole(whole) => {
                Whole { libraries: Vec::new(), by_hand: Some(Box::new(Added::Playlist(items))), ..whole }
            }
            _ => unreachable!(),
        };
        let mut went = added();
        went.items.remove(1);
        let mut step = import(Added::Whole(Whole { all: Some(Box::new(onto(added()))), ..onto(went) }));
        assert!(step.names(&gone));
        assert!(step.forget_gone(&gone, &mut list(&[1]), true));
        let Removed::Import(step) = step else { unreachable!() };
        let Added::Whole(went) = *step else { unreachable!() };
        let all = went.all.as_deref().expect("all of it");
        assert!(all.songs.iter().all(|song| song.at != 1));
        for whole in [&went, all] {
            let Some(Added::Playlist(items)) = whole.by_hand.as_deref() else { unreachable!() };
            assert_eq!(items.items, [(1, item("a")), (3, item("c"))]);
        }
        let mut library = crate::libraries::Library::new("Christmas".to_owned());
        library.songs = keys(&["b", "c", "away"]);
        let mut step = Removed::Library { at: 0, library };
        assert!(step.forget_gone(&gone, &mut list(&[]), false));
        assert!(matches!(&step, Removed::Library { library, .. } if library.songs == ["c", "away"]));
    }

    /// A songbook removed with its library listed, and an import undone: what is open follows the
    /// list listed, as when a song is deleted. With the whole library gone, All Presentations is
    /// listed and no song of it is opened unasked.
    #[test]
    fn songs_taken_away_with_their_library_open_nothing_elsewhere() {
        let songs = ["Alpha", "Beta", "Gamma"].map(|title| sp_model::parse_song_text(title, "Words\n"));
        let mut show = Show::new(songs.map(std::sync::Arc::new).to_vec());
        let mut library = crate::libraries::Library::new("Songbook".to_owned());
        library.songs = vec!["b".to_owned(), "c".to_owned()];
        let mut state = HomeState {
            song_keys: ["a", "b", "c"].map(str::to_owned).to_vec(),
            library_shown: Some(library.id),
            libraries: vec![library],
            picked_songs: vec![1],
            ..HomeState::default()
        };
        show.apply(sp_engine::Command::Select(1));
        // One of them: the other is opened.
        let opens = state.take_songs_away(&mut show, &[1], |_, state| state.removed_songs.push(1));
        assert_eq!((opens, state.picked_songs.len()), (Some(sp_engine::Command::Select(2)), 0));
        show.apply(sp_engine::Command::Select(2));
        // The rest, and the library with it.
        let opens = state.take_songs_away(&mut show, &[2], |_, state| {
            state.removed_songs.push(2);
            state.libraries.clear();
            state.library_shown = None;
        });
        assert_eq!((opens, show.presentations().get(show.selected()).is_none()), (None, true));
        assert_eq!(crate::studio::listed_songs(&show, &mut state).shown, [0], "the library there is, listed");
    }

    /// A song taken off the screens as it goes (`App::take_off_screens`, then
    /// [`HomeState::take_songs_away`]) is brought back by neither Show Again nor Next.
    #[test]
    fn a_song_gone_from_the_screens_is_not_shown_again() {
        use sp_engine::{Command, Layer, SlideRef};
        let songs =
            ["Alpha", "Beta"].map(|title| sp_model::parse_song_text(title, "[Verse 1]\nWords\n\n[Verse 2]\nMore\n"));
        let mut show = Show::new(songs.map(std::sync::Arc::new).to_vec());
        let mut state = HomeState { song_keys: ["a", "b"].map(str::to_owned).to_vec(), ..HomeState::default() };
        show.apply(Command::Select(1));
        show.apply(Command::GoTo(SlideRef { presentation: 1, slide: 0 }));
        // While it is in the library, Show Again brings it back.
        show.apply(Command::Clear(Layer::Slides));
        show.apply(Command::ShowAgain);
        assert_eq!(show.live().map(|at| at.presentation), Some(1));
        show.apply(Command::Clear(Layer::Slides));
        state.take_songs_away(&mut show, &[1], |_, state| state.removed_songs.push(1));
        for key in [Command::ShowAgain, Command::Next] {
            show.apply(key);
            assert!(show.live().is_none_or(|at| at.presentation != 1), "{:?}", show.live());
        }
    }

    #[test]
    fn each_delete_goes_at_once_and_undo_puts_it_back_where_it_was() {
        let mut state = three_of_each();
        let before = names(&state);
        let library = state.libraries[1].id;
        // The name being typed stays its playlist's through all of it.
        let typed = |at: usize| Some((at, "Thr".to_owned()));
        state.renaming_service = typed(2);
        assert!(state.delete_playlist(1));
        assert_eq!(state.renaming_service, typed(1));
        assert!(state.delete_library(library));
        assert!(state.delete_audio_playlist(1));
        assert!(state.delete_timer(1).is_some());
        assert!(state.delete_message(1).is_some());
        assert!(state.delete_prop(1).is_some());
        assert!(state.delete_macro(1).is_some());
        let gone: Vec<Vec<String>> = before.iter().map(|list| vec![list[0].clone(), list[2].clone()]).collect();
        assert_eq!(names(&state), gone, "the middle one of each went");
        assert_eq!(state.removed.len(), 7, "each kept for Undo");
        let removed = std::mem::take(&mut state.removed);
        // Undo, newest first, puts each back in its place; Redo deletes each again.
        for step in removed.iter().rev() {
            assert!(step.redo(&mut state, true), "{step:?}");
        }
        assert_eq!((names(&state), &state.renaming_service), (before, &typed(2)));
        for step in &removed {
            assert!(step.redo(&mut state, false), "{step:?}");
        }
        assert_eq!((names(&state), &state.renaming_service), (gone, &typed(1)));
        assert!(state.removed.is_empty(), "Undo and Redo keep nothing more");
        // One put back by a command, and the one being named deleted.
        assert!(removed[0].redo_by_command(&mut state, true));
        assert_eq!(state.renaming_service, typed(2));
        assert!(state.delete_playlist(2));
        assert_eq!(state.renaming_service, None);
        assert_eq!(removed[3].said(true), "Put the timer Two back.");
        assert_eq!(removed[0].said(false), "Deleted the playlist Two again.");
    }

    #[test]
    fn a_playlist_or_library_put_back_is_the_one_shown_again() {
        let mut state = three_of_each();
        state.services.current = 2;
        assert!(state.delete_playlist(0));
        assert_eq!(state.services.front().name, "Three", "the one in front stays in front");
        let step = state.removed.pop().expect("kept");
        state.playlist_open = false;
        assert!(step.redo(&mut state, true));
        assert_eq!((state.services.front().name.as_str(), state.playlist_open), ("One", true), "picked");
        // A playlist changed since isn't deleted again by Redo.
        state.services.list[0].items.push(Item::Header { name: "New".to_owned() });
        assert!(!step.redo(&mut state, false));
        assert_eq!(state.services.list.len(), 3);
        assert_eq!(step.changed_since(), "The playlist One has changed since, so that can't be undone.");

        let library = state.libraries[2].id;
        state.library_shown = Some(library);
        assert!(state.delete_library(library));
        assert_eq!(state.library_shown, None, "All Songs is shown in its place");
        let step = state.removed.pop().expect("kept");
        state.playlist_open = true;
        assert!(step.redo(&mut state, true));
        assert_eq!((state.library_shown, state.playlist_open), (Some(library), false), "picked");
    }

    /// Put back by a command, a playlist or library is in its list again and the window stays on
    /// what it lists and has open, wherever that is in the list now.
    #[test]
    fn a_playlist_or_library_put_back_by_a_command_is_not_shown() {
        for (deleted, front, listed) in [(0, "Three", true), (2, "One", true), (1, "Three", false)] {
            let mut state = three_of_each();
            state.services.current = state.services.list.iter().position(|list| list.name == front).expect(front);
            state.services.chosen = Some(0);
            state.playlist_open = listed;
            state.library_shown = Some(state.libraries[0].id);
            let before = state.services.list.iter().map(|list| list.name.clone()).collect::<Vec<_>>();
            assert!(state.delete_playlist(deleted));
            let step = state.removed.pop().expect("kept");
            assert!(step.redo_by_command(&mut state, true));
            let now = state.services.list.iter().map(|list| list.name.clone()).collect::<Vec<_>>();
            assert_eq!(now, before, "back in its place");
            let window = |state: &HomeState| {
                (state.services.front().name.clone(), state.services.chosen, state.playlist_open, state.library_shown)
            };
            let was = (front.to_owned(), Some(0), listed, Some(state.libraries[0].id));
            assert_eq!(window(&state), was, "playlist {deleted}");
            // Redo takes it out again.
            assert!(step.redo_by_command(&mut state, false));
            assert_eq!((state.services.list.len(), window(&state)), (2, was.clone()));

            let library = state.libraries[2].clone();
            assert!(state.delete_library(library.id));
            let step = state.removed.pop().expect("kept");
            assert!(step.redo_by_command(&mut state, true));
            assert_eq!((&state.libraries[2], window(&state)), (&library, was));
        }
        // Deleting the one in front brought another to the front, and that one stays there.
        let mut state = three_of_each();
        state.services.current = 1;
        assert!(state.delete_playlist(1));
        assert_eq!(state.services.front().name, "One");
        let step = state.removed.pop().expect("kept");
        assert!(step.redo_by_command(&mut state, true));
        assert_eq!((state.services.front().name.as_str(), state.services.list.len()), ("One", 3));
    }

    /// Put back by a command while the editor has another open, a prop or stage layout leaves it
    /// there with what was changed in it.
    #[test]
    fn a_prop_or_layout_put_back_by_a_command_leaves_the_one_being_edited_open() {
        let mut state = HomeState::default();
        for name in ["One", "Two", "Three"] {
            state.props.push(crate::props::Prop::new(name.to_owned()));
        }
        assert!(state.delete_prop(0).is_some());
        let step = state.removed.pop().expect("kept");
        state.editing = crate::studio::prop_draft(&state, 1);
        let draft = state.editing.as_mut().expect("Three is open");
        draft.slide.notes = Some("Changed".to_owned());
        let serial = draft.serial;
        assert!(step.redo_by_command(&mut state, true));
        let draft = state.editing.as_ref().expect("still open");
        assert_eq!((draft.serial, draft.slide.notes.as_deref()), (serial, Some("Changed")));
        assert_eq!(state.props[draft.at.slide].name, "Three");

        let mut state = HomeState::default();
        let layout = state.stage_layouts[0].clone();
        let step = Removed::StageLayout { at: 0, layout };
        state.stage_layouts.remove(0);
        state.editing = crate::stage_editor::draft(&state, 0);
        let (open, serial) = (state.stage_layouts[0].id, state.editing.as_ref().expect("open").serial);
        assert!(step.redo_by_command(&mut state, true));
        let draft = state.editing.as_ref().expect("still open");
        assert_eq!((draft.serial, state.stage_layouts[draft.at.slide].id), (serial, open));
        assert_eq!(state.stage_edit.0, draft.at.slide);
    }

    #[test]
    fn the_last_playlist_or_audio_playlist_stays_and_nothing_is_kept() {
        let mut state = HomeState::default();
        assert!(!state.delete_playlist(0));
        assert!(!state.delete_audio_playlist(0));
        assert!(state.delete_timer(0).is_none());
        assert!(state.removed.is_empty());
    }

    #[test]
    fn pictures_taken_out_of_a_media_playlist_come_back_where_they_were() {
        let mut state = HomeState::default();
        let mut playlist = crate::media::Playlist::new("Loop".to_owned());
        playlist.files = ["a.png", "b.png", "c.png", "d.png"].iter().map(std::path::PathBuf::from).collect();
        let id = playlist.id;
        state.media_playlists = vec![playlist];
        let gone = Removed::MediaPlaylistFiles {
            playlist: id,
            name: "Loop".to_owned(),
            files: vec![(1, "b.png".into()), (3, "d.png".into())],
        };
        state.media_playlists[0].files.retain(|file| file != "b.png" && file != "d.png");
        let files = |state: &HomeState| state.media_playlists[0].files.clone();
        assert!(gone.redo(&mut state, true));
        assert_eq!(files(&state), ["a.png", "b.png", "c.png", "d.png"].map(std::path::PathBuf::from));
        assert!(gone.redo(&mut state, false));
        assert_eq!(files(&state), ["a.png", "c.png"].map(std::path::PathBuf::from));
        assert_eq!(gone.said(true), "Put 2 items back in Loop.");
        // Gone since: nothing to put back into.
        state.media_playlists.clear();
        assert!(!gone.redo(&mut state, true));
    }

    /// An item taken out of a media playlist and then deleted from the bin isn't put back by Undo, and the
    /// playlist's others still go where they were, forth and back.
    #[test]
    fn undo_puts_no_file_deleted_from_the_bin_back_in_a_media_playlist() {
        let paths = |names: &[&str]| names.iter().map(std::path::PathBuf::from).collect::<Vec<_>>();
        let mut playlist = crate::media::Playlist::new("Loop".to_owned());
        playlist.files = paths(&["a.png", "c.png"]);
        let id = playlist.id;
        let mut state = HomeState { media_playlists: vec![playlist], ..HomeState::default() };
        let taken = |files: &[(usize, &str)]| Removed::MediaPlaylistFiles {
            playlist: id,
            name: "Loop".to_owned(),
            files: files.iter().map(|(at, file)| (*at, file.into())).collect(),
        };
        // Of a, b, c, d and e, first d was taken out, then b and e; now a is deleted, and then b.
        let mut steps = [taken(&[(3, "d.png")]), taken(&[(1, "b.png"), (3, "e.png")])];
        for file in ["a.png", "b.png"].map(std::path::Path::new) {
            let mut places = crate::media::leave_playlists(&mut state.media_playlists, file);
            for step in steps.iter_mut().rev() {
                assert!(step.forget_media(file, &mut places, false), "it has others");
            }
        }
        for (step, now) in steps.iter().rev().zip([&["c.png", "e.png"][..], &["c.png", "d.png", "e.png"]]) {
            assert!(step.redo(&mut state, true));
            assert_eq!(state.media_playlists[0].files, paths(now));
        }
        // To be done again now, d first: c is deleted, and each still finds its own.
        let file = std::path::Path::new("c.png");
        let mut places = crate::media::leave_playlists(&mut state.media_playlists, file);
        for step in &mut steps {
            assert!(step.forget_media(file, &mut places, true));
        }
        for (step, now) in steps.iter().zip([&["e.png"][..], &[]]) {
            assert!(step.redo(&mut state, false));
            assert_eq!(state.media_playlists[0].files, paths(now));
        }
        // Nothing is left of a step that held only the file deleted.
        assert!(!steps[0].forget_media(std::path::Path::new("d.png"), &mut HashMap::new(), false));
    }

    /// A video is placed by its path, so a step that can bring its object back says that it shows it.
    #[test]
    fn a_step_that_can_bring_a_video_back_says_so() {
        use sp_model::{Object, Slide};
        let video = crate::test_folder::folder().join("Clip.mp4");
        let object = Object::image(video.to_string_lossy().into_owned(), "Clip".to_owned(), 16, 9);
        let (with, without) = (Slide::new(vec![object.clone()]), Slide::new(Vec::new()));
        let bare = crate::stage::new_layout("Band".to_owned());
        let mut layout = bare.clone();
        layout.objects.push(object);
        let id = Uuid::new_v4();
        let version = ThemeVersion { id, name: "Easter".to_owned(), templates: vec![bare.clone(), layout.clone()] };
        let prop = crate::props::Prop { slide: with.clone(), ..crate::props::Prop::new("Logo".to_owned()) };
        let changed = |was: &Slide, now: &Slide| Removed::Objects {
            name: "Logo".to_owned(),
            of: Box::new(ObjectsOf::Prop { prop: id, was: Box::new(was.clone()), now: Box::new(now.clone()) }),
        };
        let template = |template: &ThemeTemplate, version: Option<(usize, ThemeVersion)>| Removed::Template {
            theme: id,
            set: None,
            at: 0,
            template: template.clone(),
            version,
        };
        for step in [
            Removed::Prop { at: 0, prop },
            changed(&with, &without),
            changed(&without, &with),
            Removed::StageLayout { at: 0, layout: layout.clone() },
            template(&layout, None),
            template(&bare, Some((0, version.clone()))),
            Removed::Version { theme: id, at: 0, version },
        ] {
            assert!(step.shows_file(&video), "{step:?}");
            assert!(!step.shows_file(&video.with_file_name("Other.mp4")), "{step:?}");
        }
        assert!(!changed(&without, &without).shows_file(&video) && !template(&bare, None).shows_file(&video));
    }

    #[test]
    fn a_message_or_prop_deleted_comes_off_the_screens_and_stays_off_when_put_back() {
        let mut state = three_of_each();
        let now = std::time::Instant::now();
        state.message_live = Some((state.messages[0].clone(), now));
        state.props_live = vec![(state.props[0].clone(), now)];
        state.delete_message(0);
        state.delete_prop(0);
        assert!(state.message_live.is_none() && state.props_live.is_empty());
        for step in std::mem::take(&mut state.removed).iter().rev() {
            step.redo(&mut state, true);
        }
        assert_eq!(state.messages[0].name, "One");
        assert!(state.message_live.is_none() && state.props_live.is_empty(), "back in the list, not on screen");
    }

    /// `prop link` changes a prop as one step: Undo puts back what it followed and Redo the
    /// change, and a prop on screen shows each at once, keeping its time there; a page may undo
    /// it (unlike a picture chosen, which names a file); the editor open on it shows it.
    #[test]
    fn a_props_live_value_links_are_undone_on_screen_too() {
        let mut state = three_of_each();
        let since = std::time::Instant::now() - std::time::Duration::from_secs(5);
        state.props_live = vec![(state.props[1].clone(), since)];
        state.editing = crate::studio::prop_draft(&state, 1);
        let was = state.props[1].slide.clone();
        let mut now = was.clone();
        let link = crate::slide_cli::Link::parse("fields", &[], "usage").expect("fields");
        link.put_on(&mut now.objects[0]).expect("a text box takes fields");
        state.redesign_prop(1, now.clone(), true);
        let (id, name) = (state.props[1].id, state.props[1].name.clone());
        let step = Removed::PropLinks { prop: id, name, was: Box::new(was.clone()), now: Box::new(now.clone()) };
        let live = |state: &HomeState| state.props_live[0].0.slide.clone();
        assert_eq!((live(&state), state.props_live[0].1), (now.clone(), since), "on screen at once, its time kept");
        assert_eq!(state.editing.as_ref().map(|draft| draft.slide.clone()), Some(now.clone()));
        assert!(step.redo(&mut state, true));
        assert_eq!((state.props[1].slide.clone(), live(&state)), (was.clone(), was.clone()));
        assert_eq!(state.editing.as_ref().map(|draft| draft.slide.clone()), Some(was.clone()));
        assert_eq!(step.said(true), "Put back the live values the prop Two followed before.");
        assert!(step.redo(&mut state, false));
        assert_eq!(live(&state), now);
        assert_eq!(step.said(false), "Gave the prop Two its live values again.");
        assert_eq!(step.label(), "a live value change to the prop Two");
        assert!(step.at_computer().is_none(), "a page that may link may undo it");
        // The window's own changes reach the screens once the prop is shown again.
        let other = sp_model::Slide::new(Vec::new());
        state.redesign_prop(1, other.clone(), false);
        assert_eq!((state.props[1].slide.clone(), live(&state)), (other, now));
    }

    /// A song in the playlist twice (Alpha, Beta, Alpha), on screen from its second copy, with a
    /// theme version on for it: the first copy taken out, put back by Undo, taken out again by
    /// Redo, and the items moved about, the second stays the one on screen and the one the version
    /// is on for. The copy on screen taken out itself is on screen from no item; the other copy is
    /// then taken for it, as for a song put on screen from the library.
    #[test]
    fn the_copy_of_a_song_on_screen_stays_itself_as_the_other_is_taken_out_put_back_or_moved() {
        use crate::running::{self, Do, End, Here, Situation, Stop};
        use crate::versions::Showing;
        let mut state = HomeState::default();
        for (key, title) in [("a", "Alpha"), ("b", "Beta"), ("a", "Alpha")] {
            state.services.add(Item::song(key, title));
        }
        (state.services.chosen, state.live_item) = (Some(1), Some(2));
        let alphas = |state: &HomeState| -> Vec<usize> {
            let items = &state.services.front().items;
            (0..items.len()).filter(|at| matches!(&items[*at], Item::Song { key, .. } if key == "a")).collect()
        };
        let on_screen = |state: &HomeState| state.item_on_screen(&alphas(state));
        let version = Uuid::from_u128(4);
        let here = Showing { song: 0, item: Some(2) };
        state.version_switch.use_version(Some(version), false, Some(here));
        state.version_switch.slide_on(here, None);
        // The first copy taken out: the second is at 1 now, and still on screen in the version.
        state.take_out_items(0, &[0]);
        assert_eq!((on_screen(&state), state.services.chosen), (Some(1), Some(0)));
        assert!(state.version_switch.lights(1, version));
        // Undo puts it back where it was; Redo takes it out again.
        let step = state.removed.pop().expect("kept for Undo");
        assert!(step.redo(&mut state, true));
        assert_eq!((alphas(&state), on_screen(&state)), (vec![0, 2], Some(2)));
        assert!(state.version_switch.lights(2, version));
        assert!(step.redo(&mut state, false));
        assert_eq!(on_screen(&state), Some(1));
        // Moved: Alpha (on screen) up above Beta, and back down with Move Down.
        assert!(state.move_items_with(|services| services.move_item(1, 0)));
        assert_eq!((on_screen(&state), state.version_switch.lights(0, version)), (Some(0), true));
        assert!(state.move_items_with(|services| services.nudge(0, false)));
        assert_eq!((on_screen(&state), state.version_switch.lights(1, version)), (Some(1), true));
        // Another copy put in above it, after Beta (the open item), as Add to Playlist does: the
        // new one is open, and the one on screen is still itself, a place further down.
        state.services.chosen = Some(0);
        crate::studio::add_items(&mut state, 0, vec![Item::song("a", "Alpha")]);
        assert_eq!((alphas(&state), state.services.chosen), (vec![1, 2], Some(1)));
        assert_eq!(on_screen(&state), Some(2));
        assert!(state.version_switch.lights(2, version));
        assert_eq!(state.notices.take_newest().as_deref(), Some("Added Alpha to Service again."));
        // The copy on screen taken out: on screen from no item now, and the open one (the other
        // copy) is taken for it.
        state.take_out_items(0, &[2]);
        assert_eq!((state.live_item, on_screen(&state)), (None, Some(1)));

        // The second Alpha is the sixth and last item, and is both open and on screen.
        state.services.list[0].items = vec![
            Item::song("b", "Beta"),
            Item::song("a", "Alpha"),
            Item::song("c", "Gamma"),
            Item::song("d", "Delta"),
            Item::song("e", "Epsilon"),
            Item::song("a", "Alpha"),
        ];
        (state.services.chosen, state.live_item) = (Some(5), Some(5));
        state.take_out_items(0, &[5]);
        assert_eq!((on_screen(&state), state.services.chosen), (Some(1), None));
        let step = state.removed.pop().expect("kept for Undo");
        assert!(step.redo(&mut state, true));
        assert_eq!((state.live_item, state.services.chosen), (Some(5), Some(5)));
        let stops = [1, 0, 2, 3, 4, 0].map(|at| Stop::Song { at, slides: true });
        let next = |state: &HomeState| {
            running::step(
                &Situation {
                    stops: &stops,
                    titles: &[],
                    open: state.services.chosen,
                    here: Here::Item(on_screen(state).unwrap()),
                    at_end: true,
                    at_start: false,
                    continuous: true,
                    picked: None,
                    showing: true,
                    words_cleared: false,
                },
                true,
            )
        };
        assert_eq!(next(&state), Do::Stay(End::Playlist { last: true }));
        assert!(step.redo(&mut state, false));
        assert_eq!((state.live_item, state.services.chosen), (None, None));

        // A click on a slide in the first Alpha makes it open and live before Undo.
        (state.live_item, state.services.chosen) = (Some(1), Some(1));
        assert!(step.redo(&mut state, true));
        assert_eq!(alphas(&state), [1, 5]);
        assert_eq!((state.live_item, state.services.chosen, on_screen(&state)), (Some(1), Some(1), Some(1)));
        assert_eq!(next(&state), Do::Start { item: 2, last: false });
    }
}
