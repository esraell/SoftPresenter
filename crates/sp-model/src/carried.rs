//! What a reader of another program's library hands to an import, one thing at a time: songs,
//! playlists, pictures and videos, looks, and what it found and doesn't carry. The import (in the
//! app) does the rest: it leaves out what the library has, takes the songs in, copies the media,
//! keeps the report and the way back. A reader only reads; it never writes, and never decides
//! what comes in.
//!
//! Everything here is from a file someone else made and isn't trusted: a reader holds itself to the
//! limits below, and says ([`LeftBehind`]) what it cut.

use std::path::PathBuf;

use crate::{NoWords, Presentation, Reason, Rgba, Uuid};

/// The most songs, playlists and items of a playlist taken from one library.
pub const MOST_CARRIED_SONGS: usize = 50_000;
pub const MOST_CARRIED_PLAYLISTS: usize = 5_000;
pub const MOST_CARRIED_ITEMS: usize = 2_000;

/// One thing read of a library.
#[derive(Clone, Debug, PartialEq)]
pub enum Carried {
    Song(Box<CarriedSong>),
    /// After the songs it names, so each is known.
    Playlist(CarriedPlaylist),
    /// A picture, video or sound of the library's own that no song shows.
    Media(CarriedFile),
    Look(CarriedLook),
    /// Something of the library as a whole that stays behind: its Bibles, say.
    Left(LeftBehind),
    /// Something to know about the library as a whole, that is no loss.
    Said(Said),
}

/// Something a person should know about a whole library, said in the look before and in the report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// It doesn't say which alphabet so many of its `songs` are written in. `example`: a title or
    /// line of one, as read here (never put in the log).
    UnsureLetters { songs: usize, example: String },
    /// Its playlists don't come, as their `file` (by its place in the library) can't be read.
    PlaylistsUnread { file: String, why: NotRead },
}

/// Why a file of a library can't be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotRead {
    /// It isn't there.
    Missing,
    /// It is only in the cloud, not on this computer: reading it would fetch it.
    InCloud,
    Reader(Reason),
}

/// A song, or why it can't come.
#[derive(Clone, Debug, PartialEq)]
pub struct CarriedSong {
    /// What names it in its own library, the same at every reading (its row's id, or its file's
    /// place in the library's folder): playlists name it by this. Never a whole path.
    pub key: String,
    /// The library, songbook or folder it is in there, whose name its library here gets; `None` for
    /// the whole library's.
    pub library: Option<String>,
    pub title: String,
    /// Its words as they are in the file, in groups and slides, with its details, orders and notes.
    /// Not tidied: the import does that. A slide that wants looking at has its `check`.
    pub song: Result<Presentation, NoWords>,
    /// The picture or video behind each slide, by the slide's id.
    pub behind: Vec<(Uuid, CarriedFile)>,
    /// The picture or video of each box, by the box's id.
    pub boxes: Vec<(Uuid, CarriedFile)>,
    /// The names of its parts that have no words, which aren't in the song.
    pub wordless: Vec<String>,
    /// What it had that doesn't come, a count of each kind.
    pub left: Vec<LeftBehind>,
}

/// A picture, video or sound, by where the library says it lies. The reader doesn't open it, nor
/// even look for it: the import does both, and holds the path to its rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CarriedFile {
    /// As the library names it: whole, or from the library's folder.
    pub path: PathBuf,
    /// The next place it says the file is, when it names two: looked at when it isn't at the first.
    pub other: Option<PathBuf>,
    /// What it is called there, else its file's name.
    pub name: String,
    pub looping: bool,
}

/// A playlist (a schedule, a set list, a service).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CarriedPlaylist {
    /// Its id there, the same at every reading, so a second import knows it; empty when it has none.
    pub id: String,
    pub name: String,
    /// The folders it is in there, the outermost first.
    pub folders: Vec<String>,
    /// The day it is for, or was last changed: seconds since 1970.
    pub when: Option<i64>,
    pub items: Vec<CarriedItem>,
    /// The titles of its songs that were found by their file's name only, so they may be others:
    /// the person must be told to check.
    pub by_name: Vec<String>,
}

/// One item of a playlist, in its order.
#[derive(Clone, Debug, PartialEq)]
pub enum CarriedItem {
    /// A song of this library, by [`CarriedSong::key`]. One that didn't come in is a placeholder
    /// with this title.
    Song {
        key: String,
        title: String,
        /// The order the playlist has it sung in, by the name of one of the song's `arrangements`;
        /// `None` for the song's own. A name, as the song may be in the library already, where its
        /// orders have ids of their own.
        arrangement: Option<String>,
    },
    Heading(String),
    /// A Bible passage as it is written there ("John 3:16-18").
    Passage(String),
    Media(CarriedFile),
    /// Anything else, by its name: a placeholder, so the order stays true.
    Other(String),
}

/// How its songs looked there: a suggestion for one theme, never put on a song.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CarriedLook {
    pub name: String,
    /// How many songs have it.
    pub songs: usize,
    pub words: Option<Rgba>,
    pub background: Option<Rgba>,
    pub picture: Option<CarriedFile>,
    pub font: Option<String>,
}

/// Something found that doesn't come, and how often. Names only where a person would look for
/// them, the first few.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftBehind {
    pub kind: LeftKind,
    pub count: usize,
    pub names: Vec<String>,
}

/// What can stay behind, over all programs; the report says each in the language set. One a reader
/// has no kind for is [`LeftKind::Unknown`], never passed over.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LeftKind {
    Bibles,
    Cameras,
    Timers,
    WebPages,
    Sounds,
    Media,
    /// How pictures and videos are shown or played.
    Playback,
    Boxes,
    /// Transitions, movement, timelines.
    Movement,
    /// Chords and the song's key.
    Chords,
    /// Notes and details with no place here.
    Notes,
    Shortcuts,
    /// What slides set off: macros, messages, other devices.
    Actions,
    /// A further language than two.
    Languages,
    /// How words looked.
    Looks,
    /// Slides, songs or items past the most taken; the reader's own limits too.
    Cut,
    Unknown,
}

impl LeftKind {
    pub const ALL: [LeftKind; 17] = [
        LeftKind::Bibles,
        LeftKind::Cameras,
        LeftKind::Timers,
        LeftKind::WebPages,
        LeftKind::Sounds,
        LeftKind::Media,
        LeftKind::Playback,
        LeftKind::Boxes,
        LeftKind::Movement,
        LeftKind::Chords,
        LeftKind::Notes,
        LeftKind::Shortcuts,
        LeftKind::Actions,
        LeftKind::Languages,
        LeftKind::Looks,
        LeftKind::Cut,
        LeftKind::Unknown,
    ];

    /// The one spelling of it a report keeps and `sp` gives. Never changed: reports are read again.
    pub fn name(self) -> &'static str {
        match self {
            LeftKind::Bibles => "bibles",
            LeftKind::Cameras => "cameras",
            LeftKind::Timers => "all-timers",
            LeftKind::WebPages => "web",
            LeftKind::Sounds => "all-sounds",
            LeftKind::Media => "media",
            LeftKind::Playback => "shown-how",
            LeftKind::Boxes => "boxes",
            LeftKind::Movement => "movement",
            LeftKind::Chords => "all-chords",
            LeftKind::Notes => "notes",
            LeftKind::Shortcuts => "shortcuts",
            LeftKind::Actions => "actions",
            LeftKind::Languages => "languages",
            LeftKind::Looks => "looks",
            LeftKind::Cut => "cut",
            LeftKind::Unknown => "unknown-things",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_left_behind_has_a_name_of_its_own() {
        let mut names: Vec<&str> = LeftKind::ALL.iter().map(|kind| kind.name()).collect();
        // Beside the song documents' own kinds, which reports keep too.
        names.extend(crate::ProKind::ALL.iter().map(|kind| kind.name()));
        let all = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), all, "{names:?}");
    }
}
