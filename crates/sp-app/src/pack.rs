//! Song packs (`.sppack`): chosen songs, or a playlist with its songs, and what they need, in
//! one file that can go by AirDrop, email or a USB stick to another computer.
//!
//! A pack is a zip file:
//!
//! ```text
//! manifest.json        "softpresenter-pack", version 1, the app version, what is inside
//! songs/<id>.sppres    each song, as saved
//! themes/<id>.sptheme  only the themes a song sets for itself
//! images/<file>        each picture a song's slides (or those themes) use
//! media/<file>         each video a song's slides use (left out on request)
//! playlist.json        when a playlist was packed: its name and items, songs by id
//! ```
//!
//! No path from this computer and no user name goes into a pack: a picture or video is named
//! by a name made for the pack, and the songs point at that name.
//!
//! A pack from someone else is untrusted input. Opening one reads only entries of the kinds
//! above, each with a plain file name (no folders, no `..`, no links), within a size cap, checked
//! against the free disk space; every song and theme goes through the normal, version-checked
//! readers; anything else is left out and named. The app names every file it writes itself, so a
//! name in a pack is only ever a label to look things up by. Nothing in a pack is run.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sp_model::{Object, ObjectKind, Presentation, ShowAction, Theme, Uuid};

use crate::i18n::{t, tf, tn};
use crate::service::Item;

/// A song pack's file ending.
pub const ENDING: &str = "sppack";
const FORMAT: &str = "softpresenter-pack";
/// The newest pack version: 2, a playlist holding pictures and videos, media playlists or
/// placeholders (written only then, so an older SoftPresenter, which can't read those, says to
/// update rather than leaving the playlist out); 1, everything else.
const VERSION: u64 = 2;
/// How a song's slide names a video copied into the library: inside its Media folder.
pub const MEDIA_PREFIX: &str = "Media/";
/// The most entries a pack may have, and the largest song, theme, manifest or playlist, and
/// picture, it may hold.
const MOST_ENTRIES: usize = 20_000;
const LARGEST_TEXT: u64 = 5 * 1024 * 1024;
pub(crate) const LARGEST_PICTURE: u64 = 100 * 1024 * 1024;
/// The most the songs, themes, manifest and playlist of one pack may come to, read.
const MOST_WORDS: u64 = 256 * 1024 * 1024;
/// Room left free on the disk after a pack (or a song bundle) is opened.
pub(crate) const KEEP_FREE: u64 = 200 * 1024 * 1024;

pub fn is_pack(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case(ENDING))
}

/// A playlist as a pack holds it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlaylistFile {
    pub name: String,
    pub items: Vec<Item>,
}

/// A picture or video from the media bin that a slide shows behind its words (a slide's Media
/// action names it by its id), as a pack lists it: its file in the pack and how it is shown.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MediaEntry {
    pub id: Uuid,
    pub name: String,
    /// `images/<file>` or `media/<file>`, in the pack.
    pub file: String,
    pub fit: sp_model::ImageFit,
    pub looping: bool,
}

/// A media playlist in a pack's playlist (an announcement loop, say): its name and the media bin
/// items in it, in order, by their ids among the pack's `media_items`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MediaPlaylistEntry {
    pub id: Uuid,
    pub name: String,
    pub items: Vec<Uuid>,
}

/// What a media bin item is, for a pack: its name, its file, how it fills the screen and whether
/// it loops. `None` for an id the bin doesn't have.
pub type MediaOf<'a> = dyn Fn(Uuid) -> Option<(String, PathBuf, sp_model::ImageFit, bool)> + 'a;

/// A pack ready to write: copies of the songs and themes, pointing at the pictures and videos by
/// the names the pack gives them.
pub struct Export {
    pub songs: Vec<Presentation>,
    pub themes: Vec<Theme>,
    /// Each picture and video: its name in the pack, and its file on this computer.
    pub pictures: Vec<(String, PathBuf)>,
    pub videos: Vec<(String, PathBuf)>,
    /// Videos the songs use, left out when they aren't wanted.
    pub videos_left_out: Vec<(String, PathBuf)>,
    /// VoxLive web boxes omitted because they carry a live display address.
    voxlive_left_out: u64,
    pub playlist: Option<PlaylistFile>,
    /// Media bin items the songs' slides show behind their words, and the playlist's pictures,
    /// videos and media playlists hold.
    pub media_items: Vec<MediaEntry>,
    /// The media playlists in the playlist.
    pub media_playlists: Vec<MediaPlaylistEntry>,
    /// Pictures and videos the songs use that aren't on this computer.
    pub missing: usize,
}

impl Export {
    /// Plans a pack of `songs` and the themes among `themes` they set for themselves, with the
    /// playlist given, if any. `id_for` turns a song's key (a "go to song" action's, or a
    /// playlist item's) into its id, if it is a song it knows; a key it doesn't know is written as
    /// missing, never as the path it may be. `media_of` says what a media bin item is, and
    /// `media_playlist_of` a media playlist's name and the bin items in it.
    pub fn plan(
        songs: Vec<Presentation>,
        themes: &[Theme],
        playlist: Option<PlaylistFile>,
        id_for: impl Fn(&str) -> Option<Uuid>,
        media_of: &MediaOf,
        media_playlist_of: impl Fn(Uuid) -> Option<(String, Vec<Uuid>)>,
    ) -> Export {
        let mut export = Export {
            songs: Vec::new(),
            themes: Vec::new(),
            pictures: Vec::new(),
            videos: Vec::new(),
            videos_left_out: Vec::new(),
            voxlive_left_out: 0,
            playlist: None,
            media_items: Vec::new(),
            media_playlists: Vec::new(),
            missing: 0,
        };
        let mut named: HashMap<PathBuf, String> = HashMap::new();
        let key_out = |key: &str| -> String {
            if Uuid::parse_str(key).is_ok() {
                key.to_owned()
            } else {
                id_for(key).map_or_else(|| "missing".to_owned(), |id| id.to_string())
            }
        };
        for mut song in songs {
            // A song made from TimelyChurch leaves its mark at home: the mark names the church's
            // TimelyChurch, whose songs are for that church only. So does a song from a free
            // songbook: the mark says the songbook is installed here, and Remove takes such songs
            // out, which another church's library mustn't think of its own. In the pack each is a
            // plain song.
            let home_only = [crate::timelychurch::SOURCE, crate::free_songbooks::SOURCE];
            if song.catalog.as_ref().is_some_and(|mark| home_only.contains(&mark.source.as_str())) {
                song.catalog = None;
            }
            for group in &mut song.groups {
                for slide in &mut group.slides {
                    export.pack_objects(&mut slide.objects, &mut named);
                    for action in &mut slide.actions {
                        match action {
                            ShowAction::Song { key }
                            | ShowAction::Announce { what: sp_model::Announced::Song { key } } => *key = key_out(key),
                            // The media bin item a slide shows behind it (or on the Announcements
                            // layer) goes in the pack too.
                            ShowAction::Media { id }
                            | ShowAction::Announce { what: sp_model::Announced::Media { id } } => {
                                export.carry_media(*id, media_of);
                            }
                            _ => {}
                        }
                    }
                }
            }
            if let Some(id) = song.theme
                && !export.themes.iter().any(|theme| theme.id == id)
                && let Some(theme) = themes.iter().find(|theme| theme.id == id)
            {
                let mut theme = theme.clone();
                for template in theme.all_templates_mut() {
                    export.pack_objects(&mut template.objects, &mut named);
                }
                if let Some(picture) = theme.background_picture.take() {
                    theme.background_picture = Some(export.name_file(&picture, &mut named)).filter(|n| !n.is_empty());
                    if theme.background_picture.is_none() {
                        theme.background_picture_name = None;
                    }
                }
                export.themes.push(theme);
            }
            export.songs.push(song);
        }
        export.playlist = playlist.map(|mut playlist| {
            for item in &mut playlist.items {
                match item {
                    Item::Song { key, .. } => *key = key_out(key),
                    // A picture or video goes in the pack as a media bin item; a media playlist
                    // with the pictures and videos in it.
                    Item::Media { id, .. } => {
                        export.carry_media(*id, media_of);
                    }
                    Item::MediaPlaylist { id, .. } => match media_playlist_of(*id) {
                        Some(_) if export.media_playlists.iter().any(|have| have.id == *id) => {}
                        Some((name, members)) => {
                            let items =
                                members.into_iter().filter(|member| export.carry_media(*member, media_of)).collect();
                            export.media_playlists.push(MediaPlaylistEntry { id: *id, name, items });
                        }
                        None => export.missing += 1,
                    },
                    Item::Passage(_) | Item::Header { .. } | Item::Placeholder { .. } => {}
                }
            }
            playlist
        });
        export
    }

    /// The pack version this pack needs (see `VERSION`).
    fn version(&self) -> u64 {
        let newer = self
            .playlist
            .iter()
            .flat_map(|playlist| &playlist.items)
            .any(|item| matches!(item, Item::Media { .. } | Item::MediaPlaylist { .. } | Item::Placeholder { .. }));
        if newer { VERSION } else { 1 }
    }

    /// Puts a media bin item in the pack, once: its file (with the pictures, or the videos) and
    /// its entry in the manifest. False, and counted as missing, if it isn't on this computer.
    fn carry_media(&mut self, id: Uuid, media_of: &MediaOf) -> bool {
        if self.media_items.iter().any(|have| have.id == id) {
            return true;
        }
        match media_of(id) {
            Some((name, path, fit, looping)) if path.is_file() && crate::media::is_media(&path) => {
                let ending =
                    path.extension().map_or_else(String::new, |e| format!(".{}", e.to_string_lossy().to_lowercase()));
                let packed = format!("{}{ending}", Uuid::new_v4());
                let file = if crate::media::is_video(&path) {
                    self.videos.push((packed.clone(), path));
                    format!("media/{packed}")
                } else {
                    self.pictures.push((packed.clone(), path));
                    format!("images/{packed}")
                };
                self.media_items.push(MediaEntry { id, name, file, fit, looping });
                true
            }
            _ => {
                self.missing += 1;
                false
            }
        }
    }

    fn pack_objects(&mut self, objects: &mut Vec<Object>, named: &mut HashMap<PathBuf, String>) {
        objects.retain_mut(|object| match &mut object.kind {
            ObjectKind::Web { url } if crate::voxlive_web_address(url) => {
                self.voxlive_left_out += 1;
                false
            }
            ObjectKind::Image { file, .. } => {
                *file = self.name_file(file, named);
                true
            }
            _ => true,
        });
    }

    /// The name a song's picture or video has in the pack, noting the file to put in it.
    fn name_file(&mut self, file: &str, named: &mut HashMap<PathBuf, String>) -> String {
        // Only a picture or a video goes in a pack: a song brought in some other way may name any
        // file (a key, a document), which must never leave the computer this way.
        let Some(path) = crate::images::resolve(file).filter(|path| crate::media::is_media(path)) else {
            self.missing += 1;
            return String::new();
        };
        if let Some(name) = named.get(&path) {
            return name.clone();
        }
        let ending =
            path.extension().map_or_else(String::new, |ext| format!(".{}", ext.to_string_lossy().to_lowercase()));
        let name = format!("{}{ending}", Uuid::new_v4());
        let here = path.is_file();
        if !here {
            self.missing += 1;
        }
        let shown = if crate::media::is_video(&path) {
            if here {
                self.videos.push((name.clone(), path.clone()));
            }
            format!("{MEDIA_PREFIX}{name}")
        } else {
            if !here {
                return String::new();
            }
            self.pictures.push((name.clone(), path.clone()));
            name
        };
        named.insert(path, shown.clone());
        shown
    }

    /// The size of the videos the pack would hold.
    pub fn video_bytes(&self) -> u64 {
        self.videos.iter().filter_map(|(_, path)| std::fs::metadata(path).ok()).map(|meta| meta.len()).sum()
    }

    /// Leaves the videos out: the slides keep them, shown as missing where the pack is opened.
    pub fn leave_out_videos(&mut self) {
        self.videos_left_out.append(&mut self.videos);
    }

    /// Writes the pack to `to` (beside it first, flushed to the disk, then moved into place), and
    /// says what is in it: once it says Saved, the stick can be taken out.
    pub fn write(&self, to: &Path) -> Result<String, String> {
        crate::bringing::window_reads("a song pack written");
        let partial = to.with_extension(format!("{ENDING}.part"));
        let result = self.write_to(&partial);
        let moved = result.and_then(|()| {
            crate::whole_file::rename_into_place(&partial, to).map_err(|e| crate::notices::write_problem(&e))
        });
        match moved {
            Ok(()) => {
                if let Some(folder) = to.parent() {
                    crate::whole_file::flush_folder(folder);
                }
                Ok(self.summary(to))
            }
            Err(e) => {
                let _ = std::fs::remove_file(&partial);
                Err(tf("notices.pack.not_written", "The song pack could not be written: {error}", &[("error", &e)]))
            }
        }
    }

    fn write_to(&self, path: &Path) -> Result<(), String> {
        use zip::write::SimpleFileOptions;
        let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
        let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(file));
        let words = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        // Pictures and videos are compressed already.
        let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        let manifest = serde_json::json!({
            "format": FORMAT,
            "version": self.version(),
            "app": env!("CARGO_PKG_VERSION"),
            "songs": self.songs.iter().map(|s| serde_json::json!({"id": s.id, "title": s.title})).collect::<Vec<_>>(),
            "themes": self.themes.iter().map(|t| serde_json::json!({"id": t.id, "name": t.name})).collect::<Vec<_>>(),
            "pictures": self.pictures.iter().map(|(name, _)| name).collect::<Vec<_>>(),
            "videos": self.videos.iter().map(|(name, _)| name).collect::<Vec<_>>(),
            "playlist": self.playlist.as_ref().map(|playlist| playlist.name.clone()),
            "media_items": self.media_items,
            "media_playlists": self.media_playlists,
        });
        let mut put = |name: String, text: String| -> Result<(), String> {
            zip.start_file(name, words).map_err(|e| e.to_string())?;
            zip.write_all(text.as_bytes()).map_err(|e| e.to_string())
        };
        put("manifest.json".to_owned(), serde_json::to_string_pretty(&manifest).unwrap_or_default())?;
        for song in &self.songs {
            put(format!("songs/{}.sppres", song.id), sp_model::to_json(song))?;
        }
        for theme in &self.themes {
            put(format!("themes/{}.sptheme", theme.id), theme.to_json())?;
        }
        if let Some(playlist) = &self.playlist {
            put("playlist.json".to_owned(), serde_json::to_string_pretty(playlist).unwrap_or_default())?;
        }
        for (folder, files) in [("images", &self.pictures), ("media", &self.videos)] {
            for (name, source) in files {
                let size = std::fs::metadata(source).map(|meta| meta.len()).unwrap_or(0);
                // A file of 4 GB or more needs the larger form of zip entry.
                let options = stored.large_file(size >= u64::from(u32::MAX));
                zip.start_file(format!("{folder}/{name}"), options).map_err(|e| e.to_string())?;
                let mut from = std::fs::File::open(source).map_err(|e| format!("{}: {e}", file_name(source)))?;
                std::io::copy(&mut from, &mut zip).map_err(|e| e.to_string())?;
            }
        }
        let file = zip.finish().map_err(|e| e.to_string())?.into_inner().map_err(|e| e.to_string())?;
        crate::whole_file::flush(&file).map_err(|e| crate::notices::write_problem(&e))
    }

    /// What the pack holds, in words.
    pub fn summary(&self, to: &Path) -> String {
        let mut parts = vec![tn("notices.pack.songs", self.songs.len() as u64, "{n} song", "{n} songs", &[])];
        if !self.themes.is_empty() {
            parts.push(tn("notices.pack.themes", self.themes.len() as u64, "{n} theme", "{n} themes", &[]));
        }
        if !self.pictures.is_empty() {
            parts.push(tn("notices.pack.pictures", self.pictures.len() as u64, "{n} picture", "{n} pictures", &[]));
        }
        if !self.videos.is_empty() {
            let size = size_words(self.video_bytes());
            let videos = self.videos.len() as u64;
            parts.push(tn(
                "notices.pack.videos",
                videos,
                "{n} video ({size})",
                "{n} videos ({size})",
                &[("size", &size)],
            ));
        }
        let (file, list) = (file_name(to), parts.join(", "));
        let mut text = match &self.playlist {
            Some(playlist) => tf(
                "notices.pack.saved_with_playlist",
                "Saved {file}: {list}, and the playlist {playlist}.",
                &[("file", &file), ("list", &list), ("playlist", &playlist.name)],
            ),
            None => tf("notices.pack.saved", "Saved {file}: {list}.", &[("file", &file), ("list", &list)]),
        };
        if !self.videos_left_out.is_empty() {
            let left = self.videos_left_out.len() as u64;
            text.push(' ');
            text.push_str(&tn(
                "notices.pack.videos_left_out",
                left,
                "{n} video left out.",
                "{n} videos left out.",
                &[],
            ));
        }
        if self.voxlive_left_out > 0 {
            text.push(' ');
            text.push_str(&tn(
                "notices.pack.voxlive_left_out",
                self.voxlive_left_out,
                "{n} VoxLive live display left out: connect VoxLive on the other computer.",
                "{n} VoxLive live displays left out: connect VoxLive on the other computer.",
                &[],
            ));
        }
        if self.missing > 0 {
            text.push(' ');
            text.push_str(&match self.missing {
                1 => t(
                    "notices.pack.missing_one",
                    "A picture or video the songs name couldn't go in (not on this computer, or not a picture or video).",
                )
                .to_owned(),
                n => tf(
                    "notices.pack.missing_many",
                    "{n} pictures or videos the songs name couldn't go in (not on this computer, or not pictures or videos).",
                    &[("n", &crate::i18n::count(n as u64))],
                ),
            });
        }
        text
    }
}

/// A size in words: "1.2 GB", "340 MB".
pub fn size_words(bytes: u64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb >= 1024.0 { format!("{} GB", crate::i18n::number(mb / 1024.0, 1)) } else { format!("{:.0} MB", mb.max(1.0)) }
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

/// What an entry in a pack is, by its name.
#[derive(Debug, PartialEq, Eq)]
enum Entry {
    Manifest,
    Playlist,
    Song,
    Theme,
    Picture(String),
    Video(String),
}

/// A name that is a plain file name: no folders, no `.` or `..`, not hidden, not too long.
fn plain(name: &str) -> Option<&str> {
    let fine = !name.is_empty()
        && name.len() <= 255
        && !name.starts_with('.')
        && !name.chars().any(|c| matches!(c, '/' | '\\' | ':') || c.is_control());
    fine.then_some(name)
}

/// What a pack's entry is, from its name; `None` for anything a pack doesn't hold.
fn classify(name: &str) -> Option<Entry> {
    match name {
        "manifest.json" => return Some(Entry::Manifest),
        "playlist.json" => return Some(Entry::Playlist),
        _ => {}
    }
    let (folder, rest) = name.split_once('/')?;
    let rest = plain(rest)?;
    let path = Path::new(rest);
    match folder {
        "songs" if rest.ends_with(".sppres") => Some(Entry::Song),
        "themes" if rest.ends_with(".sptheme") => Some(Entry::Theme),
        "images" if crate::media::is_media(path) && !crate::media::is_video(path) => {
            Some(Entry::Picture(rest.to_owned()))
        }
        "media" if crate::media::is_video(path) => Some(Entry::Video(rest.to_owned())),
        _ => None,
    }
}

/// A name from a pack as it may be shown: no control characters, not too long.
pub(crate) fn shown(name: &str) -> String {
    let clean: String = name.chars().filter(|c| !c.is_control()).take(80).collect();
    if clean.is_empty() { t("notices.pack.no_name", "(an entry with no name)").to_owned() } else { clean }
}

/// A pack read and checked, its pictures and videos put in a folder of the app's own.
pub struct Opened {
    /// The pack's file, as it is called.
    pub name: String,
    pub songs: Vec<Presentation>,
    pub themes: HashMap<Uuid, Theme>,
    /// Each picture and video by its name in the pack, and where it was put.
    pub pictures: HashMap<String, PathBuf>,
    pub videos: HashMap<String, PathBuf>,
    pub playlist: Option<PlaylistFile>,
    /// Media bin items the songs' slides show behind their words, and the playlist's pictures,
    /// videos and media playlists hold, as the manifest lists them.
    pub media_items: Vec<MediaEntry>,
    /// The media playlists in the playlist, as the manifest lists them.
    pub media_playlists: Vec<MediaPlaylistEntry>,
    /// What was left out, and why.
    pub ignored: Vec<String>,
    /// The folder the pictures and videos were put in, removed once the pack is in.
    pub staging: PathBuf,
}

/// Whether a file starts as a pack written here does: a zip whose first entry is the manifest, or
/// what is left of one (nothing at all, or the room made for a copy that was never filled in).
fn starts_as_a_pack(file: &mut (impl Read + std::io::Seek)) -> bool {
    let mut head = Vec::new();
    let read = file.by_ref().take(43).read_to_end(&mut head).and_then(|_| file.rewind());
    let name = b"manifest.json";
    let magic = head.get(..4).unwrap_or(&head);
    let zipped = b"PK\x03\x04".starts_with(magic) && head.get(30..).is_none_or(|have| name.starts_with(have));
    read.is_ok() && (zipped || head.iter().all(|byte| *byte == 0))
}

/// Reads a pack into `staging` (a new folder of the app's), checking everything as the module's
/// notes say. The error is a sentence for the operator.
pub fn open(path: &Path, staging: &Path) -> Result<Opened, String> {
    let name = file_name(path);
    let not_a_pack = || tf("notices.pack.not_pack", "{name} isn't a SoftPresenter song pack.", &[("name", &name)]);
    let file = std::fs::File::open(path).map_err(|e| {
        tf(
            "notices.pack.not_opened",
            "{name} could not be opened: {error}",
            &[("name", &name), ("error", &e.to_string())],
        )
    })?;
    let mut from = std::io::BufReader::new(file);
    // A pack's list of what it holds is at its end, so one that starts as a pack and has no list
    // was cut short on its way here.
    let cut_short = starts_as_a_pack(&mut from);
    let not_whole = || {
        tf(
            "notices.pack.cut_short",
            "{name} is not complete: only part of it was copied or downloaded. Copy it here again.",
            &[("name", &name)],
        )
    };
    let mut zip = zip::ZipArchive::new(from).map_err(|_| if cut_short { not_whole() } else { not_a_pack() })?;
    if zip.len() > MOST_ENTRIES {
        return Err(tf(
            "notices.pack.too_many_files",
            "{name} has too many files in it to be a song pack.",
            &[("name", &name)],
        ));
    }
    // First, what each entry is, and the room the pictures and videos say they need.
    let mut kinds = Vec::new();
    let mut ignored = Vec::new();
    let mut seen = HashSet::new();
    let mut said_size: u64 = 0;
    for at in 0..zip.len() {
        let entry = zip.by_index(at).map_err(|_| not_a_pack())?;
        let raw = entry.name().map(|n| n.into_owned()).unwrap_or_default();
        if entry.is_dir() {
            kinds.push(None);
            continue;
        }
        let kind = if entry.is_symlink() || entry.encrypted() { None } else { classify(&raw) };
        let kind = match kind {
            Some(kind) if seen.insert(raw.to_lowercase()) => Some(kind),
            Some(_) => {
                ignored.push(tf("notices.pack.twice", "{name} (twice)", &[("name", &shown(&raw))]));
                None
            }
            None => {
                ignored.push(shown(&raw));
                None
            }
        };
        if matches!(kind, Some(Entry::Picture(_) | Entry::Video(_))) {
            said_size = said_size.saturating_add(entry.size());
        }
        kinds.push(kind);
    }
    if !kinds.contains(&Some(Entry::Manifest)) {
        return Err(not_a_pack());
    }
    std::fs::create_dir_all(staging).map_err(|e| {
        tf("notices.pack.no_room", "Could not make room for the pack: {error}", &[("error", &e.to_string())])
    })?;
    // What may be written, whatever the entries say about their size.
    let room = free_space(staging).map_or(u64::MAX, |free| free.saturating_sub(KEEP_FREE));
    if said_size > room {
        return Err(tf(
            "notices.pack.needs_room",
            "{name} needs {needed} free, and this disk has {free}.",
            &[("name", &name), ("needed", &size_words(said_size + KEEP_FREE)), ("free", &size_words(room + KEEP_FREE))],
        ));
    }
    let mut opened = Opened {
        songs: Vec::new(),
        themes: HashMap::new(),
        pictures: HashMap::new(),
        videos: HashMap::new(),
        playlist: None,
        media_items: Vec::new(),
        media_playlists: Vec::new(),
        ignored,
        staging: staging.to_path_buf(),
        name: name.clone(),
    };
    let mut written: u64 = 0;
    let mut words_read: u64 = 0;
    let mut manifest = None;
    for (at, kind) in kinds.into_iter().enumerate() {
        let Some(kind) = kind else { continue };
        let mut entry = zip.by_index(at).map_err(|_| not_a_pack())?;
        let raw = entry.name().map(|n| n.into_owned()).unwrap_or_default();
        if !matches!(kind, Entry::Picture(_) | Entry::Video(_)) {
            words_read = words_read.saturating_add(entry.size().min(LARGEST_TEXT));
            if words_read > MOST_WORDS {
                return Err(tf(
                    "notices.pack.too_much",
                    "{name} holds more songs and themes than a song pack can.",
                    &[("name", &name)],
                ));
            }
        }
        match kind {
            Entry::Manifest => manifest = Some(read_words(&mut entry).map_err(|why| format!("{name}: {why}"))?),
            Entry::Playlist => {
                match read_words(&mut entry).and_then(|text| serde_json::from_str(&text).map_err(|e| e.to_string())) {
                    Ok(playlist) => opened.playlist = Some(playlist),
                    Err(why) => opened.ignored.push(tf(
                        "notices.pack.bad_playlist",
                        "the playlist ({error})",
                        &[("error", &why)],
                    )),
                }
            }
            Entry::Song => match read_words(&mut entry)
                .and_then(|text| sp_model::from_json(&text).map_err(|why| crate::load::reason_words(&why)))
            {
                Ok(song) if opened.songs.iter().any(|have| have.id == song.id) => {
                    opened.ignored.push(tf(
                        "notices.pack.second_copy",
                        "{name} (a second copy of a song)",
                        &[("name", &shown(&raw))],
                    ));
                }
                Ok(song) => opened.songs.push(song),
                Err(why) => opened.ignored.push(format!("{} ({why})", shown(&raw))),
            },
            Entry::Theme => match read_words(&mut entry).and_then(|text| Theme::from_json(&text)) {
                Ok(theme) => {
                    opened.themes.insert(theme.id, theme);
                }
                Err(why) => opened.ignored.push(format!("{} ({why})", shown(&raw))),
            },
            Entry::Picture(label) | Entry::Video(label) => {
                let video = crate::media::is_video(Path::new(&label));
                let cap = if video {
                    room.saturating_sub(written)
                } else {
                    LARGEST_PICTURE.min(room.saturating_sub(written))
                };
                let ending = Path::new(&label)
                    .extension()
                    .map_or_else(String::new, |e| format!(".{}", e.to_string_lossy().to_lowercase()));
                let into = staging.join(format!("{}{ending}", Uuid::new_v4()));
                match put_file(&mut entry, &into, cap) {
                    Ok(size) => {
                        written += size;
                        let list = if video { &mut opened.videos } else { &mut opened.pictures };
                        list.insert(label, into);
                    }
                    Err(why) => opened.ignored.push(format!("{} ({why})", shown(&raw))),
                }
            }
        }
    }
    let manifest: serde_json::Value =
        manifest.as_deref().and_then(|text| serde_json::from_str(text).ok()).ok_or_else(not_a_pack)?;
    if manifest.get("format").and_then(|f| f.as_str()) != Some(FORMAT) {
        return Err(not_a_pack());
    }
    let version = manifest.get("version").and_then(serde_json::Value::as_u64).unwrap_or(0);
    if version == 0 || version > VERSION {
        return Err(tf(
            "notices.pack.newer",
            "{name} was made by a newer SoftPresenter (pack version {version}); update SoftPresenter to open it.",
            &[("name", &name), ("version", &version.to_string())],
        ));
    }
    opened.media_items = manifest
        .get("media_items")
        .and_then(|items| serde_json::from_value::<Vec<MediaEntry>>(items.clone()).ok())
        .unwrap_or_default();
    opened.media_playlists = manifest
        .get("media_playlists")
        .and_then(|lists| serde_json::from_value::<Vec<MediaPlaylistEntry>>(lists.clone()).ok())
        .unwrap_or_default();
    Ok(opened)
}

/// Reads a song, theme, manifest or playlist: at most `LARGEST_TEXT`, whatever the entry says.
fn read_words(entry: &mut impl Read) -> Result<String, String> {
    let mut bytes = Vec::new();
    entry.take(LARGEST_TEXT + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LARGEST_TEXT {
        return Err(t("notices.pack.too_large", "too large").to_owned());
    }
    String::from_utf8(bytes).map_err(|_| t("notices.pack.not_text", "not text").to_owned())
}

/// Copies a picture or video out of the pack into `into`: at most `cap` bytes, whatever the
/// entry says. Returns its size.
pub(crate) fn put_file(entry: &mut impl Read, into: &Path, cap: u64) -> Result<u64, String> {
    let mut out = std::fs::File::create(into).map_err(|e| e.to_string())?;
    let copied = std::io::copy(&mut entry.take(cap.saturating_add(1)), &mut out);
    match copied {
        Ok(size) if size <= cap => Ok(size),
        Ok(_) => {
            let _ = std::fs::remove_file(into);
            Err(t("notices.pack.too_large", "too large").to_owned())
        }
        Err(e) => {
            let _ = std::fs::remove_file(into);
            Err(e.to_string())
        }
    }
}

/// The free space on the disk holding `folder`, on any system.
pub(crate) fn free_space(folder: &Path) -> Option<u64> {
    fs4::available_space(folder).ok()
}

/// A name made from a title that every system accepts as a file name: no characters Windows,
/// macOS or Linux refuse, no control characters, no trailing dot or space, not one of the names
/// Windows keeps for itself (CON, NUL, COM1…), and not empty.
pub fn safe_file_name(title: &str) -> String {
    let mut name: String =
        title
            .chars()
            .map(|c| {
                if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                    '-'
                } else {
                    c
                }
            })
            .collect();
    while name.ends_with(['.', ' ']) {
        name.pop();
    }
    let name = name.trim_start().to_owned();
    let stem = name.split('.').next().unwrap_or_default().to_uppercase();
    let kept = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem[3..].chars().all(|c| c.is_ascii_digit()));
    match name {
        name if name.is_empty() => "Untitled".to_owned(),
        name if kept => format!("{name}_"),
        name => name.chars().take(120).collect(),
    }
}

/// The choice made in a dialog of three buttons, as 0, 1 or 2: by the button's words, or by its
/// place on a system whose dialogs answer Yes, No or Cancel. `None` when it was closed.
pub fn three_way(result: rfd::MessageDialogResult, words: [&str; 3]) -> Option<usize> {
    match result {
        rfd::MessageDialogResult::Custom(choice) => words.iter().position(|word| *word == choice),
        rfd::MessageDialogResult::Yes | rfd::MessageDialogResult::Ok => Some(0),
        rfd::MessageDialogResult::No => Some(1),
        rfd::MessageDialogResult::Cancel => Some(2),
    }
}

/// The pictures and videos brought into the library from a pack: what each name in the pack
/// became, and how many files were copied in or found there already.
///
/// Files are put there by a thread, and what shows them is made on the window's: the thread goes
/// through all that will show them first ([`Brought::ahead`]), noting where each file went, and the
/// window's thread then goes the same way ([`Brought::settle`]) with no file looked at any more.
/// What it comes to is kept; a file made for something that didn't come after all goes again.
#[derive(Default)]
pub struct Brought {
    step: Going,
    /// Where each file went, by where it was and the folder it went into.
    placed: HashMap<(PathBuf, PathBuf), Placed>,
    /// Whether each picture opens on this computer.
    opens: HashMap<PathBuf, bool>,
    names: HashMap<String, Option<String>>,
    pub pictures: usize,
    pub videos: usize,
    pub already: usize,
    /// How much more may be copied, in bytes, when there is a most (`bundle::place_file`).
    pub copy_left: Option<u64>,
    /// Set when a file wasn't copied because the most had been reached.
    pub over_the_total: bool,
}

/// How far bringing files in is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Going {
    /// In one go, on one thread: each file is kept as it is put.
    #[default]
    AtOnce,
    /// The files are being put, before what shows them.
    Ahead,
    /// They have been: only what was noted counts.
    Settled,
}

/// What became of a file to be put in the library.
#[derive(Clone, Debug)]
pub(crate) enum Placed {
    /// The library had it.
    There(PathBuf),
    Made(std::sync::Arc<crate::images::Made>),
    /// The most that may be copied had been reached.
    OverTheTotal,
    /// It couldn't be, or may not.
    Not,
}

impl Brought {
    /// For a thread, that puts the files before what shows them is made.
    pub(crate) fn ahead() -> Brought {
        Brought { step: Going::Ahead, ..Brought::default() }
    }

    /// The files are put: from now on, on the window's thread, only what was noted counts, and
    /// what is asked for is kept.
    pub(crate) fn settle(&mut self) {
        self.step = Going::Settled;
        self.names.clear();
        (self.pictures, self.videos, self.already, self.over_the_total) = (0, 0, 0, false);
    }

    /// What was noted so far, to be settled, while this goes on with the files after them: a file
    /// put already isn't put again.
    pub(crate) fn hand_over(&mut self) -> Brought {
        let mut now = Brought { placed: self.placed.clone(), opens: self.opens.clone(), ..Brought::ahead() };
        now.settle();
        now
    }

    /// What became of a file that was put in `dir` already; `None` when it is still to be put.
    pub(crate) fn placed(&mut self, from: &Path, dir: &Path) -> Option<Option<PathBuf>> {
        let settled = self.step == Going::Settled;
        match self.placed.get(&(from.to_owned(), dir.to_owned())) {
            Some(Placed::There(path)) => {
                self.already += usize::from(settled);
                Some(Some(path.clone()))
            }
            Some(Placed::Made(made)) => {
                if settled && made.keep() {
                    let count = if crate::media::is_video(made.path()) { &mut self.videos } else { &mut self.pictures };
                    *count += 1;
                }
                Some(Some(made.path().to_owned()))
            }
            Some(Placed::OverTheTotal) => {
                self.over_the_total = true;
                Some(None)
            }
            Some(Placed::Not) => Some(None),
            None => settled.then(|| {
                crate::applog::problem("import", &format!("{} wasn't put in the library ahead", from.display()));
                None
            }),
        }
    }

    /// Notes what became of a file; gives where it is.
    pub(crate) fn note(&mut self, from: &Path, dir: &Path, placed: Placed) -> Option<PathBuf> {
        let at = match &placed {
            Placed::There(path) => Some(path.clone()),
            Placed::Made(made) => {
                if self.step == Going::AtOnce {
                    made.keep();
                }
                Some(made.path().to_owned())
            }
            Placed::OverTheTotal | Placed::Not => None,
        };
        // (In one go nothing is noted: a file put again is found there by its contents.)
        if self.step != Going::AtOnce {
            self.placed.insert((from.to_owned(), dir.to_owned()), placed);
        }
        at
    }

    /// The file with the same contents that was put in `dir` for this already, which nobody else
    /// finds there until it is kept ([`same_file_in`]).
    pub(crate) fn same_of_ours(&self, from: &Path, dir: &Path) -> Option<Placed> {
        let size = |file: &Path| std::fs::metadata(file).ok().map(|meta| meta.len());
        let ours = self.placed.iter().find(|((_, into), placed)| match placed {
            Placed::Made(made) => into == dir && size(made.path()) == size(from) && same_contents(made.path(), from),
            _ => false,
        });
        ours.map(|(_, placed)| placed.clone())
    }

    /// Where a file to be put is now, if it was moved into another folder of the library already.
    fn moved(&self, from: &Path) -> Option<PathBuf> {
        self.placed.iter().find_map(|((was, _), placed)| match placed {
            Placed::Made(made) if was == from => Some(made.path().to_owned()),
            _ => None,
        })
    }

    /// A file turned out not to be one that can be shown; `made` now, it goes again.
    pub(crate) fn take_back(&mut self, from: &Path, dir: &Path, made: Option<&Path>) {
        self.placed.insert((from.to_owned(), dir.to_owned()), Placed::Not);
        if let Some(made) = made {
            let _ = std::fs::remove_file(made);
        }
    }

    /// Whether a picture put in the library opens on this computer.
    pub(crate) fn picture_opens(&mut self, path: &Path) -> bool {
        match self.step {
            Going::Settled => self.opens.get(path).copied().unwrap_or(false),
            _ => *self.opens.entry(path.to_owned()).or_insert_with(|| crate::media::picture_opens_here(path)),
        }
    }
}

/// Where a song or theme from a pack points at a picture or video: only at one the pack itself
/// holds, copied into the library (pictures in Images, videos in Media) under a name the app
/// makes, or the same file the library has already (by its contents), so opening a pack again
/// adds nothing twice. A video the pack left out stays named, shown as missing. Anything else
/// (a path on the computer, `..`, a picture the pack doesn't have) is `None`: the object goes.
pub fn bring_file(file: &str, opened: &Opened, library: &Path, brought: &mut Brought) -> Option<String> {
    if let Some(done) = brought.names.get(file) {
        return done.clone();
    }
    let named = match file.strip_prefix(MEDIA_PREFIX) {
        Some(name) if plain(name).is_some() => match opened.videos.get(name) {
            Some(from) => {
                place(from, name, &library.join("Media"), brought, true).map(|n| format!("{MEDIA_PREFIX}{n}"))
            }
            // Left out of the pack: kept, so the slide shows the video as missing.
            None => Some(file.to_owned()),
        },
        None if plain(file).is_some() => {
            opened.pictures.get(file).and_then(|from| place(from, file, &library.join("Images"), brought, false))
        }
        _ => None,
    };
    brought.names.insert(file.to_owned(), named.clone());
    named
}

/// Puts a picture or video from the pack in `dir`: the file there with the same contents if
/// there is one, else a copy under a new name. Returns its name there.
pub(crate) fn place(from: &Path, label: &str, dir: &Path, brought: &mut Brought, video: bool) -> Option<String> {
    let named = |path: PathBuf| path.file_name().map(|name| name.to_string_lossy().into_owned());
    if let Some(done) = brought.placed(from, dir) {
        return done.and_then(named);
    }
    crate::bringing::window_reads("a song pack's file put in the library");
    let placed = place_now(from, label, dir, brought, video);
    brought.note(from, dir, placed).and_then(named)
}

fn place_now(from: &Path, label: &str, dir: &Path, brought: &mut Brought, video: bool) -> Placed {
    let moved = brought.moved(from).filter(|_| !from.exists());
    let from = moved.as_deref().unwrap_or(from);
    if let Some(ours) = brought.same_of_ours(from, dir) {
        return ours;
    }
    if let Some(same) = same_file_in(dir, from) {
        brought.already += 1;
        return Placed::There(dir.join(same));
    }
    // The ending is the pack's name's (checked to be a picture's or a video's when it was read).
    let ending =
        Path::new(label).extension().map_or_else(String::new, |e| format!(".{}", e.to_string_lossy().to_lowercase()));
    let made = crate::images::Made::new(dir.join(format!("{}{ending}", Uuid::new_v4())));
    let to = made.path();
    let copied = || std::fs::copy(from, to).map(|_| ());
    let put = std::fs::create_dir_all(dir)
        .and_then(|()| if moved.is_some() { copied() } else { std::fs::rename(from, to).or_else(|_| copied()) });
    if put.is_err() {
        return Placed::Not;
    }
    if video {
        brought.videos += 1;
    } else {
        brought.pictures += 1;
    }
    Placed::Made(made)
}

/// The name of a file directly in `dir` with the same contents as `file`, if there is one. (Not
/// a copy that nothing shows yet, which may be deleted again.)
#[track_caller]
pub(crate) fn same_file_in(dir: &Path, file: &Path) -> Option<String> {
    crate::bringing::window_reads("a file looked for in the library by its contents");
    let size = std::fs::metadata(file).ok()?.len();
    std::fs::read_dir(dir).ok()?.flatten().find_map(|entry| {
        let meta = entry.metadata().ok()?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let kept = meta.is_file() && meta.len() == size && !crate::images::is_not_kept_yet(&entry.path());
        (kept && same_contents(&entry.path(), file)).then_some(name)
    })
}

#[track_caller]
pub(crate) fn same_contents(a: &Path, b: &Path) -> bool {
    crate::bringing::window_reads("two files compared");
    let (Ok(a), Ok(b)) = (std::fs::File::open(a), std::fs::File::open(b)) else { return false };
    let (mut a, mut b) = (std::io::BufReader::new(a), std::io::BufReader::new(b));
    let (mut left, mut right) = (vec![0u8; 64 * 1024], vec![0u8; 64 * 1024]);
    loop {
        let (Some(n), Some(m)) = (fill(&mut a, &mut left), fill(&mut b, &mut right)) else { return false };
        if n != m || left[..n] != right[..m] {
            return false;
        }
        if n < left.len() {
            return true;
        }
    }
}

/// Reads until `buffer` is full or the file ends; how much was read, or `None` on an error.
fn fill(from: &mut impl Read, buffer: &mut [u8]) -> Option<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        match from.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
    Some(filled)
}

/// A media bin item from a pack: its file (only one the pack holds) put in the library's Media
/// folder, or the file there with the same contents. Returns where it is.
pub fn bring_media_item(entry: &MediaEntry, opened: &Opened, library: &Path, brought: &mut Brought) -> Option<PathBuf> {
    let (folder, name) = entry.file.split_once('/')?;
    let name = plain(name)?;
    let (from, video) = match folder {
        "images" => (opened.pictures.get(name)?, false),
        "media" => (opened.videos.get(name)?, true),
        _ => return None,
    };
    let dir = library.join("Media");
    place(from, name, &dir, brought, video).map(|placed| dir.join(placed))
}

/// Points every picture and video of a song from a pack at the library's copies (see
/// `bring_file`); an object naming anything else is taken off its slide.
pub fn bring_song_files(song: &mut Presentation, opened: &Opened, library: &Path, brought: &mut Brought) {
    for group in &mut song.groups {
        for slide in &mut group.slides {
            bring_objects(&mut slide.objects, opened, library, brought);
        }
    }
}

/// The files this computer shows already that a song file may name wherever they are: the media
/// bin's, and those of the library's songs kept elsewhere (a church may keep its media on a server).
pub struct Known {
    bin: HashSet<PathBuf>,
    shown: HashSet<String>,
}

impl Known {
    pub fn of<'a>(bin: impl IntoIterator<Item = PathBuf>, songs: impl IntoIterator<Item = &'a Presentation>) -> Known {
        let shown = songs.into_iter().flat_map(files_shown).filter(|file| !is_here(file)).map(str::to_owned).collect();
        Known { bin: bin.into_iter().collect(), shown }
    }

    pub fn has(&self, file: &str) -> bool {
        self.shown.contains(file)
            || self.bin.contains(Path::new(file))
            || crate::images::resolve(file).is_some_and(|path| self.bin.contains(&path))
    }
}

/// The files of the pictures and videos a song shows, as it names them.
pub fn files_shown(song: &Presentation) -> impl Iterator<Item = &str> {
    song.slides().flat_map(|(_, slide)| &slide.objects).filter_map(|object| match &object.kind {
        ObjectKind::Image { file, .. } => Some(file.as_str()),
        _ => None,
    })
}

/// Whether a picture or video's `file` can only be of this computer: a name in the library's
/// folders, or a whole path that stays on the computer ([`crate::pro_media::stays_on_any_computer`]).
fn is_here(file: &str) -> bool {
    file.is_empty()
        || file.split('/').all(|part| plain(part).is_some())
        || crate::pro_media::stays_on_any_computer(file)
}

/// A picture or video left out of a song: its name for people, and the file its box names now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftOut {
    pub name: String,
    pub file: String,
}

/// Holds a song from a file by itself, which brings no pictures or videos with it, to those of
/// this computer ([`is_here`]) and those `known` here ([`Known`]; asked only of others). Any other
/// is shown as missing under its own name, and a file for it can then be chosen in the editor.
/// Returns each of those once.
///
/// A missing one's box names a file the library can't have: the same each time for the same file,
/// so a song read again compares as it was.
pub fn hold_song_files(song: &mut Presentation, mut known: impl FnMut(&str) -> bool) -> Vec<LeftOut> {
    let mut left_out = Vec::new();
    let mut seen = HashSet::new();
    for object in song.groups.iter_mut().flat_map(|group| &mut group.slides).flat_map(|slide| &mut slide.objects) {
        let ObjectKind::Image { file, file_name, .. } = &mut object.kind else { continue };
        if is_here(file) || known(file) {
            continue;
        }
        let own_name = file.rsplit(['/', '\\']).next().and_then(plain);
        let ending = own_name
            .and_then(|name| Path::new(name).extension()?.to_str())
            .filter(|ending| ending.len() <= 8 && ending.chars().all(|c| c.is_ascii_alphanumeric()))
            .map_or_else(String::new, |ending| format!(".{}", ending.to_lowercase()));
        let name = own_name.unwrap_or(&object.name).to_owned();
        *file = format!("{MEDIA_PREFIX}{}{ending}", crate::song_ids::id_from(&[b"left out", file.as_bytes()]));
        file_name.get_or_insert_with(|| name.clone());
        if seen.insert(file.clone()) {
            left_out.push(LeftOut { name, file: file.clone() });
        }
    }
    left_out
}

/// The same as [`bring_song_files`] for a theme from a pack.
pub fn bring_theme_files(theme: &mut Theme, opened: &Opened, library: &Path, brought: &mut Brought) {
    for template in theme.all_templates_mut() {
        bring_objects(&mut template.objects, opened, library, brought);
    }
    theme.background_picture =
        theme.background_picture.take().and_then(|picture| bring_file(&picture, opened, library, brought));
    if theme.background_picture.is_none() {
        theme.background_picture_name = None;
    }
}

fn bring_objects(objects: &mut Vec<sp_model::Object>, opened: &Opened, library: &Path, brought: &mut Brought) {
    objects.retain_mut(|object| match &mut object.kind {
        ObjectKind::Image { file, .. } => match bring_file(file, opened, library, brought) {
            Some(named) => {
                *file = named;
                true
            }
            None => false,
        },
        // A web page box from another computer comes only with an address SoftPresenter would
        // open anyway (https), so nothing else is ever loaded from a pack.
        ObjectKind::Web { url } => sp_video::web::allowed(url),
        _ => true,
    });
}

/// What to do with a song from a pack that the library has already (the same id).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Same {
    Skip,
    Replace,
    KeepBoth,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Files are put in the library ahead of what shows them: what something comes to show is kept,
    /// two that are the same are one, and the rest goes again.
    #[test]
    fn what_is_put_ahead_stays_only_once_something_shows_it() {
        let dir = std::env::temp_dir().join(format!("sp-pack-ahead-{}", Uuid::new_v4()));
        let media = dir.join("Media");
        std::fs::create_dir_all(&media).unwrap();
        let file = |name: &str, holds: &str| {
            std::fs::write(dir.join(name), holds).unwrap();
            dir.join(name)
        };
        let (sky, same, sea) = (file("Sky.png", "sky"), file("Again.png", "sky"), file("Sea.png", "sea"));
        let copy = |from: &Path, brought: &mut Brought| {
            let name = from.file_name().unwrap().to_string_lossy().into_owned();
            crate::bundle::place_file(from, &name, false, &media, brought, crate::bundle::Placing::Copy)
        };
        let mut brought = Brought::ahead();
        for from in [&sky, &same, &sea] {
            copy(from, &mut brought).unwrap();
        }
        assert_eq!(std::fs::read_dir(&media).unwrap().count(), 2);
        assert!(same_file_in(&media, &sky).is_none(), "nobody else takes one that may go again");
        let mut settled = brought.hand_over();
        drop(brought);
        // The sources needn't be there any more.
        std::fs::remove_file(&sky).unwrap();
        let first = copy(&sky, &mut settled);
        assert_eq!(first, Some(media.join("Sky.png")));
        assert_eq!(copy(&same, &mut settled), first);
        assert_eq!((settled.pictures, copy(&dir.join("Never.png"), &mut settled)), (1, None));
        drop(settled);
        assert_eq!(std::fs::read_dir(&media).unwrap().count(), 1, "the sea was never shown");
        assert!(same_file_in(&media, &same).is_some());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn packs_omit_voxlive_displays_from_songs_and_themes() {
        use crate::i18n::{Language, with_language};

        let paid = "https://voxlive.app/listen/grace/screen/abc2345";
        let free = "https://example.com/clock";
        let boxes = || vec![Object::web(paid.to_owned()), Object::web(free.to_owned())];
        let mut theme = Theme::builtin();
        theme.id = Uuid::new_v4();
        theme.templates[0].objects = boxes();
        let mut version_template = theme.templates[0].clone();
        version_template.objects = vec![Object::web(format!("{paid}?demo=1"))];
        theme.versions.push(sp_model::ThemeVersion {
            id: Uuid::new_v4(),
            name: "Stream".to_owned(),
            templates: vec![version_template],
        });
        let mut song = sp_model::parse_song_text("River Song", "Light rises");
        song.theme = Some(theme.id);
        song.groups[0].slides[0].objects.extend(boxes());
        let song_entry = format!("songs/{}.sppres", song.id);
        let theme_entry = format!("themes/{}.sptheme", theme.id);
        let export = Export::plan(vec![song], &[theme], None, |_| None, &|_| None, |_| None);

        let dir = std::env::temp_dir().join(format!("sp-pack-voxlive-{}", Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let pack = dir.join("Sunday.sppack");
        let summary = with_language(Language::English, || export.write(&pack)).unwrap();
        assert!(summary.contains("3 VoxLive live displays left out: connect VoxLive on the other computer."));
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&pack).unwrap()).unwrap();
        for name in [&song_entry, &theme_entry] {
            let mut json = String::new();
            zip.by_name(name).unwrap().read_to_string(&mut json).unwrap();
            assert!(!json.contains("abc2345") && json.contains(free), "{name}");
        }
        drop(zip);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_the_kinds_of_entry_a_pack_holds_are_read() {
        assert_eq!(classify("manifest.json"), Some(Entry::Manifest));
        assert_eq!(classify("songs/abc.sppres"), Some(Entry::Song));
        assert_eq!(classify("themes/abc.sptheme"), Some(Entry::Theme));
        assert_eq!(classify("images/a.png"), Some(Entry::Picture("a.png".to_owned())));
        assert_eq!(classify("media/a.mp4"), Some(Entry::Video("a.mp4".to_owned())));
        for bad in [
            "../songs/a.sppres",
            "songs/../a.sppres",
            "/songs/a.sppres",
            "songs/sub/a.sppres",
            "songs/.hidden.sppres",
            "songs/a.txt",
            "images/a.mp4",
            "media/a.png",
            "images/..",
            "images/a\\b.png",
            "images/C:a.png",
            "other.json",
            "songs/",
        ] {
            assert_eq!(classify(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_song_from_timelychurch_goes_into_a_pack_without_its_mark_and_a_catalog_song_keeps_its() {
        let mark = |source: &str| sp_model::CatalogOrigin {
            source: source.to_owned(),
            key: "church.example.org/song/57".to_owned(),
            language: String::new(),
            second: None,
            text_hash: String::new(),
            made_hash: String::new(),
            added: "2026-11-24".to_owned(),
            newer: None,
            gone: false,
        };
        let song = |source: &str| Presentation {
            id: Uuid::new_v4(),
            title: "Song".to_owned(),
            groups: Vec::new(),
            copyright: sp_model::Copyright::default(),
            theme: None,
            arrangement: None,
            arrangements: Vec::new(),
            loops: false,
            transition: None,
            catalog: Some(Box::new(mark(source))),
        };
        let export = Export::plan(
            vec![song(crate::timelychurch::SOURCE), song("worshipleaderapp"), song(crate::free_songbooks::SOURCE)],
            &[],
            None,
            |_| None,
            &|_| None,
            |_| None,
        );
        assert_eq!(export.songs[0].catalog, None, "the church's TimelyChurch stays at home");
        assert_eq!(export.songs[1].catalog.as_ref().map(|m| m.source.as_str()), Some("worshipleaderapp"));
        assert_eq!(export.songs[2].catalog, None, "a songbook installed here stays here");
    }

    #[test]
    fn a_pack_whose_playlist_holds_a_video_or_a_placeholder_is_version_2_and_others_1() {
        let playlist = |items: Vec<Item>| PlaylistFile { name: "Sunday".to_owned(), items };
        let plan =
            |items: Vec<Item>| Export::plan(Vec::new(), &[], Some(playlist(items)), |_| None, &|_| None, |_| None);
        let songs_only = plan(vec![Item::Header { name: "Worship".to_owned() }]);
        assert_eq!(songs_only.version(), 1, "an older SoftPresenter opens it");
        let with_placeholder = plan(vec![Item::Placeholder { name: "Sermon slides".to_owned() }]);
        assert_eq!(with_placeholder.version(), 2);
        let gone = Uuid::new_v4();
        let with_video = plan(vec![Item::Media { id: gone, name: "Walk-in.mp4".to_owned() }]);
        assert_eq!((with_video.version(), with_video.missing), (2, 1), "a video not on this computer is counted");
    }

    /// A song file by itself keeps the pictures and videos of this computer, however they are
    /// named there; the rest are shown as missing. The same on every system.
    #[test]
    fn a_song_file_keeps_only_the_pictures_and_videos_of_this_computer() {
        // What the box shows once the song is held, by its file and file name, and what is said.
        let held = |file: &str, known: &str| {
            let mut song = sp_model::parse_song_text("Harbour", "[Verse 1]\nLight");
            song.groups[0].slides[0].objects.push(Object::image(file.to_owned(), "Box".to_owned(), 16, 9));
            let left_out = hold_song_files(&mut song, |file| file == known);
            assert_eq!(hold_song_files(&mut song, |file| file == known), [], "{file}: held once is held");
            let objects = std::mem::take(&mut song.groups[0].slides[0].objects);
            assert!(objects.iter().any(|object| matches!(object.kind, ObjectKind::Text { .. })), "its words stay");
            let shown = objects.into_iter().find_map(|object| match object.kind {
                ObjectKind::Image { file, file_name, .. } => Some((file, file_name)),
                _ => None,
            });
            (shown.expect("its box stays"), left_out)
        };
        // Missing under this name: a file no library has, the same each time.
        let assert_missing = |file: &str, name: &str, ending: &str| {
            let ((shown, file_name), left_out) = held(file, "none");
            let id = shown.strip_prefix(MEDIA_PREFIX).and_then(|shown| shown.strip_suffix(ending));
            assert!(id.is_some_and(|id| Uuid::parse_str(id).is_ok()), "{file}: {shown}");
            assert_eq!(file_name.as_deref(), Some(name), "{file}");
            assert_eq!(held(file, "none").0.0, shown, "{file}, held again");
            assert_eq!(left_out, [LeftOut { name: name.to_owned(), file: shown }], "{file}");
        };
        for file in [
            "",
            "0b5e.png",
            "Media/Walk-in.mp4",
            "/Users/ann/Movies/Walk-in.mp4",
            "/Volumes/Church/Who am I?.mp4",
            "/home/ann/Walk-in.mp4",
            r"C:\Users\Ann\Walk-in.mp4",
            "d:/Church/Walk-in.mp4",
        ] {
            assert_eq!(held(file, "none"), ((file.to_owned(), None), Vec::new()), "{file}");
        }
        for folder in [
            r"\\server\share\",
            "//server/share/",
            r"\/server\share\",
            r"/\server\share\",
            "///server/share/",
            r"\\?\UNC\server\share\",
            r"\\?\C:\Users\",
            "//?/UNC/server/share/",
            "/??/UNC/server/share/",
            r"\??\UNC\server\share\",
            r"\\.\UNC\server\share\",
            r"\\.\C:\",
            "file://server/share/",
            "FILE:///C:/",
            "http://server/",
            "/net/server/",
            "/./NET/server/",
            "/Network/Servers/",
            "Media//server/",
            r"Media/\\server\",
            "Media/../../",
            "../",
            r"C:\..\",
            "/Users/../../net/",
            r"\Users\",
            r"C:folder\",
        ] {
            let file = format!("{folder}Sky.png");
            assert_missing(&file, "Sky.png", ".png");
            // One this computer shows already stays, wherever it is.
            assert_eq!(held(&file, &file), ((file.clone(), None), Vec::new()), "{file}, known here");
        }
        // With no file name of its own, it is missing under its box's name.
        for file in ["//server/share/", r"\\server\a.png:b.png", "C:Sky.png", "//server/share/.."] {
            assert_missing(file, "Box", "");
        }
    }

    /// What the media bin or another song shows may be named wherever it is.
    #[test]
    fn a_song_file_may_name_what_this_computer_shows_from_a_server() {
        let mut song = sp_model::parse_song_text("Harbour", "[Verse 1]\nLight");
        for file in ["//server/share/Sky.png", "/Users/ann/Here.png"] {
            song.groups[0].slides[0].objects.push(Object::image(file.to_owned(), "Box".to_owned(), 16, 9));
        }
        let known = Known::of([PathBuf::from("//server/share/Walk-in.mp4")], [&song]);
        assert!(known.has("//server/share/Sky.png") && known.has("//server/share/Walk-in.mp4"));
        assert!(!known.has("//server/share/Rain.png") && !known.has("Sky.png"));
        assert_eq!(known.shown.len(), 1, "what may be named anyway isn't gathered");
        assert_eq!(hold_song_files(&mut song.clone(), |file| known.has(file)), []);
    }

    #[test]
    fn a_picture_or_video_is_only_ever_one_the_pack_holds() {
        let dir = std::env::temp_dir().join(format!("sp-pack-bring-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let staging = dir.join("staging");
        let library = dir.join("library");
        std::fs::create_dir_all(&staging).unwrap();
        std::fs::write(staging.join("p"), [1u8]).unwrap();
        std::fs::write(staging.join("v"), [2u8]).unwrap();
        let opened = Opened {
            name: "Test.sppack".to_owned(),
            songs: Vec::new(),
            themes: HashMap::new(),
            pictures: HashMap::from([("a.png".to_owned(), staging.join("p"))]),
            videos: HashMap::from([("b.mp4".to_owned(), staging.join("v"))]),
            playlist: None,
            media_items: Vec::new(),
            media_playlists: Vec::new(),
            ignored: Vec::new(),
            staging: staging.clone(),
        };
        let mut brought = Brought::default();
        let picture = bring_file("a.png", &opened, &library, &mut brought).unwrap();
        assert!(library.join("Images").join(&picture).is_file() && picture.ends_with(".png") && picture != "a.png");
        assert_eq!(bring_file("a.png", &opened, &library, &mut brought).unwrap(), picture, "once");
        let video = bring_file("Media/b.mp4", &opened, &library, &mut brought).unwrap();
        assert!(video.starts_with(MEDIA_PREFIX) && library.join(&video).is_file());
        assert_eq!((brought.pictures, brought.videos), (1, 1));
        // A video the pack left out stays named, shown as missing.
        assert_eq!(
            bring_file("Media/left-out.mp4", &opened, &library, &mut brought).as_deref(),
            Some("Media/left-out.mp4")
        );
        for hostile in
            ["/etc/passwd", "../a.png", "Media/../a.png", "Media/sub/x.mp4", "missing.png", "Images/a.png", ""]
        {
            assert_eq!(bring_file(hostile, &opened, &library, &mut brought), None, "{hostile}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_the_library_has_already_is_not_copied_again() {
        let dir = std::env::temp_dir().join(format!("sp-pack-again-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let library = dir.join("library");
        std::fs::create_dir_all(library.join("Images")).unwrap();
        let picture: Vec<u8> = (0..200_000u32).map(|n| (n % 251) as u8).collect();
        std::fs::write(library.join("Images/mine.png"), &picture).unwrap();
        std::fs::write(library.join("Images/other.png"), vec![0u8; picture.len()]).unwrap();
        let staging = dir.join("staging");
        std::fs::create_dir_all(&staging).unwrap();
        std::fs::write(staging.join("p"), &picture).unwrap();
        let opened = Opened {
            name: "Test.sppack".to_owned(),
            songs: Vec::new(),
            themes: HashMap::new(),
            pictures: HashMap::from([("x.png".to_owned(), staging.join("p"))]),
            videos: HashMap::new(),
            playlist: None,
            media_items: Vec::new(),
            media_playlists: Vec::new(),
            ignored: Vec::new(),
            staging,
        };
        let mut brought = Brought::default();
        assert_eq!(bring_file("x.png", &opened, &library, &mut brought).as_deref(), Some("mine.png"));
        assert_eq!((brought.pictures, brought.already), (0, 1));
        assert_eq!(std::fs::read_dir(library.join("Images")).unwrap().count(), 2, "nothing added");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn names_from_titles_work_on_every_system() {
        assert_eq!(safe_file_name("Sunday: 10am / Main?"), "Sunday- 10am - Main-");
        assert_eq!(safe_file_name("Joy <live> \"v2\"*|"), "Joy -live- -v2---");
        assert_eq!(safe_file_name("Amen. "), "Amen");
        assert_eq!(safe_file_name("con"), "con_");
        assert_eq!(safe_file_name("COM1.sppack"), "COM1.sppack_");
        assert_eq!(safe_file_name("Command"), "Command");
        assert_eq!(safe_file_name(" ... "), "Untitled");
        assert_eq!(safe_file_name("Благословений потоки"), "Благословений потоки");
    }

    #[test]
    fn a_pack_written_here_opens_the_same_anywhere() {
        let dir = std::env::temp_dir().join(format!("sp-pack-round-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("picture.png"), [137u8, 80, 78, 71]).unwrap();
        std::fs::write(dir.join("clip.mp4"), vec![7u8; 5000]).unwrap();
        let mut song = sp_model::parse_song_text("River Song", "Light rises\n\nEvening falls\n");
        song.groups[0].slides[0].objects.push(sp_model::Object::image("a.png".to_owned(), "Picture".to_owned(), 4, 3));
        song.groups[0].slides[0].objects.push(sp_model::Object::image(
            format!("{MEDIA_PREFIX}b.mp4"),
            "Video".to_owned(),
            4,
            3,
        ));
        let export = Export {
            songs: vec![song.clone()],
            themes: Vec::new(),
            pictures: vec![("a.png".to_owned(), dir.join("picture.png"))],
            videos: vec![("b.mp4".to_owned(), dir.join("clip.mp4"))],
            videos_left_out: Vec::new(),
            voxlive_left_out: 0,
            playlist: Some(PlaylistFile {
                name: "Sunday".to_owned(),
                items: vec![Item::song(song.id.to_string(), song.title.clone())],
            }),
            media_items: Vec::new(),
            media_playlists: Vec::new(),
            missing: 0,
        };
        let pack = dir.join("Sunday.sppack");
        assert!(export.write(&pack).unwrap().contains("1 song"));
        // Entry names use / only, as zip files must, so any system reads them the same way.
        let names: Vec<String> = {
            let mut zip = zip::ZipArchive::new(std::fs::File::open(&pack).unwrap()).unwrap();
            (0..zip.len()).map(|at| zip.by_index(at).unwrap().name().unwrap().into_owned()).collect()
        };
        assert!(names.iter().all(|name| !name.contains('\\') && !name.starts_with('/')), "{names:?}");
        let opened = open(&pack, &dir.join("staging")).unwrap();
        assert_eq!(opened.songs, vec![song.clone()]);
        assert_eq!(opened.playlist.as_ref().map(|p| p.name.as_str()), Some("Sunday"));
        assert!(opened.ignored.is_empty(), "{:?}", opened.ignored);
        // Brought into a library, a picture and a video are named the same way on every system.
        let mut brought = Brought::default();
        let mut copy = opened.songs[0].clone();
        bring_song_files(&mut copy, &opened, &dir.join("library"), &mut brought);
        let files: Vec<String> = copy.groups[0].slides[0]
            .objects
            .iter()
            .filter_map(|object| match &object.kind {
                ObjectKind::Image { file, .. } => Some(file.clone()),
                _ => None,
            })
            .collect();
        assert!(dir.join("library").join("Images").join(&files[0]).is_file(), "{files:?}");
        assert!(
            files[1].starts_with(MEDIA_PREFIX)
                && dir.join("library").join("Media").join(&files[1][MEDIA_PREFIX.len()..]).is_file()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_pack_copied_in_part_is_told_as_that_and_another_file_as_no_pack() {
        use crate::i18n::{Language, with_language};
        let folder = crate::whole_file::tests::TestDir::new("pack-cut");
        let dir = &folder.0;
        let export = Export {
            songs: vec![sp_model::parse_song_text("River Song", "Light rises\n\nEvening falls\n")],
            themes: Vec::new(),
            pictures: Vec::new(),
            videos: Vec::new(),
            videos_left_out: Vec::new(),
            voxlive_left_out: 0,
            playlist: None,
            media_items: Vec::new(),
            media_playlists: Vec::new(),
            missing: 0,
        };
        let pack = dir.join("Sunday.sppack");
        export.write(&pack).unwrap();
        assert!(!dir.join("Sunday.sppack.part").exists());
        let whole = std::fs::read(&pack).unwrap();
        let said = |bytes: &[u8]| {
            let file = dir.join("Copied.sppack");
            std::fs::write(&file, bytes).unwrap();
            with_language(Language::English, || open(&file, &dir.join("staging"))).map(|_| ()).unwrap_err()
        };
        let part = "Copied.sppack is not complete: only part of it was copied or downloaded. Copy it here again.";
        for end in [0, 3, 20, 35, 200, whole.len() / 2, whole.len() - 30] {
            assert_eq!(said(&whole[..end]), part, "the first {end} bytes");
        }
        // The room for it made, and only its start filled in, or nothing.
        let mut half = whole.clone();
        half[whole.len() / 2..].fill(0);
        assert_eq!(said(&half), part);
        assert_eq!(said(&vec![0; whole.len()]), part);
        let none = "Copied.sppack isn't a SoftPresenter song pack.";
        assert_eq!(said(b"a letter somebody named so"), none);
        assert_eq!(said(b"PK\x03\x04 and then the start of another zip altogether"), none);
        assert!(open(&pack, &dir.join("staging")).is_ok());
    }

    #[test]
    fn sizes_read_as_words() {
        assert_eq!(size_words(340 * 1024 * 1024), "340 MB");
        assert_eq!(size_words(1288 * 1024 * 1024), "1.3 GB");
        assert_eq!(size_words(10), "1 MB");
    }
}
