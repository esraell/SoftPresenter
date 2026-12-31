//! What a song pack brings, against what this computer has, looked at before any of it comes in.
//!
//! The thread that opens the pack looks ([`Here::look`]), at the library as it was when the
//! opening was asked for ([`App::pack_here`]). When songs came in since, it is looked at again
//! before the pack's window opens and before it comes in ([`App::answer_packs`]). The contents
//! count, not the ids alone. A song is new here, the same (an export names each picture anew, so
//! pictures and videos are compared by what is in them), or different, and then what comes of it is
//! chosen song by song: both are kept unless it is said otherwise, the one from home as "Amazing
//! Grace (from home)". So for a theme and a media playlist that is different here: the one here
//! stays, and the one from home comes in beside it, for what the pack brings. What the pack needs
//! and this computer hasn't got is named ([`Look::told`]).
//!
//! When it can't be told whether two are the same, they are different: a song taken for the same
//! would show the wrong words, and one kept twice shows nothing wrong.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;

use sp_model::{Announced, MediaItem, Object, ObjectKind, Presentation, ShowAction, Slide, Theme, Uuid};

use crate::bible::Shelved;
use crate::home::pack_sheet::Bringing;
use crate::i18n::{quoted, t, tf, tn};
use crate::outside::Waiting;
use crate::pack::{self, Contents, MEDIA_PREFIX, Opened, Same, shown};
use crate::pack_keep::Step;
use crate::service::Item;
use crate::{App, media};

/// How many names a sentence gives before it counts the rest.
const NAMED: usize = 3;

/// How many slides of a song, and how much of the words of each, are put side by side.
pub(crate) const SLIDES_BESIDE: usize = 300;
const WORDS_BESIDE: usize = 400;

/// What a slide or a playlist asks of the computer it is on, by its id, that a pack doesn't hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Thing {
    Message,
    Prop,
    Timer,
    Macro,
    /// A theme's version a playlist item is shown in.
    Look,
}

impl Thing {
    /// The thing in a sentence: "the message Welcome".
    pub(crate) fn said(self, name: &str) -> String {
        let name = [("name", name)];
        match self {
            Thing::Message => tf("pack.thing.message", "the message {name}", &name),
            Thing::Prop => tf("pack.thing.prop", "the prop {name}", &name),
            Thing::Timer => tf("pack.thing.timer", "the timer {name}", &name),
            Thing::Macro => tf("pack.thing.macro", "the macro {name}", &name),
            Thing::Look => tf("pack.thing.look", "the theme version {name}", &name),
        }
    }

    /// The same, for one whose name isn't known.
    fn unnamed(self) -> &'static str {
        match self {
            Thing::Message => t("pack.thing.a_message", "a message"),
            Thing::Prop => t("pack.thing.a_prop", "a prop"),
            Thing::Timer => t("pack.thing.a_timer", "a timer"),
            Thing::Macro => t("pack.thing.a_macro", "a macro"),
            Thing::Look => t("pack.thing.a_look", "a theme version"),
        }
    }
}

/// The messages, props, timers, macros and theme versions these songs and items ask for, once each.
pub(crate) fn things_of(songs: &[Presentation], items: &[Item]) -> Vec<(Thing, Uuid)> {
    let mut all = Vec::new();
    for (_, slide) in songs.iter().flat_map(Presentation::slides) {
        all.extend(slide.macros.iter().map(|id| (Thing::Macro, *id)));
        all.extend(slide.actions.iter().filter_map(|action| match action {
            ShowAction::Message { id, .. } => Some((Thing::Message, *id)),
            ShowAction::Prop { id, .. } => Some((Thing::Prop, *id)),
            ShowAction::Timer { id, .. } => Some((Thing::Timer, *id)),
            ShowAction::Version { id: Some(id), .. } => Some((Thing::Look, *id)),
            _ => None,
        }));
    }
    all.extend(items.iter().filter_map(|item| Some((Thing::Look, item.show_with()?.version))));
    let mut seen = HashSet::new();
    all.retain(|thing| seen.insert(*thing));
    all
}

/// The Bibles these items show passages from, by their short names, once each.
pub(crate) fn bibles_of(items: &[Item]) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for item in items {
        let Item::Passage(passage) = item else { continue };
        for row in &passage.rows {
            if !all.contains(&row.bible) {
                all.push(row.bible.clone());
            }
        }
    }
    all
}

/// What the Bible `id` is called in full: as on this computer, or in the list of those to download. (One
/// a church added by itself, and that isn't here, has only its short name.)
fn bible_name(id: &str, here: &[Shelved]) -> String {
    let here = here.iter().find(|bible| bible.id.eq_ignore_ascii_case(id)).map(|bible| bible.name.clone());
    here.or_else(|| crate::bible_store::offered(id).map(|bible| bible.name.to_owned()))
        .unwrap_or_else(|| id.to_uppercase())
}

/// What these fonts and Bibles are called, without those that come with SoftPresenter: any computer
/// it is on has them.
fn not_shipped(fonts: &[String], bibles: &[String], here: &[Shelved]) -> Vec<String> {
    let fonts = fonts.iter().filter(|font| *font != sp_model::DEFAULT_FONT_FAMILY);
    let shipped = |id: &str| here.iter().any(|bible| bible.shipped && bible.id.eq_ignore_ascii_case(id));
    let bibles = bibles.iter().filter(|id| !shipped(id)).map(|id| bible_name(id, here));
    fonts
        .map(|font| tf("pack.thing.font", "the font {name}", &[("name", font)]))
        .chain(bibles.map(|name| tf("pack.thing.bible", "the Bible {name}", &[("name", &name)])))
        .collect()
}

/// The fonts a song is drawn with, under its own theme; without one, those its words are given
/// by themselves, as the main theme is the computer's.
pub(crate) fn fonts_of(song: &Presentation, theme: Option<&Theme>) -> Vec<String> {
    if let Some(theme) = theme {
        return sp_model::fonts_used(song, theme);
    }
    let mut all: Vec<String> = Vec::new();
    for object in song.slides().flat_map(|(_, slide)| &slide.objects) {
        let own = object.text_style().and_then(|style| style.font_family.as_ref());
        let words = object.spans().iter().filter_map(|span| span.style.font_family.as_ref());
        for family in own.into_iter().chain(words) {
            if !all.contains(family) {
                all.push(family.clone());
            }
        }
    }
    all
}

/// Names in a sentence: the first few, and how many more.
pub(crate) fn listed(names: &[String]) -> String {
    let first = names.iter().take(NAMED).cloned().collect::<Vec<_>>().join(", ");
    match names.len().saturating_sub(NAMED) {
        0 => first,
        more => {
            tf("pack.names.more", "{names} and {n} more", &[("names", &first), ("n", &crate::i18n::count(more as u64))])
        }
    }
}

/// Songs' titles in a sentence, each in the language's quotation marks: a title may have commas of its
/// own ("Holy, Holy, Holy").
pub(crate) fn titles(names: &[String]) -> String {
    listed(&in_quotes(names))
}

pub(crate) fn in_quotes(names: &[String]) -> Vec<String> {
    names.iter().map(|name| quoted(name)).collect()
}

/// What this computer has, for a pack to be compared with.
#[derive(Default)]
pub(crate) struct Here {
    pub(crate) songs: Vec<Arc<Presentation>>,
    /// The songs known by something else than their ids, as a "go to song" action names them.
    pub(crate) keys: HashMap<String, Uuid>,
    /// The library's songs whose files can't be read: they stay as they are.
    pub(crate) unreadable: Vec<Uuid>,
    pub(crate) themes: Vec<Theme>,
    pub(crate) media: Vec<MediaItem>,
    /// The library's own folder, where a pack's pictures and videos are put.
    pub(crate) folder: PathBuf,
    pub(crate) lists: Vec<media::Playlist>,
    pub(crate) fonts: Arc<Vec<String>>,
    pub(crate) bibles: Vec<String>,
    /// The messages, props, timers and macros.
    pub(crate) things: HashSet<Uuid>,
    /// How many imports had come in by then (`App::library_stands`).
    pub(crate) stood: u64,
}

/// What a pack's song is to this computer.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Found {
    New,
    /// The song of this id here is the same.
    Same(Uuid),
    Differs(Differs),
    /// It is here, and its file can't be read: it stays as it is.
    Unreadable,
    /// Named in the pack's list, and not compared yet: the pack is still being opened.
    NotYet,
}

/// A song that is here, but isn't the same.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Differs {
    /// The one here.
    pub(crate) with: Uuid,
    /// Only the title is the same: it was typed on both computers.
    pub(crate) by_title: bool,
    /// What the one from home is called, kept beside it.
    pub(crate) kept_as: String,
}

/// The words of one slide of a song from home and of the one here, side by side. (`None`: that
/// one has no such slide.)
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SlideBeside {
    pub(crate) home: Option<String>,
    pub(crate) here: Option<String>,
    pub(crate) same: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SongLook {
    pub(crate) id: Uuid,
    pub(crate) title: String,
    pub(crate) found: Found,
}

/// A theme or a media playlist that is different here: the one from home comes in beside it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Beside {
    id: Uuid,
    pub(crate) name: String,
    /// Its id here, and its name. (It may be here from the last time the pack came.)
    here: Uuid,
    kept_as: String,
}

/// What a pack brings, against what this computer has.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Look {
    pub(crate) file: String,
    pub(crate) playlist: Option<String>,
    pub(crate) songs: Vec<SongLook>,
    /// The slides of each song that is different here, beside the ones here, by the pack's song.
    pub(crate) beside: HashMap<Uuid, Vec<SlideBeside>>,
    pub(crate) themes: Vec<Beside>,
    /// The themes here that differ from home's and stay as they are: every song in them is the same.
    pub(crate) themes_left: Vec<String>,
    pub(crate) lists: Vec<Beside>,
    /// How many pictures and videos the file holds, those that were damaged not counted.
    pub(crate) pictures: usize,
    pub(crate) video_files: usize,
    /// The videos here that play otherwise at home: they stay as they are.
    pub(crate) videos: Vec<String>,
    /// Fonts, Bibles and other things it needs that aren't on this computer.
    pub(crate) fonts: Vec<String>,
    pub(crate) bibles: Vec<String>,
    pub(crate) missing: Vec<String>,
    /// Some of it is shown with the main theme, which is this computer's.
    pub(crate) main_theme: bool,
    /// The sites its slides open.
    pub(crate) sites: Vec<String>,
    /// The songs (and the playlist) that show AirPlay at home: it isn't brought.
    pub(crate) airplay: Vec<String>,
    /// How many slides clear the screens or switch the Audience screens by themselves.
    pub(crate) acts: usize,
    /// What of it couldn't be read, or isn't known.
    pub(crate) damaged: Vec<String>,
    /// How many imports had come in to the library it was compared with ([`Here::stood`]).
    pub(crate) stood: u64,
}

/// Who says what comes of a pack's songs that are here already.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// The person at the window, asked once it is known. With nobody there, as `Different`.
    Window,
    /// The same for every one of them, whatever is in them.
    All(Same),
    /// The same ones aren't added again, and both are kept of the others.
    Different,
    /// Nothing comes in: how it stands to what is here is all that is asked.
    Look,
}

/// What is to come of a pack's songs that are here already.
pub(crate) enum How {
    /// The same for every one of them, whatever is in them: a command's own words.
    All(Same),
    /// Song by song, as it was chosen.
    Each(Choices),
}

/// What was chosen for a pack: for its songs, and for its themes and media playlists that are
/// different here.
#[derive(Default)]
pub(crate) struct Choices {
    songs: HashMap<Uuid, Choice>,
    /// The new songs that don't come in.
    left_out: HashSet<Uuid>,
    themes: HashMap<Uuid, (Uuid, String)>,
    lists: HashMap<Uuid, (Uuid, String)>,
}

struct Choice {
    same: Same,
    with: Uuid,
    kept_as: Option<String>,
}

impl How {
    fn each(&self) -> Option<&Choices> {
        match self {
            How::All(_) => None,
            How::Each(choices) => Some(choices),
        }
    }

    /// What is to come of the pack's song `id`, when it is here. (One that has come here since it
    /// was looked for is left as it is.)
    pub(crate) fn of(&self, id: Uuid) -> Same {
        match self {
            How::All(same) => *same,
            How::Each(choices) => choices.songs.get(&id).map_or(Same::Skip, |choice| choice.same),
        }
    }

    /// Whether the pack's song `id`, which isn't here, was left out.
    pub(crate) fn leaves_out(&self, id: Uuid) -> bool {
        self.each().is_some_and(|choices| choices.left_out.contains(&id))
    }

    /// The song here that the pack's song `id` is compared with.
    pub(crate) fn with(&self, id: Uuid) -> Uuid {
        self.each().and_then(|choices| choices.songs.get(&id)).map_or(id, |choice| choice.with)
    }

    /// What the pack's song is called when both are kept, if that isn't its own title.
    pub(crate) fn kept_as(&self, id: Uuid) -> Option<&str> {
        self.each()?.songs.get(&id)?.kept_as.as_deref()
    }

    /// The id a theme of the pack has here, and its name when it isn't its own.
    pub(crate) fn theme(&self, id: Uuid) -> (Uuid, Option<&str>) {
        let beside = self.each().and_then(|choices| choices.themes.get(&id));
        beside.map_or((id, None), |(here, name)| (*here, Some(name)))
    }

    /// The same for a media playlist of the pack.
    pub(crate) fn list(&self, id: Uuid) -> (Uuid, Option<&str>) {
        let beside = self.each().and_then(|choices| choices.lists.get(&id));
        beside.map_or((id, None), |(here, name)| (*here, Some(name)))
    }
}

impl Look {
    /// What a pack's own list says it brings, before it is opened and compared.
    pub(crate) fn listed(contents: Contents) -> Look {
        let songs = contents.songs.into_iter();
        Look {
            file: shown(&contents.name),
            playlist: contents.playlist,
            songs: songs.map(|(id, title)| SongLook { id, title, found: Found::NotYet }).collect(),
            pictures: contents.pictures,
            video_files: contents.videos,
            ..Look::default()
        }
    }

    /// What comes of the songs: `picked` for those that are different, and both kept for one it
    /// doesn't name. A new one stays out if [`Same::Skip`] was picked for it.
    pub(crate) fn choices(&self, picked: &HashMap<Uuid, Same>) -> Choices {
        let songs = self.songs.iter().filter_map(|song| {
            let choice = match &song.found {
                Found::New | Found::NotYet | Found::Unreadable => return None,
                Found::Same(with) => Choice { same: Same::Skip, with: *with, kept_as: None },
                Found::Differs(differs) => Choice {
                    same: picked.get(&song.id).copied().unwrap_or(Same::KeepBoth),
                    with: differs.with,
                    kept_as: Some(differs.kept_as.clone()),
                },
            };
            Some((song.id, choice))
        });
        let beside = |all: &[Beside]| all.iter().map(|one| (one.id, (one.here, one.kept_as.clone()))).collect();
        let out = |song: &&SongLook| song.found == Found::New && picked.get(&song.id) == Some(&Same::Skip);
        Choices {
            songs: songs.collect(),
            left_out: self.songs.iter().filter(out).map(|song| song.id).collect(),
            themes: beside(&self.themes),
            lists: beside(&self.lists),
        }
    }

    /// The titles of the songs that are different here; with `by_title`, of those that only have
    /// the title of one here.
    pub(crate) fn different(&self, by_title: bool) -> Vec<String> {
        let differs = |song: &&SongLook| matches!(&song.found, Found::Differs(it) if it.by_title == by_title);
        self.songs.iter().filter(differs).map(|song| song.title.clone()).collect()
    }

    /// What there is to know before it comes in, a sentence for each thing.
    pub(crate) fn told(&self) -> Vec<String> {
        let mut said = self.songs_told();
        said.extend(self.files_told());
        said.extend(self.rest_told());
        said
    }

    /// How many songs, pictures and videos are in the file: "3 songs, 1 picture, 1 video".
    pub(crate) fn counted(&self) -> String {
        let songs = self.songs.len() as u64;
        let mut parts = vec![tn("notices.pack.songs", songs, "{n} song", "{n} songs", &[])];
        parts.extend(self.files_counted());
        parts.join(", ")
    }

    /// How the songs stand to the ones here, in one short line, when it is more than that they are new.
    pub(crate) fn stands_told(&self) -> Option<String> {
        let count = |of: fn(&Found) -> bool| self.songs.iter().filter(|song| of(&song.found)).count();
        let differ = count(|found| matches!(found, Found::Differs(_))) as u64;
        if differ > 0 {
            return Some(tn(
                "pack.in.both_kept",
                differ,
                "{n} is different here: both are kept.",
                "{n} are different here: both are kept.",
                &[],
            ));
        }
        let same = count(|found| matches!(found, Found::Same(_)));
        (same > 0 && same == self.songs.len()).then(|| self.same_told(same as u64))
    }

    fn same_told(&self, same: u64) -> String {
        tn("pack.look.same", same, "{n} is the same here.", "{n} are the same here.", &[])
    }

    /// What makes the service look wrong here, in one line: what of the pack is damaged, else the
    /// fonts, Bibles and other things that aren't on this computer.
    pub(crate) fn wrong_told(&self) -> Option<String> {
        if !self.damaged.is_empty() {
            return Some(self.damaged_told());
        }
        let font = |name: &String| tf("pack.thing.font", "the font {name}", &[("name", name)]);
        let bible = |name: &String| tf("pack.thing.bible", "the Bible {name}", &[("name", name)]);
        let lacking = self.fonts.iter().map(font).chain(self.bibles.iter().map(bible));
        let lacking: Vec<String> = lacking.chain(self.missing.iter().cloned()).collect();
        let words = [("names", &*listed(&lacking))];
        (!lacking.is_empty()).then(|| tf("pack.look.missing", "Not on this computer: {names}.", &words))
    }

    pub(crate) fn damaged_told(&self) -> String {
        tf("pack.look.damaged", "Left out: {names}.", &[("names", &listed(&self.damaged))])
    }

    /// What there is to know that a list of its songs, each with how it stands, doesn't say.
    pub(crate) fn told_beside_the_list(&self) -> Vec<String> {
        self.unreadable_told().into_iter().chain(self.rest_told()).collect()
    }

    /// How many pictures and videos are in the file.
    fn files_told(&self) -> Option<String> {
        let parts = self.files_counted();
        (!parts.is_empty()).then(|| tf("pack.take.holds_songs", "In the file: {list}.", &[("list", &parts.join(", "))]))
    }

    fn files_counted(&self) -> Vec<String> {
        let mut parts = Vec::new();
        if self.pictures > 0 {
            parts.push(tn("notices.pack.pictures", self.pictures as u64, "{n} picture", "{n} pictures", &[]));
        }
        if self.video_files > 0 {
            parts.push(tn("notices.pack.videos_plain", self.video_files as u64, "{n} video", "{n} videos", &[]));
        }
        parts
    }

    /// How its songs stand to the ones here.
    pub(crate) fn songs_told(&self) -> Vec<String> {
        let mut said = Vec::new();
        let count = |of: fn(&Found) -> bool| self.songs.iter().filter(|song| of(&song.found)).count() as u64;
        let new: Vec<String> =
            self.songs.iter().filter(|song| song.found == Found::New).map(|song| song.title.clone()).collect();
        if !new.is_empty() {
            said.push(tn(
                "pack.look.new",
                new.len() as u64,
                "{n} song is new: {names}.",
                "{n} songs are new: {names}.",
                &[("names", &titles(&new))],
            ));
        }
        let same = count(|found| matches!(found, Found::Same(_)));
        if same > 0 {
            said.push(self.same_told(same));
        }
        let differ = self.different(false);
        if !differ.is_empty() {
            said.push(tn(
                "pack.look.different",
                differ.len() as u64,
                "{n} is different here: {names}.",
                "{n} are different here: {names}.",
                &[("names", &titles(&differ))],
            ));
        }
        let titled = self.different(true);
        if !titled.is_empty() {
            said.push(tn(
                "pack.look.title",
                titled.len() as u64,
                "{n} has the title of another song here: {names}.",
                "{n} have the titles of other songs here: {names}.",
                &[("names", &titles(&titled))],
            ));
        }
        said.extend(self.unreadable_told());
        said
    }

    /// The songs here whose files can't be read.
    fn unreadable_told(&self) -> Option<String> {
        let stay: Vec<String> =
            (self.songs.iter()).filter(|song| song.found == Found::Unreadable).map(|song| song.title.clone()).collect();
        (!stay.is_empty()).then(|| {
            tf(
                "pack.look.unreadable",
                "Stays as it is here, as its file can't be read: {names}.",
                &[("names", &titles(&stay))],
            )
        })
    }

    /// What else there is to know: what is different here, what is missing here, and what the
    /// slides do by themselves.
    pub(crate) fn rest_told(&self) -> Vec<String> {
        let mut said = Vec::new();
        let names = |all: &[Beside]| listed(&all.iter().map(|one| one.name.clone()).collect::<Vec<_>>());
        if !self.themes.is_empty() {
            said.push(tn(
                "pack.look.themes",
                self.themes.len() as u64,
                "The theme {names} is different here. Songs that come in use the one from home; yours stays as it is.",
                "The themes {names} are different here. Songs that come in use the ones from home; yours stay as they are.",
                &[("names", &names(&self.themes))],
            ));
        }
        if !self.themes_left.is_empty() {
            said.push(tn(
                "pack.look.themes_left",
                self.themes_left.len() as u64,
                "The theme {names} is different at home. Its songs are the same here, so it is left as it is here.",
                "The themes {names} are different at home. Their songs are the same here, so they are left as they are here.",
                &[("names", &listed(&self.themes_left))],
            ));
        }
        if !self.lists.is_empty() {
            said.push(tn(
                "pack.look.lists",
                self.lists.len() as u64,
                "The media playlist {names} is different here. The one from home comes in beside it.",
                "The media playlists {names} are different here. The ones from home come in beside them.",
                &[("names", &names(&self.lists))],
            ));
        }
        said.extend(self.videos_told());
        said.extend(self.lacking_told());
        if !self.missing.is_empty() {
            said.push(tf("pack.look.missing", "Not on this computer: {names}.", &[("names", &listed(&self.missing))]));
        }
        if self.main_theme {
            said.push(
                t(
                    "pack.look.main_theme",
                    "The main theme stays this computer's: Bible passages, and songs with no theme of their own, are shown in it.",
                )
                .to_owned(),
            );
        }
        if !self.sites.is_empty() {
            said.push(tf(
                "pack.look.sites",
                "Its slides open web pages from {names}.",
                &[("names", &listed(&self.sites))],
            ));
        }
        said.extend(self.airplay_told());
        if self.acts > 0 {
            said.push(tn(
                "pack.look.acts",
                self.acts as u64,
                "{n} slide clears the screens or switches the Audience screens by itself.",
                "{n} slides clear the screens or switch the Audience screens by themselves.",
                &[],
            ));
        }
        if !self.damaged.is_empty() {
            said.push(self.damaged_told());
        }
        said
    }

    /// What shows AirPlay at home, and doesn't here until it is added.
    fn airplay_told(&self) -> Option<String> {
        (!self.airplay.is_empty()).then(|| {
            tf(
                "pack.look.airplay",
                "AirPlay was left out of {names}: it shows whatever device mirrors to a computer. Add it again here.",
                &[("names", &titles(&self.airplay))],
            )
        })
    }

    /// The videos here that play otherwise at home.
    fn videos_told(&self) -> Option<String> {
        (!self.videos.is_empty()).then(|| {
            tn(
                "pack.look.videos",
                self.videos.len() as u64,
                "The video {names} starts, ends or repeats differently at home. Yours stays as it is.",
                "The videos {names} start, end or repeat differently at home. Yours stay as they are.",
                &[("names", &listed(&self.videos))],
            )
        })
    }

    /// The fonts and Bibles it needs that aren't here.
    fn lacking_told(&self) -> Vec<String> {
        let mut said = Vec::new();
        if !self.fonts.is_empty() {
            said.push(tn(
                "pack.look.fonts",
                self.fonts.len() as u64,
                "The font {names} is not on this computer, so its words are shown in another.",
                "The fonts {names} are not on this computer, so their words are shown in another.",
                &[("names", &listed(&self.fonts))],
            ));
        }
        if !self.bibles.is_empty() {
            said.push(tn(
                "pack.look.bibles",
                self.bibles.len() as u64,
                "The Bible {names} is not on this computer. Add it in the Bible view, under Bibles.",
                "The Bibles {names} are not on this computer. Add them in the Bible view, under Bibles.",
                &[("names", &listed(&self.bibles))],
            ));
        }
        said
    }

    /// What is said once it is in, where it wasn't seen before it came: what `how` left as it was
    /// though it is different, and what is missing here.
    pub(crate) fn told_after(&self, how: &How) -> Vec<String> {
        let mut said = Vec::new();
        let differ = self.different(false);
        if matches!(how, How::All(Same::Skip)) && !differ.is_empty() {
            said.push(tn(
                "pack.look.left",
                differ.len() as u64,
                "{n} is different here, and stays as it is: {names}.",
                "{n} are different here, and stay as they are: {names}.",
                &[("names", &titles(&differ))],
            ));
        }
        match how {
            How::All(_) => {
                said.extend(self.videos_told().into_iter().chain(self.lacking_told()).chain(self.airplay_told()));
            }
            How::Each(_) => said.extend(self.told_beside_the_list()),
        }
        said
    }
}

/// What something from home is called beside the church's own: "Sunday (from home)", or
/// "Sunday (from home 2)" when that is taken.
fn from_home(name: &str, taken: impl Fn(&str) -> bool) -> String {
    home_names(name).find(|name| !taken(name)).unwrap_or_else(|| name.to_owned())
}

/// The names [`from_home`] gives, in turn.
fn home_names(name: &str) -> impl Iterator<Item = String> + '_ {
    (1..1000_u64).map(move |n| match n {
        1 => tf("pack.from_home", "{name} (from home)", &[("name", name)]),
        n => tf("pack.from_home_again", "{name} (from home {n})", &[("name", name), ("n", &crate::i18n::count(n))]),
    })
}

fn clean(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).collect()
}

/// A title as two are told to be the same by.
fn key(title: &str) -> String {
    title.trim().to_lowercase()
}

/// Takes out of a slide what an export or an import would: a pack's song has been through both by
/// the time it is here.
fn plain_objects(objects: &mut Vec<Object>, of: Option<&Opened>) {
    objects.retain(|object| match &object.kind {
        ObjectKind::Web { url } => !crate::voxlive_web_address(url) && sp_video::web::allowed(url),
        ObjectKind::Image { file, .. } => of.is_none_or(|opened| pack::would_bring(file, opened)),
        ObjectKind::Mirror { .. } => false,
        _ => true,
    });
}

fn plain_song(mut song: Presentation, of: Option<&Opened>) -> Presentation {
    song.catalog = None;
    song.title = clean(&song.title);
    for slide in song.groups.iter_mut().flat_map(|group| &mut group.slides) {
        plain_objects(&mut slide.objects, of);
    }
    song
}

fn plain_theme(mut theme: Theme, of: Option<&Opened>) -> Theme {
    for template in theme.all_templates_mut() {
        plain_objects(&mut template.objects, of);
    }
    if theme.background_picture.as_ref().is_some_and(|file| of.is_some_and(|opened| !pack::would_bring(file, opened))) {
        theme.background_picture = None;
    }
    if theme.background_picture.is_none() {
        theme.background_picture_name = None;
    }
    theme
}

/// Gives a song's parts their places for ids, so that two typed (or installed) apart can be told
/// to be the same.
fn numbered(song: &mut Presentation) {
    let (mut next, mut new) = (0_u128, HashMap::new());
    let mut number = |id: &mut Uuid| {
        next += 1;
        new.insert(*id, Uuid::from_u128(next));
        *id = Uuid::from_u128(next);
    };
    number(&mut song.id);
    for group in &mut song.groups {
        number(&mut group.id);
        for slide in &mut group.slides {
            number(&mut slide.id);
            slide.objects.iter_mut().for_each(|object| number(&mut object.id));
        }
    }
    song.arrangements.iter_mut().for_each(|arrangement| number(&mut arrangement.id));
    for id in song.arrangements.iter_mut().flat_map(|arrangement| &mut arrangement.groups).chain(&mut song.arrangement)
    {
        if let Some(new) = new.get(id) {
            *id = *new;
        }
    }
}

/// The words on a slide, to be read in the window.
pub(crate) fn words_on(slide: &Slide) -> String {
    let texts = slide.objects.iter().filter_map(|object| match &object.kind {
        ObjectKind::Text { text, .. } => Some(text.trim()).filter(|text| !text.is_empty()),
        _ => None,
    });
    let words = texts.collect::<Vec<_>>().join("\n");
    words.chars().filter(|c| *c == '\n' || !c.is_control()).take(WORDS_BESIDE).collect()
}

/// A pack being compared with what is here.
struct Comparing<'a> {
    opened: &'a Opened,
    here: &'a Here,
    /// Files compared already: a picture behind forty slides is read once.
    files: HashMap<(PathBuf, PathBuf), bool>,
}

impl Comparing<'_> {
    fn same_file(&mut self, home: &Path, here: &Path) -> bool {
        let both = (home.to_owned(), here.to_owned());
        if let Some(same) = self.files.get(&both) {
            return *same;
        }
        let size = |file: &Path| std::fs::metadata(file).ok().map(|meta| meta.len());
        let same = size(home).is_some_and(|home| size(here) == Some(home)) && pack::same_contents(home, here);
        self.files.insert(both, same);
        same
    }

    /// Whether a picture or video named in the pack is the one named here. A video that was left
    /// out of the pack is known by its size.
    fn same_picture(&mut self, home: &str, here: &str) -> bool {
        let Some(here) = crate::images::resolve(here) else { return false };
        let opened = self.opened;
        let video = home.strip_prefix(MEDIA_PREFIX);
        let packed = video.map_or_else(|| opened.pictures.get(home), |name| opened.videos.get(name));
        match (packed, video) {
            (Some(packed), _) => self.same_file(packed, &here),
            (None, Some(name)) => {
                let size = opened.left_out.get(name);
                size.is_some() && std::fs::metadata(here).ok().map(|meta| meta.len()).as_ref() == size
            }
            (None, None) => false,
        }
    }

    /// What is shown here is named as the pack names it, where it is the same.
    fn settle_objects(&mut self, home: &[Object], here: &mut [Object]) {
        for (home, here) in home.iter().zip(here) {
            if let (ObjectKind::Image { file: home, .. }, ObjectKind::Image { file: here, .. }) =
                (&home.kind, &mut here.kind)
            {
                // (Never the pack's word for it: a file of the same name isn't the same file.)
                *here = if self.same_picture(home, here) { home.clone() } else { String::from("?") };
            }
        }
    }

    fn settle_slide(&mut self, home: &Slide, here: &mut Slide) {
        self.settle_objects(&home.objects, &mut here.objects);
        for (home, here) in home.actions.iter().zip(&mut here.actions) {
            match (home, here) {
                (ShowAction::Song { .. }, ShowAction::Song { key })
                | (
                    ShowAction::Announce { what: Announced::Song { .. } },
                    ShowAction::Announce { what: Announced::Song { key } },
                ) => {
                    if let Some(id) = self.here.keys.get(key) {
                        *key = id.to_string();
                    }
                }
                (ShowAction::Media { id: home }, ShowAction::Media { id: here })
                | (
                    ShowAction::Announce { what: Announced::Media { id: home } },
                    ShowAction::Announce { what: Announced::Media { id: here } },
                ) => {
                    if self.same_item(*home, *here) {
                        *here = *home;
                    }
                }
                (
                    ShowAction::Announce { what: Announced::MediaPlaylist { id: home } },
                    ShowAction::Announce { what: Announced::MediaPlaylist { id: here } },
                ) => {
                    let church = self.here;
                    let list = church.lists.iter().find(|list| list.id == *here);
                    if home != here && list.is_some_and(|list| self.same_list(*home, list)) {
                        *here = *home;
                    }
                }
                _ => {}
            }
        }
    }

    /// Whether an item of the media bin at home and one here are the same.
    fn same_item(&mut self, home: Uuid, here: Uuid) -> bool {
        let church = self.here;
        let path = church.media.iter().find(|item| item.id == here).map(|item| &item.path);
        home == here || path.is_some_and(|path| self.same_media(home, path))
    }

    /// Whether an item of the media bin at home is this file.
    fn same_media(&mut self, home: Uuid, here: &Path) -> bool {
        let opened = self.opened;
        let entry = opened.media_items.iter().find(|entry| entry.id == home);
        entry.and_then(|entry| pack::media_file(entry, opened)).is_some_and(|file| self.same_file(file, here))
    }

    /// Whether a media playlist of the pack has the same pictures and videos as one here, and plays
    /// them the same (where the pack says how).
    fn same_list(&mut self, home: Uuid, here: &media::Playlist) -> bool {
        let (opened, church) = (self.opened, self.here);
        let Some(entry) = opened.media_playlists.iter().find(|entry| entry.id == home) else { return false };
        // (AirPlay stayed at home, so one added here again is no difference.)
        let airplay = |file: &PathBuf| church.media.iter().any(|item| item.path == *file && pack::airplay_tile(item));
        let files: Vec<&PathBuf> = here.files.iter().filter(|file| !airplay(file)).collect();
        let same = entry.items.len() == files.len() && entry.same_time(here);
        same && entry.items.iter().zip(files).all(|(item, file)| {
            let known = church.media.iter().any(|have| have.id == *item && have.path == *file);
            entry.same_own(*item, here, file) && (known || self.same_media(*item, file))
        })
    }

    /// Whether a theme of the pack is as one here, whatever each is called.
    fn same_theme(&mut self, home: &Theme, here: &Theme) -> bool {
        let home = plain_theme(home.clone(), Some(self.opened));
        // (Read as the pack's was.)
        let here = Theme::from_json(&here.to_json()).unwrap_or_else(|_| here.clone());
        let mut here = plain_theme(here, None);
        (here.id, here.name) = (home.id, home.name.clone());
        let templates = home.all_templates().map(|template| &template.objects);
        for (home, here) in templates.zip(here.all_templates_mut().map(|template| &mut template.objects)) {
            self.settle_objects(home, here);
        }
        if let (Some(home), Some(here)) = (&home.background_picture, &mut here.background_picture) {
            *here = if self.same_picture(home, here) { home.clone() } else { String::from("?") };
        }
        home == here
    }

    /// Two songs made ready to be compared slide by slide: what is the same in them is named the
    /// same. `apart`: they were typed or installed apart, or one is a copy of the other, so their
    /// ids say nothing.
    fn side_by_side(&mut self, home: &Presentation, here: &Presentation, apart: bool) -> [Presentation; 2] {
        let mut home = plain_song(home.clone(), Some(self.opened));
        // (Read as the pack's was.)
        let here = sp_model::from_json(&sp_model::to_json(here)).unwrap_or_else(|_| here.clone());
        let mut here = plain_song(here, None);
        if let (Some(at_home), Some(id)) = (home.theme, here.theme)
            && at_home != id
        {
            let (opened, church) = (self.opened, self.here);
            let themes = (opened.themes.get(&at_home), church.themes.iter().find(|theme| theme.id == id));
            if let (Some(one), Some(other)) = themes
                && self.same_theme(one, other)
            {
                here.theme = home.theme;
            }
        }
        let slides = here.groups.iter_mut().flat_map(|group| &mut group.slides);
        for ((_, home), here) in home.slides().zip(slides) {
            self.settle_slide(home, here);
        }
        if apart {
            numbered(&mut home);
            numbered(&mut here);
        }
        [home, here]
    }

    /// Whether a slide of the pack is as one here, whatever their ids.
    fn same_slide(&mut self, home: &Slide, here: &Slide) -> bool {
        let (mut home, mut here) = (home.clone(), here.clone());
        self.settle_slide(&home, &mut here);
        for slide in [&mut home, &mut here] {
            slide.id = Uuid::nil();
            slide.objects.iter_mut().for_each(|object| object.id = Uuid::nil());
        }
        home == here
    }

    /// The slides of a song of the pack beside those of the one here: the same ones at the start
    /// and at the end stand by each other, so one slide more in the middle isn't a change of all
    /// that follow.
    fn slides_beside(&mut self, home: &Presentation, here: &Presentation) -> Vec<SlideBeside> {
        let home = plain_song(home.clone(), Some(self.opened));
        // (Read as the pack's was.)
        let here = sp_model::from_json(&sp_model::to_json(here)).unwrap_or_else(|_| here.clone());
        let here = plain_song(here, None);
        let home: Vec<&Slide> = home.slides().map(|(_, slide)| slide).collect();
        let here: Vec<&Slide> = here.slides().map(|(_, slide)| slide).collect();
        let least = home.len().min(here.len());
        let start = (0..least).take_while(|at| self.same_slide(home[*at], here[*at])).count();
        let ends = |at: &usize| (home[home.len() - 1 - at], here[here.len() - 1 - at]);
        let end = (0..least - start)
            .take_while(|at| {
                let (home, here) = ends(at);
                self.same_slide(home, here)
            })
            .count();
        let row = |home: Option<&&Slide>, here: Option<&&Slide>, same| SlideBeside {
            home: home.map(|slide| words_on(slide)),
            here: here.map(|slide| words_on(slide)),
            same,
        };
        let (home_changed, here_changed) = (&home[start..home.len() - end], &here[start..here.len() - end]);
        let changed = home_changed.len().max(here_changed.len());
        let middle = (0..changed).map(|at| row(home_changed.get(at), here_changed.get(at), false));
        let last = home[home.len() - end..].iter().zip(&here[here.len() - end..]);
        let first = home[..start].iter().zip(&here[..start]).map(|(home, here)| row(Some(home), Some(here), true));
        let last = last.map(|(home, here)| row(Some(home), Some(here), true));
        first.chain(middle).chain(last).take(SLIDES_BESIDE).collect()
    }

    fn same_song(&mut self, home: &Presentation, here: &Presentation, apart: bool) -> bool {
        let slides = |song: &Presentation| song.slides().count();
        if slides(home) != slides(here) {
            return false;
        }
        let [home, mut here] = self.side_by_side(home, here, apart);
        if apart {
            here.title.clone_from(&home.title);
        }
        home == here
    }
}

impl Here {
    /// Compares an opened pack with what is here.
    pub(crate) fn look(&self, opened: &Opened) -> Look {
        let mut comparing = Comparing { opened, here: self, files: HashMap::new() };
        let items = opened.playlist.as_ref().map_or(&[][..], |playlist| playlist.items.as_slice());
        let by_id: HashMap<Uuid, &Arc<Presentation>> = self.songs.iter().rev().map(|song| (song.id, song)).collect();
        let mut by_title: HashMap<String, Vec<&Arc<Presentation>>> = HashMap::new();
        for song in &self.songs {
            by_title.entry(key(&song.title)).or_default().push(song);
        }
        let of_pack: HashSet<Uuid> = opened.songs.iter().map(|song| song.id).collect();
        let mut names: HashSet<String> = by_title.keys().cloned().collect();
        // A song here stands for one of the pack's by its title only once.
        let mut stood = HashSet::new();
        let mut songs = Vec::new();
        let mut beside_here = HashMap::new();
        for song in &opened.songs {
            let title = clean(&song.title);
            let mut beside = |by_title: bool, with: Uuid| {
                let kept_as = from_home(&title, |name| names.contains(&key(name)));
                names.insert(key(&kept_as));
                Found::Differs(Differs { with, by_title, kept_as })
            };
            let found = if self.unreadable.contains(&song.id) {
                Found::Unreadable
            } else if let Some(have) = by_id.get(&song.id) {
                // The same, or the copy kept beside it the last time the pack came.
                let mut copies = home_names(&title).map_while(|name| by_title.get(&key(&name))).flatten();
                if comparing.same_song(song, have, false) {
                    Found::Same(song.id)
                } else if let Some(copy) = copies.find(|copy| comparing.same_song(song, copy, true)) {
                    Found::Same(copy.id)
                } else {
                    beside(false, song.id)
                }
            } else {
                let titled = by_title.get(&key(&title)).map_or(&[][..], Vec::as_slice);
                let mut titled = titled.iter().filter(|have| !of_pack.contains(&have.id));
                if let Some(same) = titled.clone().find(|have| comparing.same_song(song, have, true)) {
                    Found::Same(same.id)
                } else if let Some(have) = titled.find(|have| !stood.contains(&have.id)) {
                    stood.insert(have.id);
                    beside(true, have.id)
                } else {
                    Found::New
                }
            };
            if let Found::Differs(differs) = &found
                && let Some(have) = by_id.get(&differs.with)
            {
                beside_here.insert(song.id, comparing.slides_beside(song, have));
            }
            songs.push(SongLook { id: song.id, title: shown(&title), found });
        }
        let themes = self.themes_beside(&mut comparing, &songs);
        let themes_left = self.themes_left(&mut comparing, &songs, &themes);
        let lists = self.lists_beside(&mut comparing);
        let videos = self.videos_otherwise(&mut comparing);
        let mut look = Look {
            file: shown(&opened.name),
            playlist: opened.playlist.as_ref().map(|playlist| shown(&playlist.name)),
            songs,
            beside: beside_here,
            themes,
            themes_left,
            lists,
            pictures: opened.pictures.len(),
            video_files: opened.videos.len(),
            videos,
            airplay: once(opened.airplay_left_out.iter().map(|name| shown(name))),
            damaged: opened.ignored.iter().map(|name| clean(name)).collect(),
            stood: self.stood,
            ..Look::default()
        };
        self.needs(&mut look, opened, items);
        look
    }

    /// The themes of the songs that come in (`songs`: how each stands) that are different here.
    fn themes_beside(&self, comparing: &mut Comparing<'_>, songs: &[SongLook]) -> Vec<Beside> {
        let used = themes_used(comparing.opened, songs, |found| matches!(found, Found::New | Found::Differs(_)));
        let mut names: Vec<String> = self.themes.iter().map(|theme| theme.name.clone()).collect();
        let mut beside = Vec::new();
        for theme in used {
            let Some(have) = self.themes.iter().find(|have| have.id == theme.id) else { continue };
            if comparing.same_theme(theme, have) {
                continue;
            }
            let copy = self.themes.iter().find(|have| have.id != theme.id && comparing.same_theme(theme, have));
            let (here, kept_as) = match copy {
                Some(copy) => (copy.id, copy.name.clone()),
                None => (Uuid::new_v4(), from_home(&clean(&theme.name), |name| names.iter().any(|have| have == name))),
            };
            names.push(kept_as.clone());
            beside.push(Beside { id: theme.id, name: shown(&theme.name), here, kept_as });
        }
        beside
    }

    /// The themes here that differ from home's, of songs that are the same but for that. The songs
    /// don't come in, so neither do their themes; those that do (`beside`) are told by themselves.
    fn themes_left(&self, comparing: &mut Comparing<'_>, songs: &[SongLook], beside: &[Beside]) -> Vec<String> {
        let mut names = Vec::new();
        for theme in themes_used(comparing.opened, songs, |found| matches!(found, Found::Same(_))) {
            let have = self.themes.iter().find(|have| have.id == theme.id);
            let have = have.filter(|_| !beside.iter().any(|one| one.id == theme.id));
            names.extend(have.filter(|have| !comparing.same_theme(theme, have)).map(|have| shown(&have.name)));
        }
        names
    }

    /// The pack's media playlists that are different here.
    fn lists_beside(&self, comparing: &mut Comparing<'_>) -> Vec<Beside> {
        let mut names: Vec<String> = self.lists.iter().map(|list| list.name.clone()).collect();
        let mut beside: Vec<Beside> = Vec::new();
        for entry in &comparing.opened.media_playlists {
            let Some(have) = self.lists.iter().find(|have| have.id == entry.id) else { continue };
            if beside.iter().any(|done| done.id == entry.id) || comparing.same_list(entry.id, have) {
                continue;
            }
            let copy = self.lists.iter().find(|have| have.id != entry.id && comparing.same_list(entry.id, have));
            let (here, kept_as) = match copy {
                Some(copy) => (copy.id, copy.name.clone()),
                None => (Uuid::new_v4(), from_home(&clean(&entry.name), |name| names.iter().any(|have| have == name))),
            };
            names.push(kept_as.clone());
            beside.push(Beside { id: entry.id, name: shown(&entry.name), here, kept_as });
        }
        beside
    }

    /// The media bin's videos that the pack has too, and that play otherwise at home.
    fn videos_otherwise(&self, comparing: &mut Comparing<'_>) -> Vec<String> {
        let folder = self.folder.join("Media");
        let mut names = Vec::new();
        for entry in comparing.opened.media_items.iter().filter(|entry| entry.video.is_some()) {
            // The one an import takes for it: the same item, or the one of the same file in the library.
            let have = self.media.iter().find(|item| item.id == entry.id).or_else(|| {
                let mut ours = self.media.iter().filter(|item| item.path.parent() == Some(folder.as_path()));
                ours.find(|item| comparing.same_media(entry.id, &item.path))
            });
            names.extend(have.filter(|have| !entry.plays_as(have)).map(|have| shown(&have.name)));
        }
        once(names.into_iter())
    }

    /// What the pack needs that isn't here, and what its slides do by themselves.
    fn needs(&self, look: &mut Look, opened: &Opened, items: &[Item]) {
        let slides = || opened.songs.iter().flat_map(Presentation::slides).map(|(_, slide)| slide);
        // (None installed: they haven't been listed.)
        if !self.fonts.is_empty() {
            let of = |song: &Presentation| fonts_of(song, song.theme.and_then(|id| opened.themes.get(&id)));
            let fonts = once(opened.songs.iter().flat_map(of));
            look.fonts = sp_render::missing_fonts(&fonts, &self.fonts)
                .unwrap_or_default()
                .iter()
                .map(|font| shown(font))
                .collect();
        }
        let bibles = bibles_of(items).into_iter().filter(|bible| !self.bibles.contains(bible));
        look.bibles = bibles.map(|bible| shown(&bible_name(&bible, &[]))).collect();
        let version = |id: Uuid| self.themes.iter().chain(opened.themes.values()).any(|theme| theme.has_version(id));
        let missing = things_of(&opened.songs, items).into_iter().filter(|(thing, id)| match thing {
            Thing::Look => !version(*id),
            _ => !self.things.contains(id),
        });
        look.missing = once(missing.map(|(thing, id)| match opened.names.get(&id) {
            Some(name) => thing.said(&shown(name)),
            None => thing.unnamed().to_owned(),
        }));
        look.main_theme = opened.songs.iter().any(|song| song.theme.is_none())
            || items.iter().any(|item| matches!(item, Item::Passage(_)));
        let on_themes = opened.themes.values().flat_map(Theme::all_templates).flat_map(|template| &template.objects);
        let objects = slides().flat_map(|slide| &slide.objects).chain(on_themes);
        look.sites = once(objects.filter_map(|object| match &object.kind {
            ObjectKind::Web { url } if sp_video::web::allowed(url) => Some(shown(crate::web_host(&url.to_lowercase()))),
            _ => None,
        }));
        let acts = |slide: &&Slide| {
            slide.actions.iter().any(|action| matches!(action, ShowAction::Clear { .. } | ShowAction::Audience { .. }))
        };
        look.acts = slides().filter(acts).count();
    }
}

/// Each of them once, in their order.
fn once(all: impl Iterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    all.filter(|one| seen.insert(one.clone())).collect()
}

/// The themes the pack's songs set for themselves, each once, of the songs that stand to the ones
/// here as `of` says.
fn themes_used<'a>(opened: &'a Opened, songs: &[SongLook], of: impl Fn(&Found) -> bool) -> Vec<&'a Theme> {
    let mut used: Vec<&Theme> = Vec::new();
    for (song, _) in opened.songs.iter().zip(songs).filter(|(_, look)| of(&look.found)) {
        if let Some(theme) = song.theme.and_then(|id| opened.themes.get(&id))
            && theme.id != crate::theme_store::BLANK_THEME_ID
            && !used.iter().any(|have| have.id == theme.id)
        {
            used.push(theme);
        }
    }
    used
}

/// Takes away the folder a pack was opened in, on a thread of its own: there may be videos in it.
pub(crate) fn throw_away(staging: PathBuf) {
    std::thread::spawn(move || {
        let _ = std::fs::remove_dir_all(staging);
    });
}

impl App {
    /// Whether somebody is at a window that can ask about a pack. (In the first-start setup it is
    /// not asked: the library is new.)
    pub(crate) fn asks_about_packs(&self) -> bool {
        let at_window = |running: &crate::Running| running.home_window.window().is_some();
        self.quitting.is_none()
            && self.running.as_ref().is_some_and(|running| at_window(running) && running.home_state.setup.is_none())
    }

    /// Asks about a pack just opened, in the notices, and in its window where that is in nobody's way
    /// (`HomeState::may_open_a_pack`). Nothing of it comes in before the answer.
    /// It is asked as soon as the pack's list is read (`Bringing::early`): the pack is opened and compared
    /// meanwhile ([`App::pack_is_open`]).
    pub(crate) fn ask_about_pack(&mut self, bringing: Bringing) {
        let Some(running) = self.running.as_mut() else { return };
        let state = &mut running.home_state;
        let asked = tf("pack.in.asks", "{name} is ready. Bring it in?", &[("name", &bringing.look.file)]);
        state.notices.came_that_far(bringing.job);
        state.notices.ask_about_pack(bringing.job, asked, false);
        state.packs_to_bring.push_back(bringing);
        state.pack_offered = true;
        running.home_window.request_redraw();
        self.answer_packs();
    }

    /// Whether the pack of this job has been asked about ahead of its opening.
    pub(crate) fn pack_asked_ahead(&self, job: u64) -> bool {
        let packs = self.running.as_ref().map(|running| &running.home_state.packs_to_bring);
        packs.is_some_and(|packs| packs.iter().any(|pack| pack.job == job))
    }

    /// A pack asked about already is open, and compared. If Bring It In was pressed meanwhile it comes in;
    /// but not if part of it proves damaged: nobody was told of that, so it is asked once more.
    pub(crate) fn pack_is_open(&mut self, job: u64, opened: Opened, look: Look) {
        let Some(running) = self.running.as_mut() else { return throw_away(opened.staging) };
        let state = &mut running.home_state;
        let Some(asked) = state.packs_to_bring.iter_mut().find(|asked| asked.job == job) else {
            return throw_away(opened.staging);
        };
        let pressed = asked.answer == Some(true);
        asked.looked_again(Box::new(opened), look);
        if pressed && asked.answer.is_none() {
            let words = [("name", &*asked.look.file), ("names", &*listed(&asked.look.damaged))];
            let asks = tf("pack.in.asks_rest", "{name}: {names} can't come in. Bring in the rest?", &words);
            state.notices.came_that_far(job);
            state.notices.ask_about_pack(job, asks, true);
            state.pack_offered = true;
        }
        running.home_window.request_redraw();
        self.answer_packs();
    }

    /// Brings in a pack nobody is asked about: both are kept of what is different, and what there is to
    /// tell is told once it is in.
    pub(crate) fn keep_both_of_pack(&mut self, opened: Opened, look: Look, library: Option<Uuid>, job: u64) {
        let Some(running) = self.running.as_mut() else { return };
        let mut bringing = Bringing::new(opened, look, library, job);
        (bringing.answer, bringing.tells) = (Some(true), true);
        running.home_state.packs_to_bring.push_back(bringing);
        self.answer_packs();
    }

    /// What the library is known by, for a pack compared with it: how many imports have come in. `None`
    /// while one is coming in.
    pub(crate) fn library_stands(&self) -> Option<u64> {
        (self.coming_in.is_empty() && self.packs_copying.is_empty()).then_some(self.imports_in)
    }

    /// Choose Songs…, in a pack's notice: its window opens with the list, whatever is on the screens; first the pack is
    /// compared again, if songs came in since it was.
    pub(crate) fn look_in_pack(&mut self, job: u64) {
        let coming = self.library_stands().is_none();
        let Some(running) = self.running.as_mut() else { return };
        let state = &mut running.home_state;
        let Some(name) = state.want_pack(job) else { return };
        // (Another that was answered comes in first, once it is open and compared.)
        if coming || state.packs_to_bring.iter().any(|pack| pack.answer == Some(true)) {
            let said = tf(
                "pack.in.after",
                "Songs are coming in. The window of {name} opens once they are in.",
                &[("name", &name)],
            );
            state.notices.under_way(job, &said);
            state.notices.info(said);
        }
        running.home_window.request_redraw();
        self.answer_packs();
    }

    /// The answer to a pack's question given in the notices, or by `sp`, with the choices its
    /// window has.
    pub(crate) fn answer_pack(&mut self, job: u64, bring: bool) {
        if let Some(running) = self.running.as_mut()
            && let Some(asked) = running.home_state.packs_to_bring.iter_mut().find(|asked| asked.job == job)
        {
            asked.answer = Some(bring);
        }
        self.answer_packs();
    }

    /// Does what the packs' windows were answered, and opens the next window. Songs that came in since
    /// a pack was compared with the library (another pack's, say) may be its own, or have the names its
    /// songs were to have: then it is compared again first, on a thread.
    pub(crate) fn answer_packs(&mut self) {
        let mut stands = self.library_stands();
        let Some(running) = self.running.as_mut() else { return };
        let state = &mut running.home_state;
        for asked in state.packs_to_bring.iter_mut().filter(|asked| asked.answer.is_some() && !asked.heard) {
            // (Answered once, though it may wait.)
            (asked.open, asked.heard) = (false, true);
            state.notices.settle(Waiting::Pack(asked.job));
            state.notices.came_that_far(asked.job);
            if asked.answer == Some(true) && !asked.whole {
                let name = [("name", &*asked.look.file)];
                let said = tf("notices.pack.opening", "Opening {name}; the window says when its songs are in.", &name);
                state.notices.under_way(asked.job, &said);
                state.notices.info(said);
            }
        }
        let mut answered = Vec::new();
        while let Some(at) = state.packs_to_bring.iter().position(|asked| asked.is_settled(stands)) {
            if let Some(asked) = state.packs_to_bring.remove(at) {
                // One comes in at a time: the next is compared with what it brought.
                if asked.answer == Some(true) {
                    stands = None;
                }
                answered.push(asked);
            }
        }
        if let Some(taking) = state.pack_to_take.take_if(|taking| taking.answer.is_some())
            && taking.answer == Some(true)
        {
            // What was unticked goes, with what only it needed.
            let planned = match taking.out.is_empty() {
                true => Ok(*taking.export),
                false => self.plan_without(&taking.export, &taking.out),
            };
            match planned {
                Ok(mut export) => {
                    if !taking.videos {
                        export.leave_out_videos();
                    }
                    self.ask_where_to_save(Box::new(export), taking.file);
                }
                Err(problem) => self.with_state(|state| state.notices.outcome(Err(problem))),
            }
        }
        let closed = !answered.is_empty();
        for asked in answered {
            if asked.answer == Some(true) {
                let untold = asked.is_untold();
                let Some(opened) = asked.opened else { continue };
                let how = How::Each(asked.look.choices(&asked.picked));
                // (What of it is damaged is said in any case, as it comes in.)
                let look = untold.then(|| Look { damaged: Vec::new(), ..asked.look });
                let step = self.bring_in_pack(*opened, how, look, asked.library, Some(asked.job));
                if let Step::Done(result) = step {
                    self.pack_finished(Some(asked.job), result, crate::pack_in::Ended::default());
                }
                continue;
            }
            let said = tf("pack.in.closed", "Nothing came in from {name}.", &[("name", &asked.look.file)]);
            crate::applog::event("pack", &said);
            self.finish_job(Some(asked.job), Err(said));
            // (Still being opened: its thread stops, and takes away what it made.)
            asked.stop.store(true, Relaxed);
            if let Some(opened) = asked.opened {
                throw_away(opened.staging);
            }
        }
        if closed && let Some(running) = self.running.as_mut() {
            running.home_state.pack_offered = true;
            running.home_window.request_redraw();
        }
        self.open_next_pack();
    }

    /// Goes on with the first pack that is to come in, whose window was asked for, or whose window may
    /// open by itself: compared again, if the library isn't as it was; otherwise its window opens.
    fn open_next_pack(&mut self) {
        let waits = |running: &crate::Running| !running.home_state.packs_to_bring.is_empty();
        if !self.running.as_ref().is_some_and(waits) {
            return;
        }
        self.note_on_screen();
        let stands = self.library_stands();
        let Some(running) = self.running.as_mut() else { return };
        let state = &mut running.home_state;
        let next = state.pack_to_go_on_with(&running.egui_ctx, &self.last_up, Instant::now());
        let Some(at) = next else { return };
        let asked = &mut state.packs_to_bring[at];
        // Still being opened: there is nothing to compare yet.
        if !asked.whole {
            if asked.answer.is_none() {
                state.open_pack_window(at);
                running.home_window.request_redraw();
            }
            return;
        }
        let Some(stands) = stands else { return };
        if asked.look.stood == stands {
            if asked.answer.is_none() {
                state.open_pack_window(at);
                running.home_window.request_redraw();
            }
            return;
        }
        let job = asked.job;
        // (Being compared already.)
        let Some(opened) = asked.opened.take() else { return };
        let here = crate::bible_store::data_dir().and_then(|folder| self.pack_here(&folder));
        let Some(here) = here else {
            // No library folder any more: bringing it in says so.
            let bringing = self.running.as_mut().and_then(|running| running.home_state.packs_to_bring.get_mut(at));
            if let Some(asked) = bringing {
                (asked.opened, asked.look.stood) = (Some(opened), stands);
            }
            return;
        };
        let (tx, waker) = (self.pack_tx.clone(), self.waker.clone());
        std::thread::spawn(move || {
            // A fault in it is the pack's failure, and is said: the pack may have been answered, and the
            // packs after it wait for it.
            let compared = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                crate::file_import::pretend_import_panic(&opened.name);
                Box::new(here.look(&opened))
            }));
            let look = compared.ok();
            let _ = tx.send(crate::PackJob::LookedAgain { job, opened, look });
            if let Some(waker) = waker {
                let _ = waker.send_event(crate::AppEvent::PackDone);
            }
        });
    }

    /// A pack is compared again with the library as it is now, and goes on from there. With no look the
    /// comparing went wrong: the pack doesn't come in, that is said, and the next one goes on.
    pub(crate) fn pack_looked_again(&mut self, job: u64, opened: Box<Opened>, look: Option<Look>) {
        let Some(running) = self.running.as_mut() else { return };
        let state = &mut running.home_state;
        match look {
            Some(look) => {
                crate::applog::event("pack", &format!("compared again: {}", look.told().join(" ")));
                match state.packs_to_bring.iter_mut().find(|asked| asked.job == job) {
                    Some(asked) => asked.looked_again(opened, look),
                    // Cancelled meanwhile.
                    None => throw_away(opened.staging),
                }
            }
            None => {
                let was_waiting = state.let_pack_go(job);
                let said = crate::file_import::went_wrong(&shown(&opened.name));
                throw_away(opened.staging);
                if was_waiting {
                    self.pack_finished(Some(job), Err(said), crate::pack_in::Ended::default());
                }
            }
        }
        self.answer_packs();
    }

    /// Go to It: the playlist a pack brought is opened in the left column. Nothing goes on screen.
    pub(crate) fn go_to_playlist_in(&mut self, notice: u64) {
        let Some(running) = self.running.as_mut() else { return };
        let state = &mut running.home_state;
        let name = state.notices.take_playlist_in(notice);
        let Some(at) = name.and_then(|name| state.services.list.iter().position(|list| list.name == name)) else {
            state.notices.info(t("pack.go_to_gone", "That playlist isn't here any more."));
            return;
        };
        state.services.show(at);
        (state.playlist_open, state.chooser_open, state.bible_open) = (true, false, false);
        state.filter.clear();
        running.home_window.request_redraw();
    }

    /// What a pack about to be made needs of the other computer (fonts, Bibles, messages), in a sentence.
    pub(crate) fn not_in_pack(&self, export: &pack::Export) -> Option<String> {
        let items = export.playlist.as_ref().map_or(&[][..], |list| list.items.as_slice());
        let theme = |song: &Presentation| export.themes.iter().find(|theme| Some(theme.id) == song.theme);
        let fonts = once(export.songs.iter().flat_map(|song| fonts_of(song, theme(song))));
        let mut names = match &self.running {
            Some(running) => not_shipped(&fonts, &bibles_of(items), &running.home_state.bible.shelf.bibles),
            None => Vec::new(),
        };
        names.extend(once(export.things.iter().map(|(thing, _, name)| thing.said(name))));
        (!names.is_empty()).then(|| {
            tf(
                "pack.take.not_in",
                "Not in this file, so the other computer needs: {names}.",
                &[("names", &listed(&names))],
            )
        })
    }

    /// That what of a pack uses the main theme is shown in the other computer's, if any does.
    pub(crate) fn main_theme_told(export: &pack::Export) -> Option<String> {
        let items = export.playlist.as_ref().map_or(&[][..], |list| list.items.as_slice());
        let passage = items.iter().any(|item| matches!(item, Item::Passage(_)));
        (passage || export.songs.iter().any(|song| song.theme.is_none())).then(|| {
            t(
                "pack.take.main_theme",
                "The main theme isn't in it: Bible passages, and songs with no theme of their own, are shown in the other computer's.",
            )
            .to_owned()
        })
    }

    /// The same pack planned without these songs of it, and without what only they needed.
    pub(crate) fn plan_without(&self, export: &pack::Export, out: &HashSet<Uuid>) -> Result<pack::Export, String> {
        let places = self.places_by_id();
        let stay = export.songs.iter().filter(|song| !out.contains(&song.id));
        let stay: Vec<usize> = stay.filter_map(|song| places.get(&song.id).copied()).collect();
        let mut playlist = export.playlist.clone();
        if let Some(playlist) = &mut playlist {
            playlist.leave_out(|id| out.contains(&id));
        }
        self.plan_songs(&stay, playlist)
    }

    /// What a message, prop, timer, macro or theme version of this computer is called.
    pub(crate) fn thing_name(&self, thing: Thing, id: Uuid) -> Option<String> {
        let state = &self.running.as_ref()?.home_state;
        let name = match thing {
            Thing::Message => &state.messages.iter().find(|one| one.id == id)?.name,
            Thing::Prop => &state.props.iter().find(|one| one.id == id)?.name,
            Thing::Timer => &state.timers.iter().find(|one| one.id == id)?.name,
            Thing::Macro => &state.macros.iter().find(|one| one.id == id)?.name,
            Thing::Look => &self.themes.iter().flat_map(|theme| &theme.versions).find(|one| one.id == id)?.name,
        };
        Some(name.clone())
    }

    /// What this computer has, for a pack to be compared with on a thread: the songs are shared,
    /// not copied. `folder` is the library's own. `None` with no window yet.
    pub(crate) fn pack_here(&self, folder: &Path) -> Option<Here> {
        let state = &self.running.as_ref()?.home_state;
        let songs = self.import_compares_with();
        let own_keys = songs.iter().filter_map(|(at, song)| {
            let key = state.song_keys.get(*at).filter(|key| Uuid::parse_str(key).is_err())?;
            Some((key.clone(), song.id))
        });
        let things = (state.messages.iter().map(|one| one.id))
            .chain(state.props.iter().map(|one| one.id))
            .chain(state.timers.iter().map(|one| one.id))
            .chain(state.macros.iter().map(|one| one.id));
        Some(Here {
            keys: own_keys.collect(),
            songs: songs.into_iter().map(|(_, song)| song).collect(),
            unreadable: self.unreadable_song_ids(),
            themes: self.themes.clone(),
            media: self.show.media().to_vec(),
            folder: folder.to_owned(),
            lists: state.media_playlists.clone(),
            fonts: state.fonts.clone(),
            bibles: state.bible.shelf.bibles.iter().map(|bible| bible.id.clone()).collect(),
            things: things.collect(),
            stood: self.imports_in,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Language, with_language};
    use crate::pack::{Export, PlaylistFile};
    use crate::whole_file::tests::TestDir;

    fn song(title: &str) -> Presentation {
        sp_model::parse_song_text(title, "Light rises over the bay\n\nEvening falls on the quiet water\n")
    }

    /// The song with other words on its first slide.
    fn reworded(song: &Presentation) -> Presentation {
        let mut song = song.clone();
        for object in &mut song.groups[0].slides[0].objects {
            if let ObjectKind::Text { text, .. } = &mut object.kind {
                *text = "Light rises over the hill".to_owned();
            }
        }
        song
    }

    fn church(songs: Vec<Presentation>, themes: Vec<Theme>) -> Here {
        Here { songs: songs.into_iter().map(Arc::new).collect(), themes, ..Here::default() }
    }

    /// The songs packed at home, and opened again.
    fn packed(dir: &Path, songs: Vec<Presentation>, themes: &[Theme], items: Vec<Item>) -> Opened {
        let list = PlaylistFile { name: "Sunday".to_owned(), items };
        reopened(dir, &Export::plan(songs, themes, Some(list), |_| None, &|_| None, |_| None))
    }

    fn reopened(dir: &Path, export: &Export) -> Opened {
        let file = dir.join("Sunday.sppack");
        export.write(&file).unwrap();
        pack::open(&file, &dir.join(Uuid::new_v4().to_string())).unwrap()
    }

    fn in_english<T>(work: impl FnOnce() -> T) -> T {
        with_language(Language::English, work)
    }

    #[test]
    fn a_song_is_the_same_only_when_all_of_it_is() {
        let dir = TestDir::new("look-same");
        let picture = dir.0.join("Bay.png");
        std::fs::write(&picture, b"the bay").unwrap();
        let other = dir.0.join("Hill.png");
        std::fs::write(&other, b"thehill").unwrap();
        let mut home = song("River Song");
        let behind = Object::image(picture.to_string_lossy().into_owned(), "Bay".to_owned(), 4, 3);
        home.groups[0].slides[0].objects.push(behind);
        let look = |here: &Presentation| {
            let opened = packed(&dir.0, vec![home.clone()], &[], Vec::new());
            in_english(|| church(vec![here.clone()], Vec::new()).look(&opened))
        };
        // The pack names the picture anew: it is the same all the same.
        assert_eq!(look(&home).songs[0].found, Found::Same(home.id));
        // Another picture of the same size, a word, a note, an order: each is a difference.
        let mut shown = home.clone();
        if let Some(ObjectKind::Image { file, .. }) = shown.groups[0].slides[0].objects.last_mut().map(|o| &mut o.kind)
        {
            *file = other.to_string_lossy().into_owned();
        }
        let mut noted = home.clone();
        noted.groups[0].slides[0].notes = Some("Softly".to_owned());
        let mut turned = home.clone();
        turned.groups[0].slides.reverse();
        for here in [shown, noted, turned, reworded(&home)] {
            let look = look(&here);
            let Found::Differs(differs) = &look.songs[0].found else { panic!("{:?}", look.songs) };
            assert_eq!((differs.with, differs.by_title), (home.id, false));
            assert_eq!(differs.kept_as, "River Song (from home)");
        }
        let none =
            in_english(|| church(Vec::new(), Vec::new()).look(&packed(&dir.0, vec![home.clone()], &[], Vec::new())));
        assert_eq!(none.songs[0].found, Found::New);
    }

    #[test]
    fn a_slide_more_at_home_is_the_only_one_marked() {
        let dir = TestDir::new("look-beside");
        let here = song("River Song");
        let mut home = here.clone();
        let mut more = home.groups[0].slides[0].clone();
        more.id = Uuid::new_v4();
        for object in &mut more.objects {
            object.id = Uuid::new_v4();
            if let ObjectKind::Text { text, .. } = &mut object.kind {
                *text = "A boat comes home".to_owned();
            }
        }
        home.groups[0].slides.insert(1, more);
        let opened = packed(&dir.0, vec![home.clone()], &[], Vec::new());
        let look = in_english(|| church(vec![here], Vec::new()).look(&opened));
        let rows = &look.beside[&home.id];
        assert_eq!(rows.iter().map(|row| row.same).collect::<Vec<_>>(), [true, false, true]);
        assert_eq!((rows[1].home.as_deref(), rows[1].here.as_deref()), (Some("A boat comes home"), None));
        assert_eq!(rows[2].home, rows[2].here);
    }

    #[test]
    fn both_are_kept_unless_it_is_chosen_otherwise_and_the_same_pack_again_adds_nothing() {
        let dir = TestDir::new("look-both");
        let home = song("River Song");
        let opened = packed(&dir.0, vec![home.clone()], &[], Vec::new());
        let here = reworded(&home);
        let look = in_english(|| church(vec![here.clone()], Vec::new()).look(&opened));
        let how = How::Each(look.choices(&HashMap::new()));
        assert!(how.of(home.id) == Same::KeepBoth && how.with(home.id) == home.id);
        assert_eq!(how.kept_as(home.id), Some("River Song (from home)"));
        let how = How::Each(look.choices(&HashMap::from([(home.id, Same::Replace)])));
        assert!(how.of(home.id) == Same::Replace);
        // One that came here after the look is left as it is.
        assert!(how.of(Uuid::new_v4()) == Same::Skip);
        // The copy that was kept stands for it the next time.
        let mut copy = home.clone();
        (copy.id, copy.title) = (Uuid::new_v4(), "River Song (from home)".to_owned());
        let look = in_english(|| church(vec![here.clone(), copy.clone()], Vec::new()).look(&opened));
        assert_eq!(look.songs[0].found, Found::Same(copy.id));
        // Changed at home since, it comes beside both.
        copy = reworded(&copy);
        copy.groups[0].slides[0].notes = Some("Softly".to_owned());
        let look = in_english(|| church(vec![here, copy], Vec::new()).look(&opened));
        let Found::Differs(differs) = &look.songs[0].found else { panic!("{:?}", look.songs) };
        assert_eq!(differs.kept_as, "River Song (from home 2)");
    }

    /// A song unticked: a new one is left out, and of one that is different the church's stays.
    #[test]
    fn a_song_unticked_is_left_out_and_one_that_is_the_same_here_never_is() {
        let dir = TestDir::new("look-out");
        let (new, river, same) = (song("Dawn Song"), song("River Song"), song("Noon Song"));
        let opened = packed(&dir.0, vec![new.clone(), river.clone(), same.clone()], &[], Vec::new());
        let look = church(vec![reworded(&river), same.clone()], Vec::new()).look(&opened);
        let picked: HashMap<Uuid, Same> = [&new, &river, &same].map(|song| (song.id, Same::Skip)).into();
        let how = How::Each(look.choices(&picked));
        assert_eq!([&new, &river, &same].map(|song| how.leaves_out(song.id)), [true, false, false]);
        assert!(how.of(river.id) == Same::Skip && how.of(same.id) == Same::Skip);
        assert!(!How::All(Same::Skip).leaves_out(new.id));
        in_english(|| assert_eq!((look.counted().as_str(), look.wrong_told()), ("3 songs", None)));
        let stands = in_english(|| look.stands_told());
        assert_eq!(stands.as_deref(), Some("1 is different here: both are kept."));
    }

    #[test]
    fn a_second_pack_with_the_same_song_is_compared_with_what_the_first_brought() {
        in_english(|| {
            let dir = TestDir::new("look-second");
            let (river, other) = (song("River Song"), song("Dawn Song"));
            let second = packed(&dir.0, vec![river.clone(), other], &[], Vec::new());
            let bring = |look: &Look| How::Each(look.choices(&HashMap::new()));
            // New in both packs: once the first is in, it is the same, and isn't brought in again.
            let here = Here { stood: 1, ..church(vec![river.clone()], Vec::new()) };
            let look = here.look(&second);
            assert_eq!(look.songs[0].found, Found::Same(river.id));
            assert_eq!((&look.songs[1].found, look.stood), (&Found::New, 1));
            assert_eq!((bring(&look).of(river.id), bring(&look).with(river.id)), (Same::Skip, river.id));
            // Different in both: as the second was judged before the first came in, it would bring its
            // copy too, under the name the first's has.
            let at_church = reworded(&river);
            let before = church(vec![at_church.clone()], Vec::new()).look(&second);
            assert_eq!(bring(&before).of(river.id), Same::KeepBoth);
            assert_eq!(bring(&before).kept_as(river.id), Some("River Song (from home)"));
            // Judged again, the copy the first brought is the second's too.
            let id = river.id;
            let copy = Presentation { id: Uuid::new_v4(), title: "River Song (from home)".to_owned(), ..river };
            let look = church(vec![at_church.clone(), copy.clone()], Vec::new()).look(&second);
            assert_eq!(look.songs[0].found, Found::Same(copy.id));
            assert_eq!((bring(&look).of(id), bring(&look).with(id)), (Same::Skip, copy.id));
            // Another version of it gets a name of its own.
            let look = church(vec![at_church, reworded(&copy)], Vec::new()).look(&second);
            let Found::Differs(differs) = &look.songs[0].found else { panic!("{:?}", look.songs) };
            assert_eq!(differs.kept_as, "River Song (from home 2)");
        });
    }

    #[test]
    fn a_title_typed_on_both_computers_is_told_and_the_same_words_are_the_same_song() {
        let dir = TestDir::new("look-title");
        let (home, here) = (song("River Song"), song("river song "));
        let opened = packed(&dir.0, vec![home.clone()], &[], Vec::new());
        let look = in_english(|| church(vec![here.clone()], Vec::new()).look(&opened));
        assert_eq!(look.songs[0].found, Found::Same(here.id));
        let here = reworded(&here);
        let look = in_english(|| church(vec![here.clone()], Vec::new()).look(&opened));
        let Found::Differs(differs) = &look.songs[0].found else { panic!("{:?}", look.songs) };
        assert!(differs.by_title && differs.with == here.id);
        assert_eq!(
            in_english(|| look.songs_told()),
            ["1 has the title of another song here: \u{201c}River Song\u{201d}."]
        );
    }

    /// Each title is in the quotation marks of the language, and after three the rest are counted.
    #[test]
    fn titles_are_quoted_and_after_three_the_rest_are_counted() {
        let all = ["Amazing Grace", "Holy, Holy, Holy", "It Is Well", "Dawn", "Noon", "Dusk", "Night"];
        let all = all.map(str::to_owned);
        let said = |language, many: usize| with_language(language, || titles(&all[..many]));
        assert_eq!(said(Language::English, 2), "\u{201c}Amazing Grace\u{201d}, \u{201c}Holy, Holy, Holy\u{201d}");
        let three = "\u{201c}Amazing Grace\u{201d}, \u{201c}Holy, Holy, Holy\u{201d}, \u{201c}It Is Well\u{201d}";
        assert_eq!(said(Language::English, 3), three);
        assert_eq!(said(Language::English, 7), format!("{three} and 4 more"));
        assert_eq!(said(Language::German, 1), "\u{201e}Amazing Grace\u{201c}");
        assert_eq!(said(Language::Spanish, 1), "\u{201c}Amazing Grace\u{201d}");
        for (language, more) in [(Language::Russian, "и ещё 4"), (Language::Ukrainian, "і ще 4")] {
            assert_eq!(
                said(language, 7),
                format!("\u{ab}Amazing Grace\u{bb}, \u{ab}Holy, Holy, Holy\u{bb}, \u{ab}It Is Well\u{bb} {more}")
            );
        }
    }

    /// The new songs are named, and the pictures and videos counted, in the plural forms of the language.
    #[test]
    fn what_comes_in_is_named_and_counted() {
        let new = |title: &str| SongLook { id: Uuid::new_v4(), title: title.to_owned(), found: Found::New };
        let mut look = Look { songs: vec![new("Dawn"), new("Holy, Holy, Holy")], pictures: 1, ..Look::default() };
        let told = |look: &Look, language| with_language(language, || look.told());
        let songs = "2 songs are new: \u{201c}Dawn\u{201d}, \u{201c}Holy, Holy, Holy\u{201d}.";
        assert_eq!(told(&look, Language::English), [songs, "In the file: 1 picture."]);
        (look.pictures, look.video_files) = (1, 1);
        assert_eq!(told(&look, Language::English)[1], "In the file: 1 picture, 1 video.");
        (look.pictures, look.video_files) = (2, 5);
        assert_eq!(told(&look, Language::English)[1], "In the file: 2 pictures, 5 videos.");
        assert_eq!(told(&look, Language::German)[1], "In der Datei: 2 Bilder, 5 Videos.");
        assert_eq!(told(&look, Language::Russian)[1], "В файле: 2 картинки, 5 видео.");
        look.songs = ["1", "2", "3", "4", "5"].map(new).to_vec();
        assert_eq!(
            told(&look, Language::Russian)[0],
            "5 песен новые: \u{ab}1\u{bb}, \u{ab}2\u{bb}, \u{ab}3\u{bb} и ещё 2."
        );
        look = Look { songs: vec![new("Dawn")], ..Look::default() };
        assert_eq!(told(&look, Language::English), ["1 song is new: \u{201c}Dawn\u{201d}."]);
    }

    #[test]
    fn a_theme_that_is_different_here_comes_in_beside_it() {
        let dir = TestDir::new("look-theme");
        let mut theme = Theme::builtin();
        (theme.id, theme.name) = (Uuid::new_v4(), "Evening".to_owned());
        let mut home = song("River Song");
        home.theme = Some(theme.id);
        let opened = packed(&dir.0, vec![home.clone()], std::slice::from_ref(&theme), Vec::new());
        let look =
            |here: Vec<Presentation>, theme: &Theme| in_english(|| church(here, vec![theme.clone()]).look(&opened));
        assert!(look(Vec::new(), &theme).themes.is_empty());
        let mut other = theme.clone();
        other.templates.pop();
        let told = look(Vec::new(), &other);
        let how = How::Each(told.choices(&HashMap::new()));
        let (into, name) = how.theme(theme.id);
        assert!(into != theme.id && name == Some("Evening (from home)"));
        assert!(in_english(|| told.rest_told()).iter().any(|said| said.starts_with("The theme Evening is different")));
        assert!(told.themes_left.is_empty(), "told once");
        // The song is the same here: neither it nor its theme comes in, and that is told.
        let told = look(vec![home.clone()], &other);
        assert!(told.themes.is_empty() && matches!(told.songs[0].found, Found::Same(_)));
        assert_eq!(told.themes_left, ["Evening"]);
        let words = "The theme Evening is different at home. Its songs are the same here, so it is left as it is here.";
        assert!(in_english(|| told.rest_told()).iter().any(|said| said == words));
        assert!(look(vec![home.clone()], &theme).themes_left.is_empty());
    }

    /// Only what doesn't come with SoftPresenter is said to be needed, and a Bible by its full name.
    #[test]
    fn what_comes_with_softpresenter_is_never_needed_on_the_other_computer() {
        in_english(|| {
            let shelf = crate::bible::Shelf::shipped();
            assert!(shelf.bibles.iter().all(|bible| bible.shipped));
            let shipped: Vec<String> = shelf.bibles.iter().map(|bible| bible.id.clone()).collect();
            let usual = sp_model::DEFAULT_FONT_FAMILY.to_owned();
            assert!(not_shipped(std::slice::from_ref(&usual), &shipped, &shelf.bibles).is_empty());
            let offered = crate::bible::OFFERED.first().expect("Bibles to download");
            let bibles = [shipped[0].clone(), offered.id.to_owned(), "ours".to_owned()];
            assert_eq!(
                not_shipped(&[usual, "Montserrat".to_owned()], &bibles, &shelf.bibles),
                ["the font Montserrat".to_owned(), format!("the Bible {}", offered.name), "the Bible OURS".to_owned()]
            );
        });
    }

    #[test]
    fn what_is_missing_here_is_named() {
        let dir = TestDir::new("look-missing");
        let (welcome, gone) = (Uuid::new_v4(), Uuid::new_v4());
        let mut home = song("River Song");
        let slide = &mut home.groups[0].slides[0];
        slide.actions = vec![
            ShowAction::Message { id: welcome, show: true },
            ShowAction::Timer { id: gone, act: sp_model::TimerDo::Start },
            ShowAction::Clear { what: sp_model::ClearWhat::All },
        ];
        slide.objects.push(Object::web("https://example.com/clock".to_owned()));
        for object in &mut slide.objects {
            if let Some(style) = object.text_style_mut() {
                style.font_family = Some("Harbour Script".to_owned());
            }
        }
        let mut export = Export::plan(vec![home], &[], None, |_| None, &|_| None, |_| None);
        export.things = vec![(Thing::Message, welcome, "Wel\u{7}come".to_owned())];
        let opened = reopened(&dir.0, &export);
        let mut here = church(Vec::new(), Vec::new());
        // No fonts listed yet: none is called missing.
        assert!(in_english(|| here.look(&opened)).fonts.is_empty());
        here.fonts = Arc::new(vec!["Arial".to_owned()]);
        let look = in_english(|| here.look(&opened));
        assert_eq!((look.fonts.as_slice(), look.acts), (&["Harbour Script".to_owned()][..], 1));
        assert_eq!(
            (look.missing.join(", "), look.sites.join(", ")),
            ("the message Welcome, a timer".to_owned(), "example.com".to_owned())
        );
        assert!(look.main_theme);
        here.things = HashSet::from([welcome, gone]);
        assert!(in_english(|| here.look(&opened)).missing.is_empty());
    }

    #[test]
    fn airplay_stays_at_home_and_is_named() {
        let dir = TestDir::new("look-airplay");
        let live = sp_model::NdiMedia { source: Some(sp_model::AIRPLAY_SOURCE.to_owned()), ..Default::default() };
        let tile = MediaItem::ndi(Uuid::new_v4(), "AirPlay".to_owned(), live);
        let bin = |id: Uuid| (id == tile.id).then(|| tile.clone());
        let plain = song("River Song");
        let mut home = plain.clone();
        home.groups[0].slides[0].objects.push(Object::mirror());
        let mut behind = song("Hill Song");
        behind.groups[0].slides[0].actions = vec![ShowAction::Media { id: tile.id }];
        let mut themed = song("Bay Song");
        let mut theme = Theme::builtin();
        theme.id = Uuid::new_v4();
        theme.all_templates_mut().next().unwrap().objects.push(Object::mirror());
        themed.theme = Some(theme.id);
        let list = PlaylistFile {
            name: "Sunday".to_owned(),
            items: vec![Item::Media { id: tile.id, name: "AirPlay".to_owned() }],
        };
        let songs = vec![home.clone(), behind, themed, song("Dawn")];
        let export = Export::plan(songs, &[theme], Some(list), |_| None, &bin, |_| None);
        let named = "\u{201c}River Song\u{201d}, \u{201c}Hill Song\u{201d}, \u{201c}Bay Song\u{201d} and 1 more";
        assert_eq!(in_english(|| titles(&export.airplay_left_out)), named);
        // In the window before it is made, and not as a picture that is missing.
        let holds = in_english(|| export.what_stays()).unwrap_or_default();
        assert!(holds.contains(&format!("AirPlay was left out of {named}: ")), "{holds}");
        assert_eq!(export.missing, 0, "{holds}");
        let opened = reopened(&dir.0, &export);
        let boxed = |opened: &Opened| {
            let on_slides = opened.songs.iter().flat_map(Presentation::slides).flat_map(|(_, slide)| &slide.objects);
            let on_themes = opened.themes.values().flat_map(Theme::all_templates).flat_map(|one| &one.objects);
            on_slides.chain(on_themes).any(pack::is_airplay_box)
        };
        assert!(!boxed(&opened));
        // At the church: before it comes in, in the window's words and the command's, and after.
        let said = format!(
            "AirPlay was left out of {named}: it shows whatever device mirrors to a computer. Add it again here."
        );
        let look = |here: &Presentation| in_english(|| church(vec![here.clone()], Vec::new()).look(&opened));
        let church_has = look(&plain);
        assert!(in_english(|| church_has.told()).contains(&said));
        assert!(in_english(|| church_has.told_after(&How::All(Same::Skip))).contains(&said));
        assert!(in_english(|| church_has.told_after(&How::Each(Choices::default()))).contains(&said));
        // And of a stranger's pack, what its slides do by themselves, and which song's file can't be read.
        let mut acts = Look { acts: 1, sites: vec!["example.org".to_owned()], ..church_has.clone() };
        acts.songs[0].found = Found::Unreadable;
        let (beside, after) =
            in_english(|| (acts.told_beside_the_list(), acts.told_after(&How::Each(Choices::default()))));
        assert!(beside.len() > in_english(|| church_has.told_beside_the_list()).len() + 2, "{beside:?}");
        assert_eq!(after, beside);
        // The song is the same with the box here and without it.
        for here in [&plain, &home] {
            assert_eq!(look(here).songs[0].found, Found::Same(plain.id));
        }

        // A pack from before had the box in it, and said nothing of it.
        let mut before = Export::plan(vec![plain.clone()], &[], None, |_| None, &|_| None, |_| None);
        before.songs = vec![home];
        let opened = reopened(&dir.0, &before);
        assert_eq!(opened.airplay_left_out, ["River Song"]);
        assert!(!boxed(&opened));
    }

    #[test]
    fn a_video_left_out_is_told_by_its_size() {
        let dir = TestDir::new("look-video");
        let (clip, longer) = (dir.0.join("Bay.mp4"), dir.0.join("Hill.mp4"));
        std::fs::write(&clip, vec![7u8; 5000]).unwrap();
        std::fs::write(&longer, vec![7u8; 5001]).unwrap();
        let showing = |file: &Path, of: &Presentation| {
            let mut song = of.clone();
            let video = Object::image(file.to_string_lossy().into_owned(), "Video".to_owned(), 4, 3);
            song.groups[0].slides[0].objects.push(Object { id: Uuid::from_u128(1), ..video });
            song
        };
        let plain = song("River Song");
        let home = showing(&clip, &plain);
        let mut export = Export::plan(vec![home.clone()], &[], None, |_| None, &|_| None, |_| None);
        export.leave_out_videos();
        let opened = reopened(&dir.0, &export);
        let found =
            |here: Presentation| in_english(|| church(vec![here], Vec::new()).look(&opened)).songs[0].found.clone();
        assert_eq!(found(home), Found::Same(plain.id));
        assert!(matches!(found(showing(&longer, &plain)), Found::Differs(_)));
    }

    #[test]
    fn a_media_playlist_a_slide_announces_goes_in_the_pack() {
        let dir = TestDir::new("look-list");
        let picture = dir.0.join("Bay.png");
        std::fs::write(&picture, b"the bay").unwrap();
        let (list, member) = (Uuid::new_v4(), Uuid::new_v4());
        let mut home = song("River Song");
        home.groups[0].slides[0].actions = vec![ShowAction::Announce { what: Announced::MediaPlaylist { id: list } }];
        let bin = |id: Uuid| (id == member).then(|| MediaItem::new("Bay".to_owned(), picture.clone()));
        let mut at_home = media::Playlist::new("Welcome".to_owned());
        (at_home.id, at_home.files) = (list, vec![picture.clone()]);
        let lists =
            |id: Uuid| (id == list).then(|| pack::MediaPlaylistEntry::of(&at_home, [(member, picture.as_path())]));
        let opened = reopened(&dir.0, &Export::plan(vec![home.clone()], &[], None, |_| None, &bin, lists));
        assert_eq!(opened.media_playlists.len(), 1);
        assert!(pack::media_file(&opened.media_items[0], &opened).is_some());
        // The same pictures here are the same playlist, whatever their ids; others are another.
        let mut here = church(vec![home], Vec::new());
        let mut have = media::Playlist::new("Welcome".to_owned());
        (have.id, have.files) = (list, vec![picture.clone()]);
        here.lists = vec![have];
        let look = in_english(|| here.look(&opened));
        assert!(look.lists.is_empty() && matches!(look.songs[0].found, Found::Same(_)));
        here.lists[0].files.clear();
        let look = in_english(|| here.look(&opened));
        let how = How::Each(look.choices(&HashMap::new()));
        assert!(how.list(list).0 != list && how.list(list).1 == Some("Welcome (from home)"));
    }

    #[test]
    fn a_media_playlist_plays_as_it_did_at_home() {
        let dir = TestDir::new("look-list-times");
        let ids = [Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3)];
        let files = ["Bay.png", "Hill.png", "River.mp4"].map(|name| dir.0.join(name));
        for (at, file) in files.iter().enumerate() {
            std::fs::write(file, vec![at as u8; 100 + at]).unwrap();
        }
        // Twelve seconds a picture; the first for twenty, the second off, the video for thirty.
        let mut at_home = media::Playlist::new("Welcome".to_owned());
        (at_home.files, at_home.seconds, at_home.folder) = (files.to_vec(), Some(12), Some(dir.0.clone()));
        assert!(at_home.set_own_seconds(&files[0], Some(20)) && at_home.set_off(&files[1], true));
        assert!(at_home.set_own_seconds(&files[2], Some(30)));
        let bin = |id: Uuid| {
            let at = ids.iter().position(|have| *have == id)?;
            Some(MediaItem::new("Item".to_owned(), files[at].clone()))
        };
        let members = || ids.into_iter().zip(files.iter().map(|file| file.as_path()));
        let lists = |id: Uuid| (id == at_home.id).then(|| pack::MediaPlaylistEntry::of(&at_home, members()));
        let items = vec![Item::MediaPlaylist { id: at_home.id, name: "Welcome".to_owned() }];
        let list = PlaylistFile { name: "Sunday".to_owned(), items };
        let export = Export::plan(Vec::new(), &[], Some(list), |_| None, &bin, lists);
        let mut opened = reopened(&dir.0, &export);
        let came = || ids.into_iter().zip(files.iter().cloned()).collect::<Vec<_>>();
        let filled = |entry: &pack::MediaPlaylistEntry| {
            let mut made = media::Playlist::new("Welcome".to_owned());
            entry.fill(&mut made, came());
            made
        };
        let made = filled(&opened.media_playlists[0]);
        assert_eq!((&made.files, made.seconds, &made.own), (&at_home.files, Some(12), &at_home.own));

        // The folder it follows at home isn't named, and a SoftPresenter from before reads the rest.
        #[derive(serde::Deserialize)]
        struct Before {
            id: Uuid,
            items: Vec<Uuid>,
        }
        let written = serde_json::to_value(&opened.media_playlists[0]).unwrap();
        assert!(written.get("folder").is_none());
        let before: Before = serde_json::from_value(written.clone()).unwrap();
        assert_eq!((before.id, before.items), (at_home.id, ids.to_vec()));

        // One here that plays them otherwise is different, by any of the three.
        let mut here = church(Vec::new(), Vec::new());
        let mut differs = |opened: &Opened, change: &dyn Fn(&mut media::Playlist)| {
            let mut have = at_home.clone();
            change(&mut have);
            here.lists = vec![have];
            !in_english(|| here.look(opened)).lists.is_empty()
        };
        assert!(!differs(&opened, &|_| {}));
        assert!(differs(&opened, &|have| have.seconds = None));
        assert!(differs(&opened, &|have| {
            have.set_off(&files[1], false);
        }));
        assert!(differs(&opened, &|have| {
            have.set_own_seconds(&files[2], None);
        }));

        // A pack from before says nothing of it: the usual time, all on, and never different by it.
        let mut old = written.clone();
        old.as_object_mut().unwrap().remove("settings").unwrap();
        opened.media_playlists = vec![serde_json::from_value(old).unwrap()];
        let made = filled(&opened.media_playlists[0]);
        assert!(made.files == files && made.seconds.is_none() && made.own.is_empty());
        assert!(!differs(&opened, &|have| have.seconds = Some(5)));

        // Times no playlist can have are brought within reach.
        let mut wild = written;
        wild["settings"]["seconds"] = serde_json::json!(0);
        wild["settings"]["items"][ids[0].to_string()]["seconds"] = serde_json::json!(u32::MAX);
        let made = filled(&serde_json::from_value(wild).unwrap());
        assert_eq!((made.seconds, made.own_seconds(&files[0])), (Some(1), Some(media::LONGEST_PICTURE)));
    }
    #[test]
    fn a_video_plays_as_it_did_at_home_and_one_here_keeps_its_own_settings() {
        use sp_model::{VideoEnd, VideoSettings};
        let dir = TestDir::new("look-video-settings");
        let clip = dir.0.join("River.mp4");
        std::fs::write(&clip, vec![7u8; 5000]).unwrap();
        let mut at_home = MediaItem::new("River.mp4".to_owned(), clip.clone());
        at_home.video = VideoSettings { end_action: Some(VideoEnd::Next), starts_at: Some(12.3), ends_at: Some(40.7) };
        at_home.looping = false;
        let items = vec![Item::Media { id: at_home.id, name: "River.mp4".to_owned() }];
        let list = PlaylistFile { name: "Sunday".to_owned(), items };
        let bin = |id: Uuid| (id == at_home.id).then(|| at_home.clone());
        let mut opened = reopened(&dir.0, &Export::plan(Vec::new(), &[], Some(list), |_| None, &bin, |_| None));
        let entry = opened.media_items[0].clone();
        // A video that isn't here comes with them.
        let came = entry.item(clip.clone());
        assert_eq!((came.video.end_action, came.looping), (Some(VideoEnd::Next), false));
        assert!(came.id != at_home.id && entry.plays_as(&came));

        // One here stays as it is, and is told of: the same item, or the same file in the library.
        let media = dir.0.join("library").join("Media");
        std::fs::create_dir_all(&media).unwrap();
        let (ours, elsewhere) = (media.join("ours.mp4"), dir.0.join("elsewhere.mp4"));
        for copy in [&ours, &elsewhere] {
            std::fs::copy(&clip, copy).unwrap();
        }
        let told = |opened: &Opened, have: MediaItem| {
            let mut here = church(Vec::new(), Vec::new());
            (here.media, here.folder) = (vec![have], dir.0.join("library"));
            in_english(|| here.look(opened).told_after(&How::All(Same::Skip)))
        };
        let differs = ["The video River.mp4 starts, ends or repeats differently at home. Yours stays as it is."];
        assert!(told(&opened, at_home.clone()).is_empty());
        for change in [
            VideoSettings { end_action: Some(VideoEnd::Stop), ..at_home.video },
            VideoSettings { starts_at: None, ..at_home.video },
            VideoSettings { ends_at: Some(41.0), ..at_home.video },
        ] {
            assert_eq!(told(&opened, MediaItem { video: change, ..at_home.clone() }), differs);
        }
        let usual = |path: &Path| MediaItem::new("River.mp4".to_owned(), path.to_owned());
        assert_eq!(told(&opened, usual(&ours)), differs);
        // (One from another folder isn't taken for it: the video comes in beside it.)
        assert!(told(&opened, usual(&elsewhere)).is_empty());

        // A SoftPresenter from before reads the rest; a pack from before says nothing of it.
        #[derive(serde::Deserialize)]
        struct Before {
            id: Uuid,
            looping: bool,
        }
        let written = serde_json::to_value(&entry).unwrap();
        let before: Before = serde_json::from_value(written.clone()).unwrap();
        assert_eq!((before.id, before.looping), (at_home.id, false));
        let mut old = written.clone();
        old.as_object_mut().unwrap().remove("video").unwrap();
        opened.media_items = vec![serde_json::from_value(old).unwrap()];
        assert_eq!(opened.media_items[0].item(clip.clone()).video, VideoSettings::default());
        assert!(told(&opened, usual(&ours)).is_empty());

        // Points no video can have are let go.
        for (starts, ends) in [(-5.0, 1e300), (1e300, -5.0), (0.0, 0.0)] {
            let mut wild = written.clone();
            wild["video"]["starts_at"] = serde_json::json!(starts);
            wild["video"]["ends_at"] = serde_json::json!(ends);
            let video = serde_json::from_value::<pack::MediaEntry>(wild).unwrap().item(clip.clone()).video;
            assert_eq!((video.starts_at, video.ends_at), (None, None));
        }
    }
}
