//! What an import of Settings › Song files › Find songs on this computer did, kept to be read
//! again later and to be taken back: the songs that came in and what each came without, what
//! couldn't come in and why, and what of it all can go again. (The import itself and its way back
//! are in `find_songs_cli`, on the app's one Undo.)
//!
//! Each report is a file in the data folder's Imports folder, the newest few kept
//! ([`KEPT`]). It names songs by their titles, so it stays there: neither the log nor a problem
//! report says any of it. A file there is read as anything else on the disk is: held to a size,
//! and nothing in it is taken for a place on the disk; a song is found by its id among the
//! library's own, and goes only while its file is byte for byte what the import wrote.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sp_engine::Show;
use sp_model::carried::LeftKind;
use sp_model::{NoWords, Presentation, ProKind, ProLeftOut, ShowAction, Uuid};
use unicode_segmentation::UnicodeSegmentation;

use crate::file_import::Added;
use crate::home::HomeState;
use crate::i18n::{Language, count, t, tf, tn};
use crate::libraries::Library;
use crate::playlists_in::{self, CameList};
use crate::service::{Item, Service};
use crate::writer::{Guard, Kind, Save};

/// How many reports are kept: the newest ones.
pub const KEPT: usize = 5;
/// The largest report read. One of 50,000 songs is well under it.
const LARGEST: u64 = 64 * 1024 * 1024;
/// How a report is written now; one of a later version isn't read.
const FORMAT: u32 = 1;

/// One import, as it is kept.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Report {
    pub format: u32,
    pub id: Uuid,
    /// When it ended, in seconds since 1970.
    pub when: i64,
    /// Each source, with the songs that came in from it.
    pub from: Vec<(String, usize)>,
    /// Songs left out, the library having them already.
    pub here: usize,
    /// Those of them taken for the library's by the names of their files, which weren't there.
    pub by_name: usize,
    /// Songs found in more than one place, which came in once.
    pub twice: usize,
    pub stopped: bool,
    pub failed: bool,
    pub songs: Vec<Came>,
    /// Songs of the library it put its own version in place of, by id and title (a song pack's).
    pub replaced: Vec<(Uuid, String)>,
    /// The songs that couldn't come in, by title, with why ([`why_id`]).
    pub out: Vec<(String, String)>,
    /// The files that couldn't be read, or were read with a caution: a sentence for each, as it
    /// was said then.
    pub problems: Vec<String>,
    /// What was said of a whole library brought in, a sentence for each, as it was said then.
    pub said: Vec<String>,
    /// The libraries it made, by id, with their names then.
    pub made: Vec<(Uuid, String)>,
    /// Pictures and videos put into the media bin.
    pub pictures: usize,
    pub videos: usize,
    /// The playlists that came in, and how many chosen ones didn't, as it ended before.
    pub lists: Vec<CameList>,
    pub lists_out: usize,
    /// What else the libraries had that didn't come: each kind ([`LeftKind::name`]), how many, and
    /// the first few by name.
    pub behind: Vec<(String, usize, Vec<String>)>,
    /// What was taken back of it.
    pub back: Option<Back>,
}

/// A song that came in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Came {
    pub id: Uuid,
    pub title: String,
    /// The library it went into.
    pub library: Option<Uuid>,
    /// The SHA-256 of its file as the import wrote it: while the file has it, nobody changed the
    /// song.
    pub print: String,
    /// What its document held that doesn't come across, by kind ([`ProKind::name`]), and on how
    /// many slides.
    pub lost: Vec<(String, usize)>,
    /// The pictures and videos it shows that weren't on this computer.
    pub missing: Vec<String>,
    /// How many are shown from where they were, as they couldn't be copied into the library.
    pub not_copied: usize,
    /// Its parts that had a name and no words.
    pub wordless: Vec<String>,
    /// How many of its slides are marked Check.
    pub check: usize,
}

/// What was taken back of an import.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Back {
    pub when: i64,
    /// The songs that went, by id.
    pub taken: Vec<Uuid>,
    pub stayed: Vec<Stayed>,
    /// The playlists that went, and those that stayed, by name.
    pub lists: Vec<String>,
    pub lists_stayed: Vec<String>,
}

/// What came of taking an import back now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Went {
    pub songs: usize,
    /// The songs that are again as they were before the import went over them.
    pub again: usize,
    pub stayed: Vec<Stayed>,
    pub lists: Vec<String>,
    pub lists_stayed: Vec<String>,
    /// Of an import by hand: its songs came off the playlist or out of the library they went into.
    pub off_its_list: bool,
}

/// So many letters of a source's name tell which import it was.
const NAME_MOST: usize = 40;

/// So many songs that stay are named in the notice of an import by hand.
const NAMED: usize = 3;

impl Went {
    /// What the notice says of it: how many went and how many stay. The report names them: a
    /// notice goes into the log.
    pub fn words(&self) -> String {
        self.said((!self.stayed.is_empty()).then(|| stayed_words(self.stayed.len())))
    }

    /// The same of an import by hand, which has no report: the songs that stay are named, each with why,
    /// or counted where they are many (See Songs has them all). Not for the log.
    pub fn words_naming(&self) -> String {
        if self.stayed.len() > NAMED {
            return self.words();
        }
        self.said(self.stayed.iter().map(stays_words))
    }

    fn said(&self, stay: impl IntoIterator<Item = String>) -> String {
        let mut said = Vec::new();
        if self.songs > 0 {
            said.push(back_words(self.songs));
        }
        if self.again > 0 {
            said.push(tn(
                "settings.import_report.as_before",
                self.again as u64,
                "{n} song is as it was before.",
                "{n} songs are as they were before.",
                &[],
            ));
        }
        if !self.lists.is_empty() {
            said.push(playlists_in::back_words(self.lists.len()));
        }
        said.extend(stay);
        if !self.lists_stayed.is_empty() {
            said.push(playlists_in::stay_words(self.lists_stayed.len()));
        }
        if said.is_empty() && self.off_its_list {
            said.push(t("control.undo.undid_import", "Undid the import.").to_owned());
        }
        if said.is_empty() {
            said.push(
                t("settings.import_report.none_left", "None of the import\u{2019}s songs are in the library any more.")
                    .to_owned(),
            );
        }
        said.join(" ")
    }
}

/// A song that stayed, and why.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stayed {
    pub id: Uuid,
    pub title: String,
    pub why: Stays,
}

/// Why taking an import back leaves a song where it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stays {
    /// Somebody changed it since, in the app or in its file.
    Changed,
    /// Its file can't be deleted: what the system says.
    File(String),
    /// It is open in an editor.
    Open,
    OnScreen,
    /// A playlist has it now.
    Playlist(String),
    /// A library it didn't come in with has it now.
    Library(String),
    /// A macro or another slide plays it.
    Played,
    /// The import went over the one that was here, which only the history had, and SoftPresenter was
    /// started again since.
    WentOver,
}

/// The one spelling of why a song couldn't come in that a report keeps.
pub fn why_id(why: NoWords) -> &'static str {
    match why {
        NoWords::Missing => "missing",
        NoWords::Empty => "empty",
        NoWords::TooLong => "too-long",
        NoWords::Letters => "letters",
        NoWords::Unlisted => "unlisted",
        NoWords::Damaged => "damaged",
        NoWords::InCloud => "in-cloud",
    }
}

fn why_words(id: &str) -> &'static str {
    let all = [
        NoWords::Missing,
        NoWords::Empty,
        NoWords::TooLong,
        NoWords::Letters,
        NoWords::Unlisted,
        NoWords::Damaged,
        NoWords::InCloud,
    ];
    match all.into_iter().find(|why| why_id(*why) == id) {
        Some(why) => crate::load::song_pair::no_words(why),
        None => t("settings.import_report.why_unknown", "it couldn\u{2019}t be read"),
    }
}

/// The SHA-256 of a song file's bytes, in hex.
pub fn print_of(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The kinds a song document lost, as a report keeps them. How its words and boxes looked isn't
/// among them: they follow the theme here, in nearly every song.
pub fn lost(left_out: &ProLeftOut) -> Vec<(String, usize)> {
    left_out
        .list()
        .filter(|(kind, _)| !matches!(kind, ProKind::BoxLooks | ProKind::TextLooks))
        .map(|(kind, count)| (kind.name().to_owned(), count))
        .collect()
}

/// Whether a kind is something to look at in the song, not a thing with no place here: slides or
/// boxes past the most a song may have.
fn cut(kind: &str) -> bool {
    [ProKind::SlidesCut, ProKind::BoxesCut].iter().any(|cut| cut.name() == kind)
}

/// What a kind is called in the report: several kinds under one plain name.
fn kind_words(kind: &str) -> &'static str {
    use ProKind as K;
    let Some(kind) = K::ALL.into_iter().find(|have| have.name() == kind) else {
        return t("settings.import_report.kind.unknown", "things SoftPresenter doesn\u{2019}t know");
    };
    match kind {
        K::Cameras => t("settings.import_report.kind.cameras", "live cameras"),
        K::Timers | K::TimerActions => t("settings.import_report.kind.timers", "timers"),
        K::WebPages | K::WebMedia => t("settings.import_report.kind.web", "web pages"),
        K::Sounds => t("settings.import_report.kind.sounds", "sounds"),
        K::MoreVideos | K::NoFile => t("settings.import_report.kind.media", "some pictures and videos"),
        K::InFront | K::Effects | K::Playback => {
            t("settings.import_report.kind.playback", "how pictures and videos are shown or played")
        }
        K::HiddenBoxes
        | K::LinkedBoxes
        | K::MoreReferences
        | K::RepeatedWords
        | K::Shapes
        | K::BoxLooks
        | K::TextLooks => t("settings.import_report.kind.boxes", "shapes and other boxes"),
        K::Builds | K::Transitions | K::Timelines | K::GoesOnByItself => {
            t("settings.import_report.kind.movement", "transitions, movement and timelines")
        }
        K::Chords | K::ChordCharts | K::MusicKeys => {
            t("settings.import_report.kind.chords", "chords and the song\u{2019}s key")
        }
        K::SongNotes | K::SongDetails => t("settings.import_report.kind.notes", "notes and details of the song"),
        K::GroupKeys | K::SlideKeys => t("settings.import_report.kind.keys", "keyboard shortcuts"),
        K::Macros
        | K::Props
        | K::Messages
        | K::Clears
        | K::StageLayouts
        | K::ScreenLooks
        | K::Devices
        | K::Announcements
        | K::OtherActions => {
            t("settings.import_report.kind.actions", "what slides set off: macros, messages, screens, other devices")
        }
        K::SlidesCut | K::BoxesCut => {
            t("settings.import_report.kind.cut", "slides or boxes past the most a song can have")
        }
        K::Unknown => t("settings.import_report.kind.unknown", "things SoftPresenter doesn\u{2019}t know"),
    }
}

/// What a library had that wasn't brought in, each kind ([`LeftKind::name`]) with how many, in one
/// sentence; `None` when there is none.
pub(crate) fn also_there<'a>(kinds: impl Iterator<Item = (&'a str, usize)>) -> Option<String> {
    let mut each: BTreeMap<&'static str, usize> = BTreeMap::new();
    for (kind, all) in kinds {
        *each.entry(behind_words(kind)).or_default() += all;
    }
    let list: Vec<String> = each.into_iter().map(|(kind, all)| format!("{kind} ({})", count(all as u64))).collect();
    (!list.is_empty()).then(|| {
        tf("settings.import_report.behind", "Also there, and not brought in: {list}.", &[("list", &list.join(", "))])
    })
}

/// What a kind of thing a whole library held is called ([`LeftKind::name`]).
fn behind_words(kind: &str) -> &'static str {
    use LeftKind as L;
    let like = |kind: ProKind| kind_words(kind.name());
    match L::ALL.into_iter().find(|have| have.name() == kind).unwrap_or(L::Unknown) {
        L::Bibles => t("settings.import_report.kind.bibles", "Bibles"),
        L::Languages => t("settings.import_report.kind.languages", "words in more languages"),
        L::Looks => t("settings.import_report.kind.looks", "themes, and how slides look"),
        L::Cut => t("settings.import_report.kind.more", "more than can be read at once"),
        L::Cameras => like(ProKind::Cameras),
        L::Timers => like(ProKind::Timers),
        L::WebPages => like(ProKind::WebPages),
        L::Sounds => like(ProKind::Sounds),
        L::Media => like(ProKind::NoFile),
        L::Playback => like(ProKind::Playback),
        L::Boxes => like(ProKind::Shapes),
        L::Movement => like(ProKind::Transitions),
        L::Chords => like(ProKind::Chords),
        L::Notes => like(ProKind::SongNotes),
        L::Shortcuts => like(ProKind::SlideKeys),
        L::Actions => like(ProKind::Macros),
        L::Unknown => like(ProKind::Unknown),
    }
}

/// One part of the report as it is shown: a sentence with its count, and the names behind it,
/// each with what is said of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    pub said: String,
    pub names: Vec<(String, String)>,
    /// Something to look at, not only to know.
    pub care: bool,
}

impl Report {
    /// Whether there may be anything to take back: songs or playlists came in, and no taking back
    /// has yet left none of them.
    pub fn can_go_back(&self) -> bool {
        let came = !self.songs.is_empty() || !self.lists.is_empty() || !self.replaced.is_empty();
        self.back.as_ref().map_or(came, |back| !back.stayed.is_empty() || !back.lists_stayed.is_empty())
    }

    /// When it was, in the language set.
    pub fn day(&self) -> String {
        day(self.when)
    }

    /// Which import it was: what it brought songs from, and when.
    pub fn which(&self) -> String {
        let shown = |name: &String| {
            let mut cut: String = name.graphemes(true).take(NAME_MOST).collect();
            if cut.len() < name.len() {
                cut.push('\u{2026}');
            }
            cut
        };
        let brought = self.from.iter().any(|(_, songs)| *songs > 0);
        let from: Vec<&String> =
            self.from.iter().filter(|(_, songs)| *songs > 0 || !brought).map(|(name, _)| name).collect();
        let more = (from.len() > 2).then(|| "\u{2026}".to_owned());
        let words = from.iter().take(2).copied().map(shown).chain(more).chain([self.day()]);
        words.collect::<Vec<_>>().join(", ")
    }

    /// One line of it: which import, and how many songs came in.
    pub fn line(&self) -> String {
        tn(
            "settings.import_report.line",
            self.songs.len() as u64,
            "{day}: {n} song came in.",
            "{day}: {n} songs came in.",
            &[("day", &self.which())],
        )
    }

    /// The whole report in parts, counts first, in the language set: what was taken back, what came
    /// in, what in it needs a look, what stayed behind and why.
    pub fn parts(&self) -> Vec<Part> {
        let mut parts = Vec::new();
        if let Some(back) = &self.back {
            let taken: HashSet<Uuid> = back.taken.iter().copied().collect();
            parts.push(Part {
                said: tn(
                    "settings.import_report.taken",
                    back.taken.len() as u64,
                    "Taken back on {day}: {n} song.",
                    "Taken back on {day}: {n} songs.",
                    &[("day", &day(back.when))],
                ),
                names: self
                    .songs
                    .iter()
                    .map(|song| (&song.id, &song.title))
                    .chain(self.replaced.iter().map(|(id, title)| (id, title)))
                    .filter(|(id, _)| taken.contains(id))
                    .map(|(_, title)| named(title, ""))
                    .collect(),
                care: false,
            });
            if !back.stayed.is_empty() {
                parts.push(Part {
                    said: stayed_words(back.stayed.len()),
                    names: back.stayed.iter().map(|song| named(&song.title, &song.why.words())).collect(),
                    care: false,
                });
            }
            let went = (&back.lists, playlists_in::back_words(back.lists.len()));
            let stayed = (&back.lists_stayed, playlists_in::stay_words(back.lists_stayed.len()));
            for (lists, said) in [went, stayed].into_iter().filter(|(lists, _)| !lists.is_empty()) {
                let names = lists.iter().map(|name| (name.clone(), String::new())).collect();
                parts.push(Part { said, names, care: false });
            }
        }
        let from: Vec<String> = self.from.iter().filter(|(_, songs)| *songs > 0).map(from_words).collect();
        let mut said =
            tn("settings.import_report.came", self.songs.len() as u64, "{n} song came in.", "{n} songs came in.", &[]);
        if self.pictures + self.videos > 0 {
            said.push(' ');
            said.push_str(&tf(
                "settings.import_report.media",
                "With them into the media bin: pictures {pictures}, videos {videos}.",
                &[("pictures", &count(self.pictures as u64)), ("videos", &count(self.videos as u64))],
            ));
        }
        if from.len() > 1 {
            said.push(' ');
            said.push_str(&tf("settings.import_report.from", "From: {list}.", &[("list", &from.join(", "))]));
        }
        parts.push(Part { said, names: self.songs.iter().map(|song| named(&song.title, "")).collect(), care: false });
        parts.extend(playlists_in::parts(&self.lists));
        for said in &self.said {
            parts.push(Part { said: said.clone(), names: Vec::new(), care: true });
        }
        let look: Vec<(String, String)> = self
            .songs
            .iter()
            .filter_map(|song| {
                let why = song.to_look_at();
                (!why.is_empty()).then(|| named(&song.title, &why.join("; ")))
            })
            .collect();
        if !look.is_empty() {
            parts.push(Part {
                said: tn(
                    "settings.import_report.look",
                    look.len() as u64,
                    "{n} song came in, but not all of it. Look at it before you use it.",
                    "{n} songs came in, but not all of them. Look at them before you use them.",
                    &[],
                ),
                names: look,
                care: true,
            });
        }
        if let Some(part) = self.left_behind() {
            parts.push(part);
        }
        if let Some(said) = also_there(self.behind.iter().map(|(kind, all, _)| (kind.as_str(), *all))) {
            let names = self.behind.iter();
            let names = names
                .flat_map(|(kind, _, some)| some.iter().map(move |name| named(name, behind_words(kind))))
                .collect();
            parts.push(Part { said, names, care: false });
        }
        if !self.out.is_empty() {
            parts.push(Part {
                said: tn(
                    "settings.import_report.out",
                    self.out.len() as u64,
                    "{n} song could not come in.",
                    "{n} songs could not come in.",
                    &[],
                ),
                names: self.out.iter().map(|(title, why)| named(title, why_words(why))).collect(),
                care: true,
            });
        }
        if !self.problems.is_empty() {
            parts.push(Part {
                said: tn(
                    "settings.import_report.files",
                    self.problems.len() as u64,
                    "{n} file had a problem.",
                    "{n} files had a problem.",
                    &[],
                ),
                names: self.problems.iter().map(|said| (said.clone(), String::new())).collect(),
                care: true,
            });
        }
        let alone = |said: String, care: bool| Part { said, names: Vec::new(), care };
        if self.here > 0 {
            parts.push(alone(crate::find_songs::here_words(self.here), false));
        }
        if self.by_name > 0 {
            parts.push(alone(crate::find_songs::by_name_words(self.by_name), true));
        }
        if self.twice > 0 {
            parts.push(alone(crate::find_songs::twice_words(self.twice), false));
        }
        if self.stopped {
            parts.push(alone(crate::find_songs::stopped_words().to_owned(), true));
        }
        if self.failed {
            parts.push(alone(crate::find_songs::import_failed_words().to_owned(), true));
        }
        if self.lists_out > 0 {
            parts.push(alone(playlists_in::out_words(self.lists_out), true));
        }
        parts
    }

    /// What the songs' documents held that has no place here: each kind with how many songs had
    /// it, the most first, and each song with its kinds.
    fn left_behind(&self) -> Option<Part> {
        let mut kinds: BTreeMap<&'static str, usize> = BTreeMap::new();
        let mut names = Vec::new();
        for song in self.songs.iter() {
            let mut its: Vec<&'static str> =
                song.lost.iter().filter(|(kind, _)| !cut(kind)).map(|(kind, _)| kind_words(kind)).collect();
            its.sort_unstable();
            its.dedup();
            if its.is_empty() {
                continue;
            }
            its.iter().for_each(|kind| *kinds.entry(*kind).or_default() += 1);
            names.push(named(&song.title, &its.join(", ")));
        }
        if names.is_empty() {
            return None;
        }
        let mut kinds: Vec<(&str, usize)> = kinds.into_iter().collect();
        kinds.sort_by_key(|(_, songs)| std::cmp::Reverse(*songs));
        let list: Vec<String> =
            kinds.iter().map(|(kind, songs)| format!("{kind} ({})", count(*songs as u64))).collect();
        Some(Part {
            said: tn(
                "settings.import_report.left_behind",
                names.len() as u64,
                "{n} song had something SoftPresenter has no place for, which stayed behind: {list}.",
                "{n} songs had something SoftPresenter has no place for, which stayed behind: {list}.",
                &[("list", &list.join(", "))],
            ),
            names,
            care: false,
        })
    }

    /// The report as lines of text: each part, and with `names` the names under it.
    pub fn text(&self, names: bool) -> String {
        let mut text = self.line();
        for part in self.parts() {
            text.push_str(&format!("\n{}", part.said));
            for (title, note) in part.names.iter().filter(|_| names) {
                text.push_str(&format!("\n  {title}"));
                if !note.is_empty() {
                    text.push_str(&format!("  \u{2014}  {note}"));
                }
            }
        }
        text
    }

    /// Notes what was taken back now: those that went before stay among them, and those that stay
    /// are the ones of this time.
    pub fn taken_back(&mut self, when: i64, taken: &[Uuid], stayed: Vec<Stayed>) {
        let Back { taken: mut all, lists, lists_stayed, .. } = self.back.take().unwrap_or_default();
        let had: HashSet<Uuid> = all.iter().copied().collect();
        all.extend(taken.iter().filter(|id| !had.contains(*id)));
        self.back = Some(Back { when, taken: all, stayed, lists, lists_stayed });
    }

    /// Notes the playlists that went with them, and those that stay now.
    pub fn lists_taken_back(&mut self, went: Vec<String>, stayed: Vec<String>) {
        let back = self.back.get_or_insert_default();
        back.lists.extend(went);
        back.lists_stayed = stayed;
    }

    /// Notes that these, said to be taken back, stay after all.
    pub fn stayed_after_all(&mut self, stayed: &[Stayed]) {
        let Some(back) = &mut self.back else { return };
        let ids: HashSet<Uuid> = stayed.iter().map(|song| song.id).collect();
        back.taken.retain(|id| !ids.contains(id));
        back.stayed.retain(|song| !ids.contains(&song.id));
        back.stayed.extend_from_slice(stayed);
    }

    /// Notes that these are in the library again (Redo).
    pub fn put_back(&mut self, songs: &[Uuid]) {
        let songs: HashSet<Uuid> = songs.iter().copied().collect();
        if let Some(back) = &mut self.back {
            back.taken.retain(|id| !songs.contains(id));
            back.lists.clear();
            if back.taken.is_empty() {
                self.back = None;
            }
        }
    }
}

impl Came {
    /// What to look at in it, each in a few words.
    pub(crate) fn to_look_at(&self) -> Vec<String> {
        let mut why = Vec::new();
        if !self.missing.is_empty() {
            why.push(tf(
                "settings.import_report.missing",
                "not on this computer: {list}",
                &[("list", &self.missing.join(", "))],
            ));
        }
        if self.not_copied > 0 {
            why.push(tn(
                "settings.import_report.not_copied",
                self.not_copied as u64,
                "{n} picture or video is shown from where it was, not copied",
                "{n} pictures or videos are shown from where they were, not copied",
                &[],
            ));
        }
        if self.check > 0 {
            why.push(tn(
                "settings.import_report.check",
                self.check as u64,
                "{n} slide is marked Check",
                "{n} slides are marked Check",
                &[],
            ));
        }
        if !self.wordless.is_empty() {
            why.push(tf(
                "settings.import_report.wordless",
                "parts without words: {list}",
                &[("list", &self.wordless.join(", "))],
            ));
        }
        why.extend(self.lost.iter().find(|(kind, _)| cut(kind)).map(|(kind, _)| kind_words(kind).to_owned()));
        why
    }
}

impl Stays {
    pub fn words(&self) -> String {
        match self {
            Stays::Changed => t("settings.import_report.stays.changed", "changed since").to_owned(),
            Stays::File(error) => tf(
                "settings.import_report.stays.file",
                "its file can\u{2019}t be deleted ({error})",
                &[("error", error)],
            ),
            Stays::Open => t("settings.import_report.stays.open", "open in an editor").to_owned(),
            Stays::OnScreen => t("settings.import_report.stays.on_screen", "on the screens").to_owned(),
            Stays::Playlist(name) => {
                tf("settings.import_report.stays.playlist", "in the playlist {name}", &[("name", name)])
            }
            Stays::Library(name) => {
                tf("settings.import_report.stays.library", "in the library {name}", &[("name", name)])
            }
            Stays::Played => t("settings.import_report.stays.played", "a macro or another slide plays it").to_owned(),
            Stays::WentOver => t(
                "settings.import_report.stays.went_over",
                "it took the place of the one here, which is in the backup folder in the library\u{2019}s folder",
            )
            .to_owned(),
        }
    }
}

/// That a song of an import stays, by its title, and why.
pub fn stays_words(song: &Stayed) -> String {
    tf(
        "notices.undo.import_stays_one",
        "{title} stays in your library: {why}.",
        &[("title", &crate::load::song_pair::title_words(&song.title)), ("why", &song.why.words())],
    )
}

/// How many songs stay when an import is taken back.
fn stayed_words(songs: usize) -> String {
    tn(
        "settings.import_report.stayed",
        songs as u64,
        "{n} song stays: it was changed, put in a playlist or another library, or is in use.",
        "{n} songs stay: they were changed, put in a playlist or another library, or are in use.",
        &[],
    )
}

/// How many songs an import taken back took with it.
fn back_words(taken: usize) -> String {
    tn(
        "settings.import_report.back",
        taken as u64,
        "{n} song of the import was taken back.",
        "{n} songs of the import were taken back.",
        &[],
    )
}

fn named(title: &str, note: &str) -> (String, String) {
    (crate::load::song_pair::title_words(title), note.to_owned())
}

fn from_words((name, songs): &(String, usize)) -> String {
    tf("settings.find.came_from", "{name} ({n})", &[("name", name), ("n", &count(*songs as u64))])
}

pub(crate) fn day(when: i64) -> String {
    crate::when::local_at(when).map_or_else(String::new, |at| {
        crate::when::written(t("settings.import_report.day_format", "%-d %B %Y, %-I:%M %p"), &at)
    })
}

/// The Imports folder, in the data folder.
pub fn folder() -> Option<PathBuf> {
    Some(crate::bible_store::data_dir()?.join("Imports"))
}

fn file_name(report: &Report) -> String {
    format!("{:012}-{}.json", report.when.max(0), report.id)
}

/// The id in the name of a report's file; `None` for any other file.
fn id_in(name: &str) -> Option<Uuid> {
    let (when, id) = name.strip_suffix(".json")?.split_once('-')?;
    (when.len() == 12 && when.bytes().all(|byte| byte.is_ascii_digit())).then(|| Uuid::parse_str(id).ok()).flatten()
}

/// The reports kept in `folder`, by their files, the newest first.
fn files(folder: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter(|entry| entry.file_name().to_str().and_then(id_in).is_some())
        .map(|entry| entry.path())
        .collect();
    files.sort_unstable_by(|a, b| b.file_name().cmp(&a.file_name()));
    files
}

fn read(file: &Path) -> Option<Report> {
    if std::fs::metadata(file).ok()?.len() > LARGEST {
        return None;
    }
    let report: Report = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    (report.format == FORMAT).then_some(report)
}

/// The report at this place, 1 the newest; and how many are kept. One that waits to be written counts as
/// the others do: without it, the import before it would be taken for the newest. Reads the disk.
pub fn at(folder: &Path, number: usize) -> (Option<Report>, usize) {
    at_by(folder, number, files)
}

fn at_by(folder: &Path, number: usize, in_files: impl FnOnce(&Path) -> Vec<PathBuf>) -> (Option<Report>, usize) {
    // Those that wait first: one written meanwhile is in both, and otherwise it would be in neither.
    let mut files: Vec<PathBuf> =
        not_written().iter().map(|(path, _)| path.clone()).filter(|path| path.parent() == Some(folder)).collect();
    files.extend(in_files(folder));
    files.sort_unstable_by(|a, b| b.file_name().cmp(&a.file_name()));
    files.dedup();
    // (Once it is written, the oldest goes.)
    files.truncate(KEPT);
    let report =
        number.checked_sub(1).and_then(|at| files.get(at)).and_then(|file| waiting(file).or_else(|| read(file)));
    (report, files.len())
}

/// The report of this id, one that waits to be written too. Reads the disk.
pub fn by_id(folder: &Path, id: Uuid) -> Option<Report> {
    let waits = |(path, report): &&(PathBuf, Report)| report.id == id && path.parent() == Some(folder);
    let waiting = not_written().iter().find(waits).map(|(_, report)| report.clone());
    waiting.or_else(|| in_its_file(folder, id))
}

fn in_its_file(folder: &Path, id: Uuid) -> Option<Report> {
    let is_it = |file: &PathBuf| file.file_name().and_then(|name| name.to_str()).and_then(id_in) == Some(id);
    files(folder).iter().find(|file| is_it(file)).and_then(|file| read(file))
}

/// Writes a new report, and takes away the oldest past [`KEPT`]. Writes to the disk.
#[cfg(test)]
pub fn keep(folder: &Path, report: &Report) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    write(folder, report)?;
    after_save(&folder.join(file_name(report)));
    Ok(())
}

fn bytes(report: &Report) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec(&Report { format: FORMAT, ..report.clone() })
}

fn write(folder: &Path, report: &Report) -> std::io::Result<()> {
    let bytes = bytes(report).map_err(std::io::Error::other)?;
    crate::whole_file::replace_note(&folder.join(file_name(report)), &bytes)
}

/// The reports not in their files yet, by these: one is written again from here when its save failed,
/// with what was changed in it meanwhile ([`change`]).
static NOT_WRITTEN: Mutex<Vec<(PathBuf, Report)>> = Mutex::new(Vec::new());

fn not_written() -> std::sync::MutexGuard<'static, Vec<(PathBuf, Report)>> {
    NOT_WRITTEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The report that waits to be written to this file.
fn waiting(file: &Path) -> Option<Report> {
    not_written().iter().find(|(path, _)| path == file).map(|(_, report)| report.clone())
}

/// A new report's save, for the library's writer; `finish` puts in what is known only once the songs
/// are written, on its thread. [`after_save`] comes after it.
pub fn to_save(folder: &Path, report: Report, finish: impl FnOnce(&mut Report) + Send + 'static) -> Save {
    let file = folder.join(file_name(&report));
    let path = file.clone();
    save(file, move || {
        let mut report = report;
        finish(&mut report);
        // A report has no value that JSON cannot hold, so this cannot fail.
        let bytes = bytes(&report).unwrap_or_default();
        not_written().push((path, report));
        bytes
    })
}

/// The save of a report whose last one failed, as the report is when it is written. `None`: it is in its
/// file.
pub fn save_again(file: &Path) -> Option<Save> {
    let (path, now) = (file.to_path_buf(), waiting(file)?);
    Some(save(path.clone(), move || bytes(&waiting(&path).unwrap_or(now)).unwrap_or_default()))
}

fn save(file: PathBuf, content: impl FnOnce() -> Vec<u8> + Send + 'static) -> Save {
    let mut save = Save::new(file, Kind::ImportReport, Guard::Any, content);
    save.make_folder = true;
    // Not a change of the user's own.
    save.import = true;
    save
}

/// After a report's save, on the same thread: once it is in its `file`, the oldest past [`KEPT`] go.
pub fn after_save(file: &Path) {
    if !file.is_file() {
        return;
    }
    not_written().retain(|(path, _)| path != file);
    for old in file.parent().map(files).unwrap_or_default().iter().skip(KEPT) {
        let _ = std::fs::remove_file(old);
    }
}

/// Whether this is a report's file, by its name.
pub fn is_a_report(file: &Path) -> bool {
    file.file_name().and_then(|name| name.to_str()).and_then(id_in).is_some()
}

/// What a report's file is called in the notices.
pub fn its_name() -> &'static str {
    t("settings.import_report.its_name", "The report of the import")
}

/// What the window says when a report couldn't be written.
pub fn not_saved(error: &std::io::Error) -> String {
    tf(
        "settings.import_report.not_kept",
        "The report of the import could not be saved: {error}",
        &[("error", &crate::notices::write_problem(error))],
    )
}

/// Changes the report of this id as it is kept, or as it waits to be. One no longer kept stays gone.
/// Writes to the disk.
pub fn change(folder: &Path, id: Uuid, change: impl FnOnce(&mut Report)) -> std::io::Result<()> {
    let waits = |(path, report): &&mut (PathBuf, Report)| report.id == id && path.parent() == Some(folder);
    if let Some((_, report)) = not_written().iter_mut().find(waits) {
        change(report);
        return Ok(());
    }
    let Some(mut report) = in_its_file(folder, id) else { return Ok(()) };
    change(&mut report);
    write(folder, &report)
}

/// The songs of an import and the libraries it put them in, for the app's one Undo to take out and
/// put back.
#[derive(Clone, Debug, PartialEq)]
pub struct Whole {
    pub report: Uuid,
    pub songs: Vec<WholeSong>,
    /// The songs here that it put its own version in place of.
    pub replaced: Vec<Replaced>,
    /// The libraries it put songs into, each with the songs' keys; empty of any other song.
    pub libraries: Vec<IntoLibrary>,
    /// The playlists it made that nobody has changed.
    pub lists: Vec<Service>,
    /// Of an import by hand, which has no report: the playlist's items or the library's songs it added,
    /// new ones and ones that were here. [`Added::AllSongs`] where it added to neither.
    pub by_hand: Option<Box<Added>>,
    /// Of an import by hand that Undo took back, for Redo to put back what went: all of it, with what
    /// stayed. The next Undo is of that again.
    pub all: Option<Box<Whole>>,
}

/// A song of an import, as it was brought in.
#[derive(Clone, Debug, PartialEq)]
pub struct WholeSong {
    /// Its place among the app's songs.
    pub at: usize,
    pub was: Arc<Presentation>,
    /// The print the import wrote its file with ([`Came::print`]), where the file was looked at and
    /// found to have it still; else empty.
    pub print: String,
}

/// A song that was here and got the import's version.
#[derive(Clone, Debug, PartialEq)]
pub struct Replaced {
    pub at: usize,
    pub was: Arc<Presentation>,
    /// As the import put it in.
    pub now: Arc<Presentation>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IntoLibrary {
    pub id: Uuid,
    pub name: String,
    /// The import made it, so it goes once nothing is left in it.
    pub made: bool,
    pub songs: Vec<String>,
    /// Songs of the import it still lists that the app hasn't got any more: a try before to take the
    /// import back was cut short. They leave it with the others, and never come back.
    pub gone: Vec<String>,
}

impl Whole {
    /// The songs a report names that are in the library, with their libraries as they are now. (What it
    /// put its own version in place of only the import itself knows.)
    pub fn of(report: &Report, songs: Vec<WholeSong>, state: &HomeState) -> Whole {
        let ids: HashMap<Uuid, Option<Uuid>> = report.songs.iter().map(|song| (song.id, song.library)).collect();
        let into: HashSet<Uuid> = report.songs.iter().filter_map(|song| song.library).collect();
        let mut libraries: Vec<IntoLibrary> = state
            .libraries
            .iter()
            .filter(|library| into.contains(&library.id))
            .map(|library| IntoLibrary {
                id: library.id,
                name: library.name.clone(),
                // Renamed since, it is the church's own.
                made: report.made.iter().any(|(id, name)| *id == library.id && *name == library.name),
                songs: Vec::new(),
                gone: Vec::new(),
            })
            .collect();
        let places: HashMap<Uuid, usize> = libraries.iter().enumerate().map(|(at, library)| (library.id, at)).collect();
        for song in &songs {
            let into = ids.get(&song.was.id).copied().flatten().and_then(|id| places.get(&id));
            let (Some(into), Some(key)) = (into, state.song_keys.get(song.at)) else { continue };
            libraries[*into].songs.push(key.clone());
        }
        let has: HashSet<&str> = state.song_keys.iter().map(String::as_str).collect();
        for song in &report.songs {
            let Some(into) = song.library.and_then(|id| places.get(&id)) else { continue };
            let key = song.id.to_string();
            if !has.contains(key.as_str()) {
                libraries[*into].gone.push(key);
            }
        }
        let lists = playlists_in::of_import(&state.services, report.id);
        Whole { report: report.id, songs, replaced: Vec::new(), libraries, lists, by_hand: None, all: None }
    }

    /// An import by hand: the new songs it brought, as they came, and the step it left (`added`).
    pub fn by_hand(songs: Vec<WholeSong>, added: Added) -> Whole {
        Whole {
            report: Uuid::new_v4(),
            songs,
            replaced: Vec::new(),
            libraries: Vec::new(),
            lists: Vec::new(),
            by_hand: Some(Box::new(added)),
            all: None,
        }
    }

    /// The same import with only the songs at these places: those that went, for Redo.
    pub fn only(&self, songs: &[usize], state: &HomeState) -> Whole {
        let places: HashSet<usize> = songs.iter().copied().collect();
        let keys: HashSet<&str> = songs.iter().filter_map(|at| state.song_keys.get(*at)).map(String::as_str).collect();
        let mut only = self.clone();
        only.songs.retain(|song| places.contains(&song.at));
        only.libraries.iter_mut().for_each(|library| library.songs.retain(|key| keys.contains(key.as_str())));
        only
    }

    /// Takes its songs out of the libraries they came into; a library the import made goes once
    /// nothing is left in it.
    pub fn out_of_libraries(&self, state: &mut HomeState) {
        for into in &self.libraries {
            let Some(at) = state.libraries.iter().position(|have| have.id == into.id) else { continue };
            let keys: HashSet<&String> = into.songs.iter().chain(&into.gone).collect();
            state.libraries[at].songs.retain(|key| !keys.contains(key));
            if into.made && state.libraries[at].songs.is_empty() && state.libraries[at].name == into.name {
                state.libraries.remove(at);
                if state.library_shown == Some(into.id) {
                    state.library_shown = None;
                }
            }
            state.libraries_changed = true;
        }
    }

    /// Puts its songs into their libraries again, each made again if it went with them; one the
    /// church had already and has deleted since stays gone.
    pub fn put_in_libraries(&self, state: &mut HomeState) {
        for into in self.libraries.iter().filter(|into| !into.songs.is_empty()) {
            let at = match state.libraries.iter().position(|have| have.id == into.id) {
                Some(at) => at,
                None if into.made => {
                    let library = Library { id: into.id, name: into.name.clone(), songs: Vec::new() };
                    state.libraries.push(library);
                    state.libraries.len() - 1
                }
                None => continue,
            };
            let library = &mut state.libraries[at];
            let has: HashSet<String> = library.songs.iter().cloned().collect();
            library.songs.extend(into.songs.iter().filter(|key| !has.contains(*key)).cloned());
            state.libraries_changed = true;
        }
    }

    /// Takes the songs being deleted for good out of it; whether any is left.
    pub fn forget(&mut self, gone: impl Fn(usize) -> bool, named: impl Fn(&str) -> bool) -> bool {
        self.songs.retain(|song| !gone(song.at));
        self.replaced.retain(|song| !gone(song.at));
        self.libraries.iter_mut().for_each(|library| library.songs.retain(|key| !named(key)));
        !self.songs.is_empty() || !self.lists.is_empty() || !self.replaced.is_empty()
    }

    /// Which of the songs it went over can be as they were again, and which stay as they are, each with
    /// why, as [`Whole::judge`] tells it of the songs that came: changed since, on the screens or open.
    pub fn judge_replaced(
        &self,
        show: &Show,
        state: &HomeState,
        announced: Option<usize>,
        changed: impl Fn(usize) -> bool,
    ) -> (Vec<Replaced>, Vec<(usize, Stays)>) {
        let (mut again, mut stay) = (Vec::new(), Vec::new());
        for song in self.replaced.iter().filter(|song| !state.removed_songs.contains(&song.at)) {
            let Some(now) = show.presentations().get(song.at) else { continue };
            if **now == *song.was {
                continue;
            }
            let up = [show.live().map(|live| live.presentation), announced].contains(&Some(song.at));
            if **now != *song.now || changed(song.at) {
                stay.push((song.at, Stays::Changed));
            } else if up {
                stay.push((song.at, Stays::OnScreen));
            } else if state.update_waits(song.at) {
                stay.push((song.at, Stays::Open));
            } else {
                again.push(song.clone());
            }
        }
        (again, stay)
    }

    /// What of it can go now, and what stays, each with why: a song goes only while it is as it
    /// came in, in no playlist (but one of the import's that goes too) nor library but the one it
    /// came into, not on the screens, open nowhere and played by nothing. `changed`: what the app knows of a song's file or waiting
    /// saves; `announced`: the song on the Announcements layer. Songs no longer in the library are
    /// in neither.
    pub fn judge(
        &self,
        show: &Show,
        state: &HomeState,
        announced: Option<usize>,
        changed: impl Fn(usize) -> bool,
    ) -> (Vec<usize>, Vec<(usize, Stays)>) {
        self.judged(show, state, announced, changed, false)
    }

    /// The songs of an import by hand that stay whether or not it can come off the playlist or out of the
    /// library it went into, each with why: they keep their place there.
    pub fn stay_anyway(
        &self,
        show: &Show,
        state: &HomeState,
        announced: Option<usize>,
        changed: impl Fn(usize) -> bool,
    ) -> Vec<(usize, Stays)> {
        self.judged(show, state, announced, changed, true).1
    }

    /// `off`: as if it was off the playlist or out of the library an import by hand went into.
    fn judged(
        &self,
        show: &Show,
        state: &HomeState,
        announced: Option<usize>,
        changed: impl Fn(usize) -> bool,
        off: bool,
    ) -> (Vec<usize>, Vec<(usize, Stays)>) {
        let songs = show.presentations();
        let finder = crate::studio::SongFinder::new(show, state);
        let went_into = self.by_hand.as_deref().filter(|_| off);
        let mut but = playlists_in::that_go(&state.services, &self.lists);
        if let Some(Added::Playlist(items)) = went_into {
            but.push(items.playlist);
        }
        let (playlists, titles) = in_playlists(&finder, state, &but);
        let played = played(show, state, &finder);
        let mut own: HashMap<&str, HashSet<Uuid>> = HashMap::new();
        for library in &self.libraries {
            for key in &library.songs {
                own.entry(key.as_str()).or_default().insert(library.id);
            }
        }
        if let Some(Added::Library { id, songs }) = went_into {
            for key in songs {
                own.entry(key.as_str()).or_default().insert(*id);
            }
        }
        let mut others: HashMap<&str, &str> = HashMap::new();
        for library in &state.libraries {
            for key in &library.songs {
                if !own.get(key.as_str()).is_some_and(|own| own.contains(&library.id)) {
                    others.entry(key.as_str()).or_insert(library.name.as_str());
                }
            }
        }
        let removed: HashSet<usize> = state.removed_songs.iter().copied().collect();
        let on_screen = show.live().map(|live| live.presentation);
        let announcing = match &state.announcement_live {
            Some((crate::announcements::Announce::Song(song), _)) => Some(*song),
            _ => None,
        };
        let (mut go, mut stay) = (Vec::new(), Vec::new());
        for song in self.songs.iter().filter(|song| !removed.contains(&song.at)) {
            let (Some(now), Some(key)) = (songs.get(song.at), state.song_keys.get(song.at)) else { continue };
            let up = [on_screen, announced, announcing].contains(&Some(song.at));
            let why = if !(Arc::ptr_eq(now, &song.was) || **now == *song.was) || changed(song.at) {
                Some(Stays::Changed)
            } else if up {
                Some(Stays::OnScreen)
            } else if state.update_waits(song.at) {
                Some(Stays::Open)
            } else if let Some(name) =
                playlists.get(&song.at).copied().or_else(|| titles.get(now.title.as_str()).copied())
            {
                Some(Stays::Playlist(name.to_owned()))
            } else if let Some(name) = others.get(key.as_str()) {
                Some(Stays::Library((*name).to_owned()))
            } else {
                played.contains(&song.at).then_some(Stays::Played)
            };
            match why {
                Some(why) => stay.push((song.at, why)),
                None => go.push(song.at),
            }
        }
        (go, stay)
    }
}

/// The songs playlists have, each with the first playlist's name; and the titles of items saved
/// under a title alone, which may mean any song of that title. Playlists at the places `but` are
/// passed over.
fn in_playlists<'a>(
    finder: &crate::studio::SongFinder<'_>,
    state: &'a HomeState,
    but: &[usize],
) -> (HashMap<usize, &'a str>, HashMap<&'a str, &'a str>) {
    let (mut songs, mut titles) = (HashMap::new(), HashMap::new());
    for (_, playlist) in state.services.list.iter().enumerate().filter(|(at, _)| !but.contains(at)) {
        for item in &playlist.items {
            let Item::Song { key, .. } = item else { continue };
            if let Some(at) = finder.find(key) {
                songs.entry(at).or_insert(playlist.name.as_str());
            }
            if let Some(title) = key.strip_prefix("title:") {
                titles.entry(title).or_insert(playlist.name.as_str());
            }
        }
    }
    (songs, titles)
}

/// The songs a macro or a slide's own actions go to, or play on the Announcements layer.
fn played(show: &Show, state: &HomeState, finder: &crate::studio::SongFinder<'_>) -> HashSet<usize> {
    let songs = show.presentations().iter().enumerate().filter(|(at, _)| finder.lists(*at));
    let slides = songs.flat_map(|(_, song)| song.slides()).flat_map(|(_, slide)| &slide.actions);
    let macros = state.macros.iter().flat_map(|one| &one.actions);
    slides
        .chain(macros)
        .filter_map(|action| match action {
            ShowAction::Song { key } | ShowAction::Announce { what: sp_model::Announced::Song { key } } => {
                finder.find(key)
            }
            _ => None,
        })
        .collect()
}

/// The last import as the card in Settings shows it: its report, read once, and what of it is open.
#[derive(Clone, Debug, Default)]
pub struct Last {
    /// The app was asked for it.
    pub asked: bool,
    pub report: Option<Report>,
    /// Its line and its parts, worked out when it or the language changes, not each time it is
    /// drawn.
    words: Option<(Language, String, Vec<Part>)>,
    pub open: bool,
    /// The part whose names are listed.
    pub names: Option<usize>,
    /// Its songs are being looked at, to take it back.
    pub going_back: bool,
}

impl Last {
    pub fn set(&mut self, report: Option<Report>) {
        *self = Last { asked: true, report, open: self.open, going_back: self.going_back, ..Last::default() };
    }

    /// The same change as the report kept got, if it is this one.
    pub fn change(&mut self, id: Uuid, change: impl FnOnce(&mut Report)) {
        if let Some(report) = self.report.as_mut().filter(|report| report.id == id) {
            change(report);
            (self.words, self.names) = (None, None);
        }
    }

    /// Its line and its parts, in the language set.
    pub fn words(&mut self) -> Option<(&str, &[Part])> {
        let report = self.report.as_ref()?;
        let now = crate::i18n::current();
        if self.words.as_ref().is_none_or(|(language, ..)| *language != now) {
            self.words = Some((now, report.line(), report.parts()));
        }
        self.words.as_ref().map(|(_, line, parts)| (line.as_str(), parts.as_slice()))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::find_songs::tests::Tree;
    use crate::i18n::with_language;

    /// A song the import went over is as it was again, unless somebody changed it since or it is on the
    /// screens; the report names those that stay, and is kept with them.
    #[test]
    fn a_song_an_import_went_over_goes_back_to_what_it_was() {
        let (mut show, state, mut whole) = library();
        let was = Arc::new(sp_model::parse_song_text("Before", "Another line\n"));
        let now = show.presentations()[0].clone();
        whole.replaced = vec![Replaced { at: 0, was: was.clone(), now }];
        let judged = |show: &Show, changed: bool| whole.judge_replaced(show, &state, None, |_| changed);
        let (again, stay) = judged(&show, false);
        assert!(stay.is_empty() && again.len() == 1 && again[0].was == was);
        assert_eq!(judged(&show, true), (Vec::new(), vec![(0, Stays::Changed)]));
        assert_eq!(whole.judge_replaced(&show, &state, Some(0), |_| false).1, [(0, Stays::OnScreen)]);
        show.put_presentation(0, Arc::new(sp_model::parse_song_text("Before", "A third\n")));
        assert_eq!(judged(&show, false).1, [(0, Stays::Changed)]);
        show.put_presentation(0, was.clone());
        assert_eq!(judged(&show, false), (Vec::new(), Vec::new()), "it is already");
        let report = Report { replaced: vec![(was.id, "Before".to_owned())], ..Report::default() };
        assert!(report.can_go_back());
        let read: Report = serde_json::from_str("{\"format\":1}").expect("a report from before");
        assert!(read.replaced.is_empty());
    }

    /// Five songs of an import, in the library it made (Youth), and one there before.
    fn library() -> (Show, HomeState, Whole) {
        let songs: Vec<Arc<Presentation>> = ["Before", "Harbour", "Lantern", "Morning", "River", "Valley"]
            .map(|title| Arc::new(sp_model::parse_song_text(title, "[Verse 1]\nOne\n\n[Verse 2]\nTwo\n")))
            .to_vec();
        let mut state =
            HomeState { song_keys: songs.iter().map(|song| song.id.to_string()).collect(), ..HomeState::default() };
        let mut youth = Library::new("Youth".to_owned());
        youth.songs = state.song_keys[1..].to_vec();
        let whole = Whole {
            report: Uuid::new_v4(),
            songs: (1..songs.len()).map(|at| WholeSong { at, was: songs[at].clone(), print: String::new() }).collect(),
            replaced: Vec::new(),
            libraries: vec![IntoLibrary {
                id: youth.id,
                name: youth.name.clone(),
                made: true,
                songs: youth.songs.clone(),
                gone: Vec::new(),
            }],
            lists: Vec::new(),
            by_hand: None,
            all: None,
        };
        state.libraries = vec![youth];
        (Show::new(songs), state, whole)
    }

    fn judge(show: &Show, state: &HomeState, whole: &Whole) -> (Vec<usize>, Vec<(usize, Stays)>) {
        whole.judge(show, state, None, |_| false)
    }

    #[test]
    fn everything_an_import_brought_goes_while_nobody_touched_it() {
        let (show, state, whole) = library();
        assert_eq!(judge(&show, &state, &whole), (vec![1, 2, 3, 4, 5], Vec::new()), "and never the one before it");
    }

    #[test]
    fn a_song_changed_since_stays_and_one_changed_back_goes() {
        let (mut show, state, whole) = library();
        let changed = Presentation { title: "Harbour Lights".to_owned(), ..(*whole.songs[0].was).clone() };
        show.replace_presentation(1, Arc::new(changed));
        // The same song made anew: as it came.
        show.replace_presentation(2, Arc::new((*whole.songs[1].was).clone()));
        // Its file, or a save waiting, says otherwise.
        let (go, stay) = whole.judge(&show, &state, None, |at| at == 4);
        assert_eq!((go, stay), (vec![2, 3, 5], vec![(1, Stays::Changed), (4, Stays::Changed)]));
    }

    #[test]
    fn a_song_in_a_playlist_or_another_library_stays_and_says_which() {
        let (show, mut state, whole) = library();
        state.services.list[0].name = "Sunday".to_owned();
        state.services.list[0].items.push(Item::song(state.song_keys[1].clone(), "Harbour"));
        // An item saved under a title alone may mean the song of that title.
        state.services.list[0].items.push(Item::song("title:Lantern", "Lantern"));
        let mut hymns = Library::new("Hymns".to_owned());
        hymns.songs.push(state.song_keys[3].clone());
        state.libraries.push(hymns);
        let (go, stay) = judge(&show, &state, &whole);
        assert_eq!(go, [4, 5]);
        let sunday = || Stays::Playlist("Sunday".to_owned());
        assert_eq!(stay, [(1, sunday()), (2, sunday()), (3, Stays::Library("Hymns".to_owned()))]);
    }

    /// A song of an import by hand that stays for another reason than the playlist or library the import
    /// went into is told beforehand, so that it keeps its place there.
    #[test]
    fn what_stays_anyway_is_told_apart_from_what_only_the_imports_own_list_holds() {
        let (mut show, mut state, mut whole) = library();
        let youth = whole.libraries.remove(0);
        for at in 1..=5 {
            let item = Item::song(state.song_keys[at].clone(), whole.songs[at - 1].was.title.clone());
            state.services.list[0].items.push(item);
        }
        state.services.list[0].name = "Sunday".to_owned();
        let changed = Presentation { title: "Harbour Lights".to_owned(), ..(*whole.songs[0].was).clone() };
        show.replace_presentation(1, Arc::new(changed));
        let anyway = |state: &HomeState, whole: &Whole| whole.stay_anyway(&show, state, None, |at| at == 4);
        let changed = [(1, Stays::Changed), (4, Stays::Changed)];
        // Into the library: the playlist holds them all.
        whole.by_hand = Some(Box::new(Added::Library { id: youth.id, songs: youth.songs.clone() }));
        assert_eq!(anyway(&state, &whole).len(), 5);
        let items = std::mem::take(&mut state.services.list[0].items);
        assert_eq!(anyway(&state, &whole), changed);
        // Into the playlist: the library holds them all, until it is gone.
        state.services.list[0].items = items;
        whole.by_hand = Some(Box::new(Added::Playlist(crate::removed::RemovedItems {
            playlist: 0,
            name: "Sunday".to_owned(),
            items: Vec::new(),
            live_item: None,
            chosen: None,
        })));
        assert_eq!(anyway(&state, &whole).len(), 5);
        state.libraries.clear();
        assert_eq!(anyway(&state, &whole), changed);
        assert_eq!(judge(&show, &state, &whole).1.len(), 5, "once it can't come off, all stay");
    }

    #[test]
    fn a_playlist_of_the_import_holds_its_songs_only_when_it_stays() {
        let (show, mut state, mut whole) = library();
        let own = |key: &str| (key == "River").then(|| Item::song(state.song_keys[1].clone(), "Harbour"));
        let carried = playlists_in::tests::carried();
        let key = playlists_in::mark(whole.report, 1, &carried);
        let (list, mut came) = playlists_in::made(&carried, key, own);
        playlists_in::put(&mut state.services, list, &mut came);
        whole.lists = playlists_in::of_import(&state.services, whole.report);
        assert_eq!(judge(&show, &state, &whole), (vec![1, 2, 3, 4, 5], Vec::new()), "it goes with them");
        // Somebody put another song in: it stays, and so do the songs in it.
        let lantern = Item::song(state.song_keys[2].clone(), "Lantern");
        state.services.list[1].items.push(lantern);
        let sunday = || Stays::Playlist("Sunday".to_owned());
        assert_eq!(judge(&show, &state, &whole), (vec![3, 4, 5], vec![(1, sunday()), (2, sunday())]));
        with_language(Language::English, || {
            let behind = vec![("bibles".to_owned(), 2, vec!["One".to_owned()])];
            let mut report = Report { lists: vec![came], behind, ..Report::default() };
            assert!(report.can_go_back());
            assert!(
                report.text(false).contains("Also there, and not brought in: Bibles (2)."),
                "{}",
                report.text(true)
            );
            report.taken_back(1_766_500_000, &[], Vec::new());
            report.lists_taken_back(Vec::new(), vec!["Sunday".to_owned()]);
            assert!(report.can_go_back(), "it may go another time");
            report.lists_taken_back(vec!["Sunday".to_owned()], Vec::new());
            assert!(!report.can_go_back());
            // Redo puts it back.
            report.put_back(&[]);
            assert!(report.can_go_back());
        });
    }

    #[test]
    fn a_song_on_the_screens_open_or_played_by_a_macro_or_a_slide_stays() {
        let (mut show, mut state, whole) = library();
        show.apply(sp_engine::Command::GoTo(sp_engine::SlideRef { presentation: 1, slide: 0 }));
        assert_eq!(show.live().map(|live| live.presentation), Some(1), "on the screens");
        state.reflow = Some((3, String::new()));
        let mut start = crate::macros::Macro::new("Start".to_owned());
        start.actions = vec![ShowAction::Song { key: state.song_keys[4].clone() }];
        state.macros.push(start);
        // The song there before has a slide that plays one of the import's.
        let mut before = (*show.presentations()[0]).clone();
        let what = sp_model::Announced::Song { key: state.song_keys[5].clone() };
        before.groups[0].slides[0].actions.push(ShowAction::Announce { what });
        show.replace_presentation(0, Arc::new(before));
        // The second is on the Announcements layer.
        let (go, stay) = whole.judge(&show, &state, Some(2), |_| false);
        assert_eq!(go, Vec::<usize>::new());
        let up = || Stays::OnScreen;
        assert_eq!(stay, [(1, up()), (2, up()), (3, Stays::Open), (4, Stays::Played), (5, Stays::Played)]);
    }

    #[test]
    fn songs_deleted_since_are_neither_taken_nor_kept_and_those_deleted_for_good_leave_the_step() {
        let (show, mut state, mut whole) = library();
        state.removed_songs.push(2);
        assert_eq!(judge(&show, &state, &whole), (vec![1, 3, 4, 5], Vec::new()));
        let gone = state.song_keys[2].clone();
        assert!(whole.forget(|at| at == 2, |key| key == gone));
        assert!(whole.songs.iter().all(|song| song.at != 2) && !whole.libraries[0].songs.contains(&gone));
        assert!(!whole.forget(|_| true, |_| true), "nothing is left of the step");
    }

    #[test]
    fn songs_gone_in_a_try_cut_short_leave_the_library_the_import_made_too() {
        let (_, mut state, whole) = library();
        let id = state.libraries[0].id;
        let came = |song: Uuid| Came { id: song, library: Some(id), ..Came::default() };
        let lost = Uuid::new_v4();
        let mut report = Report { made: vec![(id, "Youth".to_owned())], ..Report::default() };
        report.songs = whole.songs.iter().map(|song| came(song.was.id)).chain([came(lost)]).collect();
        state.libraries[0].songs.push(lost.to_string());
        let mut empty = HomeState { libraries: state.libraries.clone(), ..HomeState::default() };
        let again = Whole::of(&report, whole.songs.clone(), &state);
        assert_eq!((again.libraries[0].songs.len(), &again.libraries[0].gone), (5, &vec![lost.to_string()]));
        again.out_of_libraries(&mut state);
        assert!(state.libraries.is_empty(), "nothing is left in it");
        // Redo brings back the songs there are.
        again.put_in_libraries(&mut state);
        assert_eq!(state.libraries[0].songs, whole.libraries[0].songs);
        // With every song gone, the library goes still.
        Whole::of(&report, Vec::new(), &empty).out_of_libraries(&mut empty);
        assert!(empty.libraries.is_empty());
    }

    #[test]
    fn a_library_the_import_made_goes_once_empty_and_comes_back_with_its_songs() {
        let (_, mut state, whole) = library();
        let id = state.libraries[0].id;
        // One stays: so does the library, with it alone.
        let went = whole.only(&[1, 2, 3, 4], &state);
        went.out_of_libraries(&mut state);
        assert_eq!(state.libraries[0].songs, [state.song_keys[5].clone()]);
        went.put_in_libraries(&mut state);
        assert_eq!(state.libraries[0].songs.len(), 5);
        // All go: the library too, and the list isn't left on it.
        state.library_shown = Some(id);
        whole.out_of_libraries(&mut state);
        assert!(state.libraries.is_empty() && state.library_shown.is_none());
        whole.put_in_libraries(&mut state);
        assert_eq!((state.libraries[0].id, state.libraries[0].songs.len()), (id, 5));
        // One the church has put a song of its own in stays, with that song.
        state.libraries[0].songs.push("own".to_owned());
        whole.out_of_libraries(&mut state);
        assert_eq!(state.libraries[0].songs, ["own"]);
        // One renamed since is the church's own, and stays, empty.
        state.libraries[0].songs.clear();
        state.libraries[0].name = "Our Youth".to_owned();
        whole.out_of_libraries(&mut state);
        assert_eq!(state.libraries.len(), 1);
        // One there before the import stays, empty or not; deleted since, it isn't made again.
        state.libraries[0].name = "Youth".to_owned();
        let mut there = whole.clone();
        there.libraries[0].made = false;
        there.out_of_libraries(&mut state);
        assert_eq!(state.libraries.len(), 1);
        state.libraries.clear();
        there.put_in_libraries(&mut state);
        assert!(state.libraries.is_empty());
    }

    pub(crate) fn report() -> Report {
        let came = |title: &str| Came { id: Uuid::new_v4(), title: title.to_owned(), ..Came::default() };
        Report {
            id: Uuid::new_v4(),
            when: 1_766_500_000,
            from: vec![("Main".to_owned(), 3), ("Youth".to_owned(), 1), ("Empty".to_owned(), 0)],
            here: 2,
            by_name: 1,
            songs: vec![
                Came { lost: vec![("timers".to_owned(), 2), ("timer-actions".to_owned(), 1)], ..came("Harbour") },
                Came { lost: vec![("sounds".to_owned(), 1)], missing: vec!["sky.jpg".to_owned()], ..came("Lantern") },
                Came { check: 2, wordless: vec!["Tag".to_owned()], ..came("Morning") },
                came("River"),
            ],
            out: vec![("Valley".to_owned(), "empty".to_owned())],
            problems: vec!["Broken.pro could not be read.".to_owned()],
            said: vec!["Main: its letters are not certain.".to_owned()],
            ..Report::default()
        }
    }

    /// An import is known by what it brought songs from, and when: long names are cut, and many aren't
    /// all said.
    #[test]
    fn a_report_says_which_import_it_was() {
        with_language(Language::English, || {
            let mut report = report();
            let day = report.day();
            assert_eq!(report.which(), format!("Main, Youth, {day}"), "none came from Empty");
            assert!(report.line().starts_with(&format!("Main, Youth, {day}: 4 songs")), "{}", report.line());
            report.from[2].1 = 1;
            assert_eq!(report.which(), format!("Main, Youth, \u{2026}, {day}"));
            // Songs gone over only: none came in new, and it has its name all the same.
            report.from = vec![("\u{439}".repeat(NAME_MOST + 1), 0)];
            assert_eq!(report.which(), format!("{}\u{2026}, {day}", "\u{439}".repeat(NAME_MOST)));
            report.from.clear();
            assert_eq!(report.which(), day);
        });
    }

    #[test]
    fn a_report_says_counts_first_and_names_on_demand() {
        with_language(Language::English, || {
            let mut report = report();
            // The kinds are the reader's own names.
            for name in ["timers", "timer-actions", "sounds"] {
                assert!(ProKind::ALL.into_iter().any(|kind| kind.name() == name), "{name}");
            }
            let said: Vec<String> = report.parts().into_iter().map(|part| part.said).collect();
            assert_eq!(
                said,
                [
                    "4 songs came in. From: Main (3), Youth (1).",
                    "Main: its letters are not certain.",
                    "2 songs came in, but not all of them. Look at them before you use them.",
                    "2 songs had something SoftPresenter has no place for, which stayed behind: sounds (1), timers (1).",
                    "1 song could not come in.",
                    "1 file had a problem.",
                    "2 already in your library were left out.",
                    "1 presentation is taken for one you have, by the names of its pictures: their files can\u{2019}t be found.",
                ]
            );
            let counts = report.text(false);
            assert!(!counts.contains("Harbour") && !counts.contains("Broken.pro"), "{counts}");
            let names = report.text(true);
            for line in [
                "Harbour  \u{2014}  timers",
                "Lantern  \u{2014}  not on this computer: sky.jpg",
                "Morning  \u{2014}  2 slides are marked Check; parts without words: Tag",
                "Valley  \u{2014}  its words are empty",
                "Broken.pro could not be read.",
            ] {
                assert!(names.lines().any(|have| have.trim() == line), "{line}: {names}");
            }
            // Taken back but for one: both are said first, and the one is named with why.
            let ids: Vec<Uuid> = report.songs.iter().map(|song| song.id).collect();
            let river = Stayed { id: ids[3], title: "River".to_owned(), why: Stays::Playlist("Sunday".to_owned()) };
            report.taken_back(1_766_500_100, &ids[..3], vec![river]);
            assert!(report.can_go_back(), "the one that stayed may go another time");
            let parts = report.parts();
            assert!(parts[0].said.ends_with("3 songs.") && parts[0].names.len() == 3, "{parts:?}");
            assert_eq!(parts[1].names, [("River".to_owned(), "in the playlist Sunday".to_owned())]);
            report.taken_back(1_766_500_200, &ids[3..], Vec::new());
            assert_eq!(report.back.as_ref().map(|back| back.taken.len()), Some(4));
            assert!(!report.can_go_back());
            // The file of one couldn't be deleted after all.
            let why = Stays::File("in use".to_owned());
            report.stayed_after_all(&[Stayed { id: ids[1], title: "Lantern".to_owned(), why }]);
            assert!(report.can_go_back(), "it may go another time");
            let parts = report.parts();
            assert!(parts[0].said.ends_with("3 songs."), "{parts:?}");
            let lantern = ("Lantern".to_owned(), "its file can\u{2019}t be deleted (in use)".to_owned());
            assert_eq!(parts[1].names, [lantern]);
            // Redo puts them back.
            report.put_back(&ids);
            assert!(report.back.is_none() && report.can_go_back());
        });
    }

    /// A report that couldn't be written is written on a later try, with its prints and with what was
    /// taken back meanwhile.
    #[test]
    fn a_report_that_couldnt_be_written_is_written_later_as_it_is_by_then() {
        let tree = Tree::new("import-report-again");
        let folder = tree.0.join("Imports");
        // (A file is in the folder's way.)
        std::fs::write(&folder, b"").unwrap();
        let report = Report { id: Uuid::new_v4(), when: 1000, ..report() };
        let save = to_save(&folder, report.clone(), |report| report.songs[0].print = "print".to_owned());
        let file = save.path.clone();
        assert!(is_a_report(&file) && save.kind == Kind::ImportReport);
        let writer = crate::writer::Writer::start(|| {});
        let write = |save: Save| {
            let file = save.path.clone();
            writer.write(save);
            writer.then(Vec::new(), move || {
                after_save(&file);
                Ok(())
            });
            writer.drain();
            writer.finished()
        };
        assert!(matches!(write(save).as_slice(), [crate::writer::Done::Failed { import: true, .. }]));
        change(&folder, report.id, |report| report.taken_back(5, &[], Vec::new())).unwrap();
        let again = save_again(&file).expect("it waits");
        std::fs::remove_file(&folder).unwrap();
        assert!(matches!(write(again).as_slice(), [crate::writer::Done::Written { .. }]));
        let kept = by_id(&folder, report.id).expect("it is kept");
        assert!(kept.songs[0].print == "print" && kept.back.is_some());
        assert!(save_again(&file).is_none(), "once");
    }

    /// A report written on the writer's thread just as the folder has been read is found all the same.
    #[test]
    fn a_report_written_while_they_are_counted_is_not_missed() {
        let tree = Tree::new("import-report-meanwhile");
        let folder = tree.0.join("Imports");
        let [before, newest] = [1000, 2000].map(|when| Report { id: Uuid::new_v4(), when, ..report() });
        keep(&folder, &before).unwrap();
        not_written().push((folder.join(file_name(&newest)), newest.clone()));
        let (found, kept) = at_by(&folder, 1, |folder| {
            let listed = files(folder);
            keep(folder, &newest).unwrap();
            listed
        });
        assert_eq!((found.map(|report| report.id), kept), (Some(newest.id), 2));
    }

    #[test]
    fn the_newest_reports_are_kept_and_nothing_else_is_read() {
        let tree = Tree::new("import-reports");
        let folder = tree.0.join("Imports");
        assert_eq!(at(&folder, 1), (None, 0), "no folder yet");
        let reports: Vec<Report> = (0..KEPT as i64 + 2).map(|n| Report { when: 1000 + n, ..report() }).collect();
        for report in &reports {
            keep(&folder, report).unwrap();
        }
        let (newest, kept) = at(&folder, 1);
        assert_eq!(kept, KEPT);
        assert_eq!(newest.map(|newest| newest.id), reports.last().map(|last| last.id));
        assert_eq!(at(&folder, KEPT).0.map(|oldest| oldest.id), Some(reports[2].id));
        assert_eq!((at(&folder, 0).0, at(&folder, KEPT + 1).0), (None, None));
        assert!(by_id(&folder, reports[0].id).is_none(), "the oldest went");
        // A change is kept; one to a report that went brings nothing back.
        change(&folder, reports[3].id, |report| report.taken_back(5, &[], Vec::new())).unwrap();
        assert!(by_id(&folder, reports[3].id).unwrap().back.is_some());
        change(&folder, reports[0].id, |report| report.stopped = true).unwrap();
        assert_eq!(at(&folder, 1).1, KEPT);
        // Another file, a damaged report and one of a later version aren't read.
        std::fs::write(folder.join("notes.json"), b"{}").unwrap();
        assert_eq!(at(&folder, 1).1, KEPT);
        std::fs::write(folder.join(format!("000000009998-{}.json", Uuid::new_v4())), b"{\"format\":2}").unwrap();
        std::fs::write(folder.join(format!("000000009999-{}.json", Uuid::new_v4())), b"not json").unwrap();
        assert_eq!((at(&folder, 1).0, at(&folder, 2).0), (None, None));
    }
}
