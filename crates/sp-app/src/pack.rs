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

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use serde::{Deserialize, Serialize};
use sp_model::{MediaItem, Object, ObjectKind, Presentation, ShowAction, Theme, Uuid, VideoEnd, VideoSettings};

use crate::bundle::Placing;
use crate::i18n::{quoted, t, tf, tn};
use crate::media;
use crate::pack_look::Thing;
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
/// picture, it may hold. A pack that this wouldn't open isn't written ([`Export::cant_be_opened`]).
const MOST_ENTRIES: usize = 20_000;
const LARGEST_TEXT: u64 = 16 * 1024 * 1024;
/// The largest song or theme that 1.1.0, and any version before it, reads from a pack.
const LARGEST_TEXT_TO_1_1_0: u64 = 5 * 1024 * 1024;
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
    /// Where a video starts and ends, and what it does then. Always written for a video; missing
    /// from a pack made before it was, which says nothing of it. (A SoftPresenter from before
    /// passes over it.)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<VideoSettings>,
}

/// No video is longer than a day: a point past it is none.
const LONGEST_VIDEO: f64 = 86_400.0;

/// A video's settings with only the points a video can have, whatever a pack says.
fn with_real_points(video: VideoSettings) -> VideoSettings {
    let real = |at: Option<f64>| at.filter(|at| *at > 0.0 && *at <= LONGEST_VIDEO);
    let range = sp_video::PlaybackRange { starts_at: real(video.starts_at), ends_at: real(video.ends_at) };
    let (start, ends_at) = range.bounds(None);
    VideoSettings { starts_at: Some(start).filter(|start| *start > 0.0), ends_at, ..video }
}

impl MediaEntry {
    /// The item it is in the media bin here, with its file at `path`.
    pub(crate) fn item(&self, path: PathBuf) -> MediaItem {
        let name = self.name.chars().filter(|c| !c.is_control()).collect();
        let mut item = MediaItem::new(name, path).with_fit(self.fit);
        item.looping = self.looping;
        if media::is_video(&item.path) {
            item.video = self.video.map(with_real_points).unwrap_or_default();
        }
        item
    }

    /// Whether a video here starts, ends and goes on after its end as this one. (A pack that
    /// doesn't say is never different by it.)
    pub(crate) fn plays_as(&self, here: &MediaItem) -> bool {
        let Some(home) = self.video else { return true };
        // With nothing chosen for its end, it loops on the Announcements layer whatever it is set to.
        let at_end = |video: VideoSettings, looping: bool| {
            (video.end_action.unwrap_or(VideoEnd::from_looping(looping)), video.end_action.unwrap_or(VideoEnd::Loop))
        };
        // (To the hundredth of a second: a point can come out of a file a hair from what went in.)
        let hundredths = |at: Option<f64>| at.map(|at| (at * 100.0).round());
        let points = |video: VideoSettings| {
            let video = with_real_points(video);
            (hundredths(video.starts_at), hundredths(video.ends_at))
        };
        at_end(home, self.looping) == at_end(here.video, here.looping) && points(home) == points(here.video)
    }
}

/// A media playlist in a pack's playlist (an announcement loop, say): its name and the media bin
/// items in it, in order, by their ids among the pack's `media_items`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MediaPlaylistEntry {
    pub id: Uuid,
    pub name: String,
    pub items: Vec<Uuid>,
    /// How it plays. Always written; missing from a pack made before it was, which says nothing
    /// of it. (A SoftPresenter from before passes over it.)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<ListSettings>,
}

/// How a media playlist of a pack plays: its time for each picture ([`media::PICTURE_SECONDS`]
/// without), and what it keeps of single items of its own.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    seconds: Option<u32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    items: BTreeMap<Uuid, ItemSettings>,
}

/// One item of it: switched off, and the time it has of its own, in seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct ItemSettings {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    off: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    seconds: Option<u32>,
}

impl ItemSettings {
    fn of(playlist: &media::Playlist, file: &Path) -> ItemSettings {
        ItemSettings { off: playlist.is_off(file), seconds: playlist.own_seconds(file).map(in_reach) }
    }
}

/// A time as a media playlist can have it, whatever a pack says.
fn in_reach(seconds: u32) -> u32 {
    seconds.clamp(1, media::LONGEST_PICTURE)
}

impl MediaPlaylistEntry {
    /// A media playlist of this computer, with the `members` of it that are in the media bin (each
    /// one's id there, and its file). A folder it follows isn't named: that is a path.
    pub fn of<'a>(
        playlist: &media::Playlist,
        members: impl IntoIterator<Item = (Uuid, &'a Path)>,
    ) -> MediaPlaylistEntry {
        let mut settings = ListSettings { seconds: playlist.seconds, items: BTreeMap::new() };
        let mut items = Vec::new();
        for (id, file) in members {
            let own = ItemSettings::of(playlist, file);
            if own != ItemSettings::default() {
                settings.items.insert(id, own);
            }
            items.push(id);
        }
        MediaPlaylistEntry { id: playlist.id, name: playlist.name.clone(), items, settings: Some(settings) }
    }

    fn own(&self, item: Uuid) -> ItemSettings {
        let own = self.settings.as_ref().and_then(|settings| settings.items.get(&item)).copied().unwrap_or_default();
        ItemSettings { seconds: own.seconds.map(in_reach), ..own }
    }

    /// Fills a playlist made here with the items that came, each with the file it is here, to play
    /// as at home.
    pub(crate) fn fill(&self, made: &mut media::Playlist, came: Vec<(Uuid, PathBuf)>) {
        made.seconds = self.settings.as_ref().and_then(|settings| settings.seconds).map(in_reach);
        for (id, file) in came {
            let ItemSettings { off, seconds } = self.own(id);
            if off || seconds.is_some() {
                let (seconds, video_seconds) = if media::is_video(&file) { (None, seconds) } else { (seconds, None) };
                made.own.push(media::Own { file: file.clone(), off, seconds, video_seconds });
            }
            made.files.push(file);
        }
    }

    /// Whether a playlist here has the same time for each picture. (A pack that doesn't say is
    /// never different by it.)
    pub(crate) fn same_time(&self, here: &media::Playlist) -> bool {
        let usual = |seconds: Option<u32>| seconds.map_or(media::PICTURE_SECONDS, in_reach);
        self.settings.as_ref().is_none_or(|settings| usual(settings.seconds) == usual(here.seconds))
    }

    /// Whether a playlist here keeps of its `file` what this one keeps of `item`.
    pub(crate) fn same_own(&self, item: Uuid, here: &media::Playlist, file: &Path) -> bool {
        self.settings.is_none() || self.own(item) == ItemSettings::of(here, file)
    }
}

/// The media bin item of an id, for a pack. `None` for an id the bin doesn't have.
pub type MediaOf<'a> = dyn Fn(Uuid) -> Option<MediaItem> + 'a;

/// Whether an object shows the device that mirrors to this computer.
pub(crate) fn is_airplay_box(object: &Object) -> bool {
    matches!(object.kind, ObjectKind::Mirror { .. })
}

/// Whether a song has an AirPlay box, on a slide or in the theme it sets for itself.
fn has_airplay_box(song: &Presentation, theme: Option<&Theme>) -> bool {
    let on_slides = song.slides().flat_map(|(_, slide)| &slide.objects);
    let on_theme = theme.into_iter().flat_map(Theme::all_templates).flat_map(|template| &template.objects);
    on_slides.chain(on_theme).any(is_airplay_box)
}

/// Whether a media bin item is the AirPlay tile.
pub(crate) fn airplay_tile(item: &MediaItem) -> bool {
    let source = item.ndi.as_ref().and_then(|live| live.source.as_deref());
    source.is_some_and(crate::ndi_in::is_airplay)
}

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
    /// The songs (and the playlist) that show AirPlay, by name. It stays at home: what it shows is
    /// whatever device mirrors to that computer.
    pub(crate) airplay_left_out: Vec<String>,
    pub playlist: Option<PlaylistFile>,
    /// Media bin items the songs' slides show behind their words, and the playlist's pictures,
    /// videos and media playlists hold.
    pub media_items: Vec<MediaEntry>,
    /// The media playlists in the playlist.
    pub media_playlists: Vec<MediaPlaylistEntry>,
    /// Pictures and videos the songs use that aren't on this computer.
    pub missing: usize,
    /// What the slides and the playlist ask of this computer that a pack doesn't hold (a message,
    /// say), with its name here, so that it can be named where it is missing.
    pub(crate) things: Vec<(Thing, Uuid, String)>,
}

impl Export {
    /// Plans a pack of `songs` and the themes among `themes` they set for themselves, with the
    /// playlist given, if any. `id_for` turns a song's key (a "go to song" action's, or a
    /// playlist item's) into its id, if it is a song it knows; a key it doesn't know is written as
    /// missing, never as the path it may be. `media_of` says what a media bin item is, and
    /// `media_playlist_of` a media playlist, with the bin items in it.
    pub fn plan(
        songs: Vec<Presentation>,
        themes: &[Theme],
        playlist: Option<PlaylistFile>,
        id_for: impl Fn(&str) -> Option<Uuid>,
        media_of: &MediaOf,
        media_playlist_of: impl Fn(Uuid) -> Option<MediaPlaylistEntry>,
    ) -> Export {
        let mut export = Export {
            songs: Vec::new(),
            themes: Vec::new(),
            pictures: Vec::new(),
            videos: Vec::new(),
            videos_left_out: Vec::new(),
            voxlive_left_out: 0,
            airplay_left_out: Vec::new(),
            playlist: None,
            media_items: Vec::new(),
            media_playlists: Vec::new(),
            missing: 0,
            things: Vec::new(),
        };
        let mut named: HashMap<PathBuf, String> = HashMap::new();
        let key_out = |key: &str| -> String {
            if Uuid::parse_str(key).is_ok() {
                key.to_owned()
            } else {
                id_for(key).map_or_else(|| "missing".to_owned(), |id| id.to_string())
            }
        };
        let tile = |id: Uuid| media_of(id).is_some_and(|item| airplay_tile(&item));
        let list_has_tile = |id: Uuid| media_playlist_of(id).is_some_and(|list| list.items.iter().any(|id| tile(*id)));
        for mut song in songs {
            let theme = song.theme.and_then(|id| themes.iter().find(|theme| theme.id == id));
            let by_itself = |action: &ShowAction| match action {
                ShowAction::Media { id } | ShowAction::Announce { what: sp_model::Announced::Media { id } } => {
                    tile(*id)
                }
                ShowAction::Announce { what: sp_model::Announced::MediaPlaylist { id } } => list_has_tile(*id),
                _ => false,
            };
            if has_airplay_box(&song, theme) || song.slides().any(|(_, slide)| slide.actions.iter().any(by_itself)) {
                export.airplay_left_out.push(song.title.clone());
            }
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
                            // And a media playlist a slide puts there, with what is in it.
                            ShowAction::Announce { what: sp_model::Announced::MediaPlaylist { id } } => {
                                export.carry_list(*id, media_of, &media_playlist_of);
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
            let has_tile = |item: &Item| match item {
                Item::Media { id, .. } => tile(*id),
                Item::MediaPlaylist { id, .. } => list_has_tile(*id),
                _ => false,
            };
            if playlist.items.iter().any(has_tile) {
                export.airplay_left_out.push(playlist.name.clone());
            }
            for item in &mut playlist.items {
                match item {
                    Item::Song { key, .. } => *key = key_out(key),
                    // A picture or video goes in the pack as a media bin item; a media playlist
                    // with the pictures and videos in it.
                    Item::Media { id, .. } => {
                        export.carry_media(*id, media_of);
                    }
                    Item::MediaPlaylist { id, .. } => export.carry_list(*id, media_of, &media_playlist_of),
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

    /// Puts a media playlist in the pack, once, with the pictures and videos in it.
    fn carry_list(
        &mut self,
        id: Uuid,
        media_of: &MediaOf,
        media_playlist_of: impl Fn(Uuid) -> Option<MediaPlaylistEntry>,
    ) {
        if self.media_playlists.iter().any(|have| have.id == id) {
            return;
        }
        let Some(mut entry) = media_playlist_of(id) else {
            self.missing += 1;
            return;
        };
        entry.items.retain(|member| self.carry_media(*member, media_of));
        self.media_playlists.push(entry);
    }

    /// Puts a media bin item in the pack, once: its file (with the pictures, or the videos) and
    /// its entry in the manifest. False, and counted as missing, if it isn't on this computer.
    /// (AirPlay isn't counted: it is told by itself, `airplay_left_out`.)
    fn carry_media(&mut self, id: Uuid, media_of: &MediaOf) -> bool {
        if self.media_items.iter().any(|have| have.id == id) {
            return true;
        }
        match media_of(id) {
            Some(item) if airplay_tile(&item) => false,
            Some(MediaItem { name, path, fit, looping, video, .. })
                if path.is_file() && crate::media::is_media(&path) =>
            {
                let ending =
                    path.extension().map_or_else(String::new, |e| format!(".{}", e.to_string_lossy().to_lowercase()));
                let packed = format!("{}{ending}", Uuid::new_v4());
                let video = crate::media::is_video(&path).then_some(video);
                let file = if video.is_some() {
                    self.videos.push((packed.clone(), path));
                    format!("media/{packed}")
                } else {
                    self.pictures.push((packed.clone(), path));
                    format!("images/{packed}")
                };
                self.media_items.push(MediaEntry { id, name, file, fit, looping, video });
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
            ObjectKind::Mirror { .. } => false,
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

    /// Writes the pack to `to`: beside it first, where there is room for it, flushed to the disk
    /// and read back whole; then it is moved into place. A pack there before stays until then.
    /// Says what is in it, and to eject a stick before it is taken out.
    pub fn write(&self, to: &Path) -> Result<String, String> {
        crate::bringing::window_reads("a song pack written");
        let not_written = |why: String| {
            tf("notices.pack.not_written", "The song pack could not be written: {error}", &[("error", &why)])
        };
        if let Some(why) = self.cant_be_opened() {
            return Err(not_written(why));
        }
        let partial = to.with_extension(format!("{ENDING}.part"));
        let folder = to.parent().filter(|folder| !folder.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let size = self.size();
        let result = match refused(size, free_space(folder), holds_4_gb_at_most(folder)) {
            Some(why) => Err(why),
            None => self.write_to(&partial).map_err(|why| {
                // A disk whose kind couldn't be asked: the file came to its limit with room to spare.
                let came = std::fs::metadata(&partial).map_or(0, |meta| meta.len());
                let room = free_space(folder).is_none_or(|free| free > KEEP_FREE);
                if size > MOST_ON_FAT && room && came >= MOST_ON_FAT - KEEP_FREE { too_large_for_it() } else { why }
            }),
        };
        match result.and_then(|entries| read_back_into_place(&partial, to, entries)) {
            Ok(()) => {
                crate::whole_file::flush_folder(folder);
                let mut said = self.summary(to);
                let large = self.larger_than(LARGEST_TEXT_TO_1_1_0);
                if !large.is_empty() {
                    said.push(' ');
                    said.push_str(&tf(
                        "pack.not_in_older",
                        "SoftPresenter 1.1.0 and older can't open {names}.",
                        &[("names", &crate::pack_look::titles(&large))],
                    ));
                }
                if on_another_disk(folder) {
                    said.push(' ');
                    said.push_str(t("pack.eject", "If it is on a stick, eject the stick before you take it out."));
                }
                Ok(said)
            }
            Err(e) => {
                let _ = std::fs::remove_file(&partial);
                Err(not_written(e))
            }
        }
    }

    /// Why no SoftPresenter could open this pack whole, nor this one, told before it is written: a song or
    /// theme too large, or too much altogether.
    fn cant_be_opened(&self) -> Option<String> {
        let large = self.larger_than(LARGEST_TEXT);
        if !large.is_empty() {
            return Some(tn(
                "pack.too_large",
                large.len() as u64,
                "{names} is too large for a song pack. Leave it out, or split it into smaller presentations.",
                "{names} are too large for a song pack. Leave them out, or split them into smaller presentations.",
                &[("names", &crate::pack_look::titles(&large))],
            ));
        }
        // (The most it may come to: the list and the playlist beside the songs and themes are read too.)
        let room = MOST_WORDS - 2 * LARGEST_TEXT;
        let songs = self.songs.iter().map(sp_model::to_json).map(|text| text.len() as u64);
        let words: u64 = songs.chain(self.themes.iter().map(|theme| theme.to_json().len() as u64)).sum();
        let files = 2 + self.songs.len() + self.themes.len() + self.pictures.len() + self.videos.len();
        (words > room || files > MOST_ENTRIES).then(|| {
            t("pack.too_much", "it would hold more than a song pack can. Make two smaller ones instead.").to_owned()
        })
    }

    /// The songs and themes whose files are larger than this, by what they are called.
    fn larger_than(&self, most: u64) -> Vec<String> {
        let songs = self.songs.iter().filter(|song| !sp_model::library_json_fits(song, most)).map(|song| &song.title);
        let themes = self.themes.iter().filter(|theme| theme.to_json().len() as u64 > most).map(|theme| &theme.name);
        songs.chain(themes).map(|name| shown(name)).collect()
    }

    /// About how large the pack will be: its pictures and videos are put in as they are, and its
    /// songs and themes come to little beside them.
    fn size(&self) -> u64 {
        let files = self.pictures.iter().chain(&self.videos);
        let sizes = files.filter_map(|(_, path)| std::fs::metadata(path).ok()).map(|meta| meta.len());
        sizes.fold(0, u64::saturating_add)
    }

    /// Writes the pack, and says how many entries it has.
    fn write_to(&self, path: &Path) -> Result<usize, String> {
        use zip::write::SimpleFileOptions;
        let problem = |e: std::io::Error| crate::notices::write_problem(&e);
        let zip_problem = |e: zip::result::ZipError| match e {
            zip::result::ZipError::Io(e) => crate::notices::write_problem(&e),
            e => e.to_string(),
        };
        let file = std::fs::File::create(path).map_err(problem)?;
        let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(file));
        let words = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        // Pictures and videos are compressed already.
        let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        // The videos left out, by the names the slides have for them, with their sizes; what
        // shows AirPlay; and the names of what isn't in it. (An older SoftPresenter passes over them.)
        let left_out: HashMap<&String, u64> = (self.videos_left_out.iter())
            .filter_map(|(name, path)| Some((name, std::fs::metadata(path).ok()?.len())))
            .collect();
        let names: HashMap<Uuid, &String> = self.things.iter().map(|(_, id, name)| (*id, name)).collect();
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
            "videos_left_out": left_out,
            "airplay_left_out": self.airplay_left_out,
            "names": names,
        });
        let mut put = |name: String, text: String| -> Result<(), String> {
            zip.start_file(name, words).map_err(zip_problem)?;
            zip.write_all(text.as_bytes()).map_err(problem)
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
                zip.start_file(format!("{folder}/{name}"), options).map_err(zip_problem)?;
                let mut from = std::fs::File::open(source).map_err(|e| format!("{}: {e}", file_name(source)))?;
                std::io::copy(&mut from, &mut zip).map_err(problem)?;
            }
        }
        let file = zip.finish().map_err(zip_problem)?.into_inner().map_err(|e| problem(e.into_error()))?;
        crate::whole_file::flush(&file).map_err(problem)?;
        let words = 1 + self.songs.len() + self.themes.len() + usize::from(self.playlist.is_some());
        Ok(words + self.pictures.len() + self.videos.len())
    }

    /// What a pack about to be written holds, in one short line, with its size when that is more than
    /// words': "Sunday: 3 songs, 1 picture, 1 video (14 MB)". `videos`: they go in too.
    pub(crate) fn in_short(&self, videos: bool) -> String {
        let mut parts = vec![tn("notices.pack.songs", self.songs.len() as u64, "{n} song", "{n} songs", &[])];
        if !self.pictures.is_empty() {
            parts.push(tn("notices.pack.pictures", self.pictures.len() as u64, "{n} picture", "{n} pictures", &[]));
        }
        if videos && !self.videos.is_empty() {
            let videos = self.videos.len() as u64;
            parts.push(tn("notices.pack.videos_plain", videos, "{n} video", "{n} videos", &[]));
        }
        let mut list = parts.join(", ");
        let bytes = self.size() - if videos { 0 } else { self.video_bytes().min(self.size()) };
        if bytes > 0 {
            list = tf("pack.take.sized", "{list} ({size})", &[("list", &list), ("size", &size_words(bytes))]);
        }
        match &self.playlist {
            Some(playlist) => {
                tf("pack.take.named", "{name}: {list}", &[("name", &shown(&playlist.name)), ("list", &list)])
            }
            None => list,
        }
    }

    /// How many songs, themes, pictures and videos go in it.
    fn counted(&self) -> String {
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
        parts.join(", ")
    }

    /// What of it doesn't go in, a sentence each.
    pub(crate) fn what_stays(&self) -> Option<String> {
        let said = self.with_what_stays(String::new());
        (!said.is_empty()).then(|| said.trim().to_owned())
    }

    /// What the pack holds, in words.
    pub fn summary(&self, to: &Path) -> String {
        let (file, list) = (file_name(to), self.counted());
        let text = match &self.playlist {
            Some(playlist) => tf(
                "notices.pack.saved_with_playlist",
                "Saved {file}: {list}, and the playlist {playlist}.",
                &[("file", &file), ("list", &list), ("playlist", &playlist.name)],
            ),
            None => tf("notices.pack.saved", "Saved {file}: {list}.", &[("file", &file), ("list", &list)]),
        };
        self.with_what_stays(text)
    }

    /// The sentence, and one for each thing that didn't go in.
    fn with_what_stays(&self, mut text: String) -> String {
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
        if !self.airplay_left_out.is_empty() {
            let names: Vec<String> = self.airplay_left_out.iter().map(|name| shown(name)).collect();
            text.push(' ');
            text.push_str(&tf(
                "notices.pack.airplay_left_out",
                "AirPlay was left out of {names}: it shows whatever device mirrors to this computer. Add it again on the other computer.",
                &[("names", &crate::pack_look::titles(&names))],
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

/// The largest file a disk formatted as FAT32 holds, as many USB sticks are: one byte short of 4 GB.
const MOST_ON_FAT: u64 = u32::MAX as u64;

fn too_large_for_it() -> String {
    t("pack.over_4_gb", "this stick can't hold a file over 4 GB. Leave the videos out, or use another stick.")
        .to_owned()
}

/// Why a pack of about `size` bytes can't go where it is to go, told before it is written: the
/// room there (`free`, when it is known), and whether a file there may be 4 GB at most.
fn refused(size: u64, free: Option<u64>, most_4_gb: bool) -> Option<String> {
    if most_4_gb && size > MOST_ON_FAT {
        return Some(too_large_for_it());
    }
    let free = free.filter(|free| size > *free)?;
    Some(tf(
        "pack.no_room",
        "it needs {needed}, and there is {free} free there.",
        &[("needed", &size_words(size)), ("free", &size_words(free))],
    ))
}

/// Whether the disk holding `folder` is formatted as FAT, as far as the system says without being
/// asked much. (Windows isn't asked: there a file that is too large is told when it comes to that.)
fn holds_4_gb_at_most(folder: &Path) -> bool {
    #[cfg(target_os = "macos")]
    {
        nix::sys::statfs::statfs(folder).is_ok_and(|disk| disk.filesystem_type_name() == "msdos")
    }
    #[cfg(target_os = "linux")]
    {
        use nix::sys::statfs::{MSDOS_SUPER_MAGIC, statfs};
        statfs(folder).is_ok_and(|disk| disk.filesystem_type() == MSDOS_SUPER_MAGIC)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = folder;
        false
    }
}

/// Whether `folder` is on another disk than SoftPresenter's own data: a stick, likely.
pub(crate) fn on_another_disk(folder: &Path) -> bool {
    let Some(own) = crate::bible_store::data_dir() else { return false };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let disk = |path: &Path| std::fs::metadata(path).ok().map(|meta| meta.dev());
        disk(folder).zip(disk(&own)).is_some_and(|(one, other)| one != other)
    }
    #[cfg(not(unix))]
    {
        let disk = |path: &Path| match std::fs::canonicalize(path).ok()?.components().next()? {
            std::path::Component::Prefix(disk) => Some(disk.as_os_str().to_ascii_lowercase()),
            _ => None,
        };
        disk(folder).zip(disk(&own)).is_some_and(|(one, other)| one != other)
    }
}

/// Reads a written pack back, all of it (each entry has a checksum), and moves it into place once
/// it is as it was written.
fn read_back_into_place(partial: &Path, to: &Path, entries: usize) -> Result<(), String> {
    let whole = || -> Option<bool> {
        let mut zip = zip::ZipArchive::new(std::io::BufReader::new(std::fs::File::open(partial).ok()?)).ok()?;
        for at in 0..zip.len() {
            let mut entry = zip.by_index(at).ok()?;
            let size = entry.size();
            if std::io::copy(&mut entry, &mut std::io::sink()).ok()? != size {
                return Some(false);
            }
        }
        Some(zip.len() == entries)
    };
    if whole() != Some(true) {
        return Err(t(
            "pack.not_read_back",
            "what was written can't be read back as it was. Try again, or use another stick.",
        )
        .to_owned());
    }
    crate::whole_file::rename_into_place(partial, to).map_err(|e| crate::notices::write_problem(&e))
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

/// Why something couldn't be read: in words for the person, and as the log has it.
#[derive(Debug)]
pub(crate) struct NotRead {
    pub(crate) said: String,
    pub(crate) log: String,
}

impl NotRead {
    /// Read, and it isn't what it should be: `log` says how.
    fn damaged(log: String) -> NotRead {
        NotRead { said: t("notices.bundle.damaged", "damaged").to_owned(), log }
    }
}

impl From<String> for NotRead {
    fn from(said: String) -> NotRead {
        NotRead { log: said.clone(), said }
    }
}

impl From<std::io::Error> for NotRead {
    fn from(error: std::io::Error) -> NotRead {
        use std::io::ErrorKind::{InvalidData, InvalidInput, UnexpectedEof};
        // What a zip's reader says of bytes that aren't the ones that were written.
        let said = match error.kind() {
            InvalidData | InvalidInput | UnexpectedEof => {
                t("notices.pack.not_whole", "damaged: it wasn't copied whole").to_owned()
            }
            _ => crate::notices::write_problem(&error),
        };
        NotRead { said, log: error.to_string() }
    }
}

/// An entry of a pack that isn't taken.
struct Refused {
    /// What it is called in the pack, for the log: a made-up name, for all that was written here.
    raw: String,
    kind: Option<Entry>,
    why: Why,
}

enum Why {
    /// It is nothing a pack holds.
    Unknown,
    Twice,
    /// The song of this title is in the pack already.
    SecondCopyOf(String),
    /// It couldn't be read, for this reason.
    NotRead(String),
    /// The pack's list names it (by its title), and it isn't in the file.
    NotThere,
}

impl Refused {
    fn new(raw: &str, kind: Option<Entry>, why: Why) -> Refused {
        Refused { raw: shown(raw), kind, why }
    }

    /// One that couldn't be read: the log says which file it is and what was wrong with it.
    fn not_read(pack: &str, raw: &str, kind: Entry, why: NotRead) -> Refused {
        crate::applog::problem("pack", &format!("{pack}: {} left out: {}", shown(raw), why.log));
        Refused::new(raw, Some(kind), Why::NotRead(why.said))
    }

    /// The entry as the person knows it, and why it was left out: a picture or video by its name in the
    /// media bin, or on the slide that shows it.
    fn said(&self, opened: &Opened) -> String {
        let named = |file: &str, unnamed: &str| {
            opened.called(&self.raw, file).map_or_else(|| unnamed.to_owned(), |name| quoted(&shown(name)))
        };
        if let (Some(Entry::Playlist), Why::NotRead(why)) = (&self.kind, &self.why) {
            return tf("notices.pack.bad_playlist", "the playlist ({error})", &[("error", why)]);
        }
        let name = match &self.kind {
            Some(Entry::Picture(file)) => named(file, t("notices.pack.a_picture", "a picture")),
            Some(Entry::Video(file)) => named(&format!("{MEDIA_PREFIX}{file}"), t("notices.pack.a_video", "a video")),
            Some(Entry::Song) => t("notices.pack.a_song", "a song").to_owned(),
            Some(Entry::Theme) => t("notices.pack.a_theme", "a theme").to_owned(),
            Some(Entry::Playlist | Entry::Manifest) | None => self.raw.clone(),
        };
        match &self.why {
            Why::Unknown => {
                tf("notices.pack.unknown_kind", "{name} (this kind of file isn't known here)", &[("name", &name)])
            }
            Why::Twice => tf("notices.pack.twice", "{name} (twice)", &[("name", &name)]),
            Why::SecondCopyOf(title) => {
                let title = quoted(&shown(title));
                tf("notices.pack.second_copy", "{name} (a second copy of a song)", &[("name", &title)])
            }
            Why::NotRead(why) => format!("{name} ({why})"),
            Why::NotThere => tf("notices.pack.not_there", "{name} (not in the file)", &[("name", &quoted(&self.raw))]),
        }
    }
}

/// A pack read and checked, its pictures and videos put in a folder of the app's own.
#[derive(Default)]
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
    /// What was left out, and why, in words for the person ([`Refused::said`]).
    pub ignored: Vec<String>,
    /// The videos its makers left out, by the names its slides have for them, with their sizes.
    pub left_out: HashMap<String, u64>,
    /// The songs (and the playlist) that show AirPlay at home, by name: it isn't brought.
    pub airplay_left_out: Vec<String>,
    /// The names of what its slides and playlist ask for that a pack doesn't hold.
    pub names: HashMap<Uuid, String>,
    /// The folder the pictures and videos were put in, removed once the pack is in.
    pub staging: PathBuf,
}

impl PlaylistFile {
    /// Takes the songs `out` names out of it, by the ids its items have in a pack.
    pub(crate) fn leave_out(&mut self, out: impl Fn(Uuid) -> bool) {
        let left = |key: &str| Uuid::parse_str(key).is_ok_and(&out);
        self.items.retain(|item| !matches!(item, Item::Song { key, .. } if left(key)));
    }
}

/// The ids of the songs of these titles, in any case; or which title no song has.
pub(crate) fn titled(songs: &[Presentation], titles: &[String]) -> Result<std::collections::HashSet<Uuid>, String> {
    let mut out = std::collections::HashSet::new();
    for title in titles {
        let mut of_it = songs.iter().filter(|song| song.title.to_lowercase() == title.to_lowercase()).peekable();
        if of_it.peek().is_none() {
            return Err(format!("There is no song {title} in the pack, so nothing was done."));
        }
        out.extend(of_it.map(|song| song.id));
    }
    Ok(out)
}

impl Opened {
    /// Leaves out the songs of these titles, and out of its playlist. Refused when it has none of one.
    pub(crate) fn leave_out(&mut self, titles: &[String]) -> Result<(), String> {
        let out = titled(&self.songs, titles)?;
        self.songs.retain(|song| !out.contains(&song.id));
        if let Some(playlist) = &mut self.playlist {
            playlist.leave_out(|id| out.contains(&id));
        }
        Ok(())
    }

    /// What people call the picture or video that is `entry` in the pack and `file` on its slides: its
    /// name in the media bin at home, or the one a slide has for it.
    fn called(&self, entry: &str, file: &str) -> Option<&str> {
        let in_bin = self.media_items.iter().find(|item| item.file == entry).map(|item| item.name.as_str());
        let on_a_slide = || {
            let mut objects = self.songs.iter().flat_map(Presentation::slides).flat_map(|(_, slide)| &slide.objects);
            objects.find_map(|object| match &object.kind {
                ObjectKind::Image { file: shows, file_name, .. } if shows == file => file_name.as_deref(),
                _ => None,
            })
        };
        in_bin.or_else(on_a_slide).filter(|name| !name.trim().is_empty())
    }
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

/// What a pack says it holds, before it is opened: enough for its window, read from its list, which is
/// its first entry. What is really in it may be another thing, and counts once it is open.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Contents {
    /// The pack's file, as it is called.
    pub(crate) name: String,
    pub(crate) playlist: Option<String>,
    pub(crate) songs: Vec<(Uuid, String)>,
    pub(crate) pictures: usize,
    pub(crate) videos: usize,
}

/// The songs a pack's list names, each once.
fn songs_listed(manifest: &serde_json::Value) -> Vec<(Uuid, String)> {
    let mut seen = HashSet::new();
    let all = manifest.get("songs").and_then(serde_json::Value::as_array).into_iter().flatten().take(MOST_ENTRIES);
    let songs = all.filter_map(|song| {
        let id = song.get("id")?.as_str().and_then(|id| Uuid::parse_str(id).ok())?;
        Some((id, shown(song.get("title")?.as_str()?)))
    });
    songs.filter(|(id, _)| seen.insert(*id)).collect()
}

/// Reads only what a pack says it holds: a moment's work, however large its videos are. `None` for a
/// file that can't be opened as a pack here: [`open`] says why.
pub(crate) fn contents(path: &Path) -> Option<Contents> {
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(std::fs::File::open(path).ok()?)).ok()?;
    if zip.is_empty() || zip.len() > MOST_ENTRIES {
        return None;
    }
    let mut first = zip.by_index(0).ok()?;
    let name = first.name().map(|name| name.into_owned()).unwrap_or_default();
    if classify(&name) != Some(Entry::Manifest) || first.is_symlink() || first.encrypted() {
        return None;
    }
    let manifest: serde_json::Value = serde_json::from_str(&read_words(&mut first).ok()?).ok()?;
    let version = manifest.get("version").and_then(serde_json::Value::as_u64)?;
    if manifest.get("format").and_then(|format| format.as_str()) != Some(FORMAT) || !(1..=VERSION).contains(&version) {
        return None;
    }
    let many = |of: &str| manifest.get(of).and_then(serde_json::Value::as_array).map_or(0, Vec::len);
    Some(Contents {
        name: file_name(path),
        playlist: manifest.get("playlist").and_then(|name| name.as_str()).map(shown),
        songs: songs_listed(&manifest),
        pictures: many("pictures"),
        videos: many("videos"),
    })
}

/// Reads as long as nothing says to stop.
struct Until<'a, R> {
    from: R,
    stop: &'a AtomicBool,
}

impl<R: Read> Read for Until<'_, R> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        if self.stop.load(Relaxed) { Err(std::io::Error::other("stopped")) } else { self.from.read(into) }
    }
}

/// Reads a pack into `staging` (a new folder of the app's), checking everything as the module's
/// notes say. The error is a sentence for the operator.
pub fn open(path: &Path, staging: &Path) -> Result<Opened, String> {
    open_until(path, staging, &AtomicBool::new(false))
}

/// The same, given up once `stop` is set, in the middle of a video too. What is in `staging` by then is
/// the caller's to take away.
pub(crate) fn open_until(path: &Path, staging: &Path, stop: &AtomicBool) -> Result<Opened, String> {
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
    let mut refused = Vec::new();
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
            Some(kind) => {
                refused.push(Refused::new(&raw, Some(kind), Why::Twice));
                None
            }
            None => {
                refused.push(Refused::new(&raw, None, Why::Unknown));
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
        ignored: Vec::new(),
        left_out: HashMap::new(),
        airplay_left_out: Vec::new(),
        names: HashMap::new(),
        staging: staging.to_path_buf(),
        name: name.clone(),
    };
    let mut written: u64 = 0;
    let mut words_read: u64 = 0;
    let mut manifest = None;
    for (at, kind) in kinds.into_iter().enumerate() {
        let Some(kind) = kind else { continue };
        if stop.load(Relaxed) {
            return Err(tf("pack.in.closed", "Nothing came in from {name}.", &[("name", &name)]));
        }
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
        let mut refuse = |kind: Entry, why: NotRead| refused.push(Refused::not_read(&name, &raw, kind, why));
        match kind {
            Entry::Manifest => manifest = Some(read_words(&mut entry).map_err(|why| format!("{name}: {}", why.said))?),
            Entry::Playlist => {
                let read = read_words(&mut entry);
                match read.and_then(|text| serde_json::from_str(&text).map_err(|why| NotRead::damaged(why.to_string())))
                {
                    Ok(playlist) => opened.playlist = Some(playlist),
                    Err(why) => refuse(kind, why),
                }
            }
            Entry::Song => match read_words(&mut entry)
                .and_then(|text| sp_model::from_json(&text).map_err(|why| crate::load::reason_words(&why).into()))
            {
                Ok(song) if opened.songs.iter().any(|have| have.id == song.id) => {
                    refused.push(Refused::new(&raw, Some(kind), Why::SecondCopyOf(song.title)));
                }
                // (Laid out as the library's files are, it would be too large for one.)
                Ok(song) if !crate::whole_file::may_come_in(&song, true) => {
                    refuse(kind, t("notices.pack.too_large", "too large").to_owned().into());
                }
                Ok(song) => opened.songs.push(song),
                Err(why) => refuse(kind, why),
            },
            Entry::Theme => {
                match read_words(&mut entry).and_then(|text| Theme::from_json(&text).map_err(NotRead::damaged)) {
                    Ok(theme) => {
                        opened.themes.insert(theme.id, theme);
                    }
                    Err(why) => refuse(kind, why),
                }
            }
            Entry::Picture(ref label) | Entry::Video(ref label) => {
                let video = crate::media::is_video(Path::new(label));
                let cap = if video {
                    room.saturating_sub(written)
                } else {
                    LARGEST_PICTURE.min(room.saturating_sub(written))
                };
                let ending = Path::new(label)
                    .extension()
                    .map_or_else(String::new, |e| format!(".{}", e.to_string_lossy().to_lowercase()));
                let into = staging.join(format!("{}{ending}", Uuid::new_v4()));
                match put_file(&mut Until { from: &mut entry, stop }, &into, cap) {
                    Ok(size) => {
                        written += size;
                        let list = if video { &mut opened.videos } else { &mut opened.pictures };
                        list.insert(label.clone(), into);
                    }
                    Err(why) => refuse(kind, why),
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
    // Songs its list names that aren't in the file at all.
    for (id, title) in songs_listed(&manifest) {
        if !seen.contains(&format!("songs/{id}.sppres")) && !opened.songs.iter().any(|song| song.id == id) {
            refused.push(Refused::new(&title, Some(Entry::Song), Why::NotThere));
        }
    }
    opened.media_items = manifest
        .get("media_items")
        .and_then(|items| serde_json::from_value::<Vec<MediaEntry>>(items.clone()).ok())
        .unwrap_or_default();
    opened.media_playlists = manifest
        .get("media_playlists")
        .and_then(|lists| serde_json::from_value::<Vec<MediaPlaylistEntry>>(lists.clone()).ok())
        .unwrap_or_default();
    opened.left_out =
        manifest.get("videos_left_out").and_then(|sizes| HashMap::deserialize(sizes).ok()).unwrap_or_default();
    opened.airplay_left_out =
        manifest.get("airplay_left_out").and_then(|names| Vec::deserialize(names).ok()).unwrap_or_default();
    leave_airplay(&mut opened);
    opened.names = manifest.get("names").and_then(|names| HashMap::deserialize(names).ok()).unwrap_or_default();
    opened.ignored = refused.iter().map(|entry| entry.said(&opened)).collect();
    Ok(opened)
}

/// Takes the AirPlay boxes out of a pack made before they stayed at home, and notes whose they were.
fn leave_airplay(opened: &mut Opened) {
    for song in &opened.songs {
        if has_airplay_box(song, song.theme.and_then(|id| opened.themes.get(&id)))
            && !opened.airplay_left_out.contains(&song.title)
        {
            opened.airplay_left_out.push(song.title.clone());
        }
    }
    let slides = opened.songs.iter_mut().flat_map(|song| &mut song.groups).flat_map(|group| &mut group.slides);
    let on_themes = opened.themes.values_mut().flat_map(Theme::all_templates_mut);
    for objects in slides.map(|slide| &mut slide.objects).chain(on_themes.map(|template| &mut template.objects)) {
        objects.retain(|object| !is_airplay_box(object));
    }
}

/// Reads a song, theme, manifest or playlist: at most `LARGEST_TEXT`, whatever the entry says.
fn read_words(entry: &mut impl Read) -> Result<String, NotRead> {
    let mut bytes = Vec::new();
    entry.take(LARGEST_TEXT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LARGEST_TEXT {
        return Err(t("notices.pack.too_large", "too large").to_owned().into());
    }
    String::from_utf8(bytes).map_err(|_| t("notices.pack.not_text", "not text").to_owned().into())
}

/// Copies a picture or video out of the pack into `into`: at most `cap` bytes, whatever the
/// entry says. Returns its size.
pub(crate) fn put_file(entry: &mut impl Read, into: &Path, cap: u64) -> Result<u64, NotRead> {
    let mut out = std::fs::File::create(into)?;
    let copied = std::io::copy(&mut entry.take(cap.saturating_add(1)), &mut out);
    match copied {
        Ok(size) if size <= cap => Ok(size),
        Ok(_) => {
            let _ = std::fs::remove_file(into);
            Err(t("notices.pack.too_large", "too large").to_owned().into())
        }
        Err(e) => {
            let _ = std::fs::remove_file(into);
            Err(e.into())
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
                // (One that is in the media bin too is one file here, though the pack holds it twice.)
                let size = |file: &Path| std::fs::metadata(file).ok().map(|meta| meta.len());
                let same = |other: &PathBuf| size(other) == size(from) && same_contents(other, from);
                let called = || {
                    let in_bin = opened.media_items.iter().find(|item| media_file(item, opened).is_some_and(same));
                    in_bin.map(|item| item.name.as_str()).or_else(|| opened.called(&format!("media/{name}"), file))
                };
                let placed = place(from, name, called, &library.join("Media"), brought, true);
                placed.map(|name| format!("{MEDIA_PREFIX}{name}"))
            }
            // Left out of the pack: kept, so the slide shows the video as missing.
            None => Some(file.to_owned()),
        },
        None if plain(file).is_some() => opened
            .pictures
            .get(file)
            .and_then(|from| place(from, file, || None, &library.join("Images"), brought, false)),
        _ => None,
    };
    brought.names.insert(file.to_owned(), named.clone());
    named
}

/// Puts a picture or video from the pack in `dir`: the file there with the same contents if
/// there is one, else a copy under a new name. Returns its name there. One of the media bin is
/// `called` by its name there: the bin names an item by its file, so at the next start one with a
/// made-up name would be shown by that. (Asked only when it isn't there yet: files may be read for it.)
fn place<'a>(
    from: &Path,
    label: &str,
    called: impl FnOnce() -> Option<&'a str>,
    dir: &Path,
    brought: &mut Brought,
    video: bool,
) -> Option<String> {
    let named = |path: PathBuf| path.file_name().map(|name| name.to_string_lossy().into_owned());
    if let Some(done) = brought.placed(from, dir) {
        return done.and_then(named);
    }
    crate::bringing::window_reads("a song pack's file put in the library");
    let placed = place_now(from, label, called(), dir, brought, video);
    brought.note(from, dir, placed).and_then(named)
}

fn place_now(from: &Path, label: &str, name: Option<&str>, dir: &Path, brought: &mut Brought, video: bool) -> Placed {
    let moved = brought.moved(from).filter(|_| !from.exists());
    let from = moved.as_deref().unwrap_or(from);
    if let Some(name) = name {
        let placing = if moved.is_some() { Placing::Copy } else { Placing::Move };
        return crate::bundle::place_file_now(from, name, video, dir, brought, placing).unwrap_or(Placed::Not);
    }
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

/// Whether a song or a theme of the pack keeps the object that names this file ([`bring_file`]).
pub(crate) fn would_bring(file: &str, opened: &Opened) -> bool {
    match file.strip_prefix(MEDIA_PREFIX) {
        Some(name) => plain(name).is_some(),
        None => opened.pictures.contains_key(file),
    }
}

/// The file the pack holds for one of its media bin items.
pub(crate) fn media_file<'a>(entry: &MediaEntry, opened: &'a Opened) -> Option<&'a PathBuf> {
    let (folder, name) = entry.file.split_once('/')?;
    match folder {
        "images" => opened.pictures.get(plain(name)?),
        "media" => opened.videos.get(plain(name)?),
        _ => None,
    }
}

/// A media bin item from a pack: its file (only one the pack holds) put in the library's Media
/// folder, or the file there with the same contents. Returns where it is.
pub fn bring_media_item(entry: &MediaEntry, opened: &Opened, library: &Path, brought: &mut Brought) -> Option<PathBuf> {
    let from = media_file(entry, opened)?;
    let (folder, name) = entry.file.split_once('/')?;
    let video = folder == "media";
    let dir = library.join("Media");
    place(from, name, || Some(&entry.name), &dir, brought, video).map(|placed| dir.join(placed))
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
        let dir = crate::test_folder::folder().join(format!("sp-pack-ahead-{}", Uuid::new_v4()));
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

        let dir = crate::test_folder::folder().join(format!("sp-pack-voxlive-{}", Uuid::new_v4()));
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
        let dir = crate::test_folder::folder().join(format!("sp-pack-bring-{}", std::process::id()));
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
            left_out: HashMap::new(),
            airplay_left_out: Vec::new(),
            names: HashMap::new(),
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
        let dir = crate::test_folder::folder().join(format!("sp-pack-again-{}", std::process::id()));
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
            left_out: HashMap::new(),
            airplay_left_out: Vec::new(),
            names: HashMap::new(),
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

    /// A pack is only written if it opens again, here and as told in older versions: a song too large for
    /// one is named, and nothing is written, not over a pack there before either.
    #[test]
    fn a_pack_that_would_not_open_whole_is_not_written() {
        use crate::i18n::{Language, with_language};
        let song = |title: &str, words: usize| {
            let mut song = sp_model::parse_song_text(title, "Words\n");
            song.groups[0].slides[0].objects[0].set_text(&"Amen. ".repeat(words));
            song
        };
        let export = |songs: Vec<Presentation>| Export::plan(songs, &[], None, |_| None, &|_| None, |_| None);
        let dir = crate::whole_file::tests::TestDir::new("pack-large");
        let pack = dir.0.join("Sunday.sppack");
        let write = |export: Export| with_language(Language::English, || export.write(&pack));

        // (More than 5 MiB, the most up to 1.1.0.)
        let (small, large) = (song("Harbour Lights", 10), song("Tables", 1_000_000));
        let said = write(export(vec![small.clone(), large.clone()])).unwrap();
        // (On Linux a word on ejecting a stick may follow.)
        assert!(said.contains(" SoftPresenter 1.1.0 and older can't open \u{201c}Tables\u{201d}."), "{said}");
        let opened = open(&pack, &dir.0.join("staging")).unwrap();
        assert_eq!((opened.songs, opened.ignored), (vec![small.clone(), large], vec![]), "both are read again");
        assert!(!write(export(vec![small.clone()])).unwrap().contains("1.1.0"), "not said of a small one");

        let before = std::fs::read(&pack).unwrap();
        let too_large = |title: &str| song(title, 3_000_000);
        let why = write(export(vec![small.clone(), too_large("Table One")])).unwrap_err();
        assert_eq!(
            why,
            "The song pack could not be written: \u{201c}Table One\u{201d} is too large for a song pack. \
             Leave it out, or split it into smaller presentations."
        );
        let why = write(export(vec![too_large("Table One"), small, too_large("Table Two")])).unwrap_err();
        assert!(why.contains("Table One\u{201d}, \u{201c}Table Two\u{201d} are too large"), "{why}");
        assert_eq!(std::fs::read(&pack).unwrap(), before, "the pack there before is whole");
        let mut left: Vec<_> = std::fs::read_dir(&dir.0).unwrap().flatten().map(|entry| entry.file_name()).collect();
        left.sort();
        assert_eq!(left, ["Sunday.sppack", "staging"], "nothing half-written");
    }

    #[test]
    fn a_pack_written_here_opens_the_same_anywhere() {
        let dir = crate::test_folder::folder().join(format!("sp-pack-round-{}", std::process::id()));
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
        let drawn = r#"{"id":"00000000-0000-0000-0000-000000000001","name":"Tag","kind":"shape","shape":"arrow",
            "outline":{"paths":[{"path":"M0 0L1.5 0.5L0 1Z"}]}}"#;
        let drawn: sp_model::Object = serde_json::from_str(drawn).unwrap();
        assert!(drawn.outline.is_some());
        song.groups[0].slides[0].objects.push(drawn);
        let export = Export {
            songs: vec![song.clone()],
            themes: Vec::new(),
            pictures: vec![("a.png".to_owned(), dir.join("picture.png"))],
            videos: vec![("b.mp4".to_owned(), dir.join("clip.mp4"))],
            videos_left_out: Vec::new(),
            voxlive_left_out: 0,
            airplay_left_out: Vec::new(),
            playlist: Some(PlaylistFile {
                name: "Sunday".to_owned(),
                items: vec![Item::song(song.id.to_string(), song.title.clone())],
            }),
            media_items: Vec::new(),
            media_playlists: Vec::new(),
            missing: 0,
            things: Vec::new(),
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
    fn a_pack_that_would_not_fit_is_told_before_it_is_written() {
        use crate::i18n::{Language, with_language};
        const GB: u64 = 1024 * 1024 * 1024;
        let refused = |size, free, fat| with_language(Language::English, || refused(size, free, fat));
        assert_eq!(refused(GB, Some(2 * GB), true), None);
        assert_eq!(refused(GB, None, false), None, "nothing is known of the room");
        assert_eq!(
            refused(GB / 2 * 5, Some(GB / 2 * 3), false).unwrap(),
            "it needs 2.5 GB, and there is 1.5 GB free there."
        );
        assert_eq!(refused(5 * GB, Some(60 * GB), false), None);
        assert!(refused(5 * GB, Some(60 * GB), true).unwrap().contains("over 4 GB"));
    }

    #[test]
    fn a_pack_that_does_not_read_back_leaves_the_one_there_as_it_was() {
        use crate::i18n::{Language, with_language};
        let folder = crate::whole_file::tests::TestDir::new("pack-back");
        let dir = &folder.0;
        let picture = dir.join("Bay.png");
        std::fs::write(&picture, vec![9u8; 20_000]).unwrap();
        let mut song = sp_model::parse_song_text("River Song", "Light rises\n");
        song.groups[0].slides[0].objects.push(Object::image(
            picture.to_string_lossy().into_owned(),
            "Bay".to_owned(),
            4,
            3,
        ));
        let export = Export::plan(vec![song], &[], None, |_| None, &|_| None, |_| None);
        let (partial, to) = (dir.join("Sunday.sppack.part"), dir.join("Sunday.sppack"));
        std::fs::write(&to, "last week's").unwrap();
        let entries = export.write_to(&partial).unwrap();
        assert_eq!(entries, 3);
        // One byte of the picture, as a worn stick gives it.
        let mut bytes = std::fs::read(&partial).unwrap();
        let at = bytes.windows(100).position(|part| part.iter().all(|byte| *byte == 9)).unwrap();
        bytes[at + 5_000] = 8;
        std::fs::write(&partial, &bytes).unwrap();
        let why = with_language(Language::English, || read_back_into_place(&partial, &to, entries)).unwrap_err();
        assert!(why.contains("can't be read back"), "{why}");
        assert_eq!(std::fs::read(&to).unwrap(), b"last week's");
        // Whole, but with an entry fewer than was written.
        bytes[at + 5_000] = 9;
        std::fs::write(&partial, &bytes).unwrap();
        assert!(read_back_into_place(&partial, &to, entries + 1).is_err());
        read_back_into_place(&partial, &to, entries).unwrap();
        assert!(!partial.exists() && open(&to, &dir.join("staging")).is_ok());
    }

    /// The media bin names an item by its file, so a pack's pictures and videos are in the library under
    /// the names they had in the bin at home, not under those of the pack.
    #[test]
    fn what_a_pack_brings_to_the_media_bin_keeps_its_name() {
        let folder = crate::whole_file::tests::TestDir::new("pack-names");
        let dir = &folder.0;
        let library = dir.join("library");
        let item = |name: &str, file: &str, byte: u8| {
            let path = dir.join(file);
            std::fs::write(&path, vec![byte; 500]).unwrap();
            MediaItem::new(name.to_owned(), path)
        };
        let items = [
            item("Sunrise over the hills.png", "a.png", 1),
            item("Sunrise over the hills.png", "b.png", 2),
            item("Countdown.mp4", "c.mp4", 3),
        ];
        let mut song = sp_model::parse_song_text("River Song", "One\n\nTwo\n\nThree\n");
        for (slide, item) in song.groups[0].slides.iter_mut().zip(&items) {
            slide.actions = vec![ShowAction::Media { id: item.id }];
        }
        // The video is on a slide by itself too.
        let shown = Object::image(items[2].path.to_string_lossy().into_owned(), "Video".to_owned(), 4, 3);
        song.groups[0].slides[0].objects.push(shown);
        let bin = |id: Uuid| items.iter().find(|item| item.id == id).cloned();
        let pack = dir.join("Sunday.sppack");
        Export::plan(vec![song], &[], None, |_| None, &bin, |_| None).write(&pack).unwrap();
        for again in [false, true] {
            let opened = open(&pack, &dir.join(format!("staging-{again}"))).unwrap();
            let mut brought = Brought::ahead();
            let mut song = opened.songs[0].clone();
            bring_song_files(&mut song, &opened, &library, &mut brought);
            let names = items.iter().map(|item| {
                let entry = opened.media_items.iter().find(|entry| entry.id == item.id).expect("in the pack");
                let path = bring_media_item(entry, &opened, &library, &mut brought).expect("in the library");
                assert_eq!(path.parent(), Some(library.join("Media").as_path()));
                path.file_name().unwrap().to_string_lossy().into_owned()
            });
            let names: Vec<String> = names.collect();
            assert_eq!(names, ["Sunrise over the hills.png", "Sunrise over the hills 2.png", "Countdown.mp4"]);
            let on_the_slide = format!("{MEDIA_PREFIX}Countdown.mp4");
            assert!(files_shown(&song).any(|file| file == on_the_slide), "the same file");
            // (Kept, as what shows them does.)
            brought.placed.values().for_each(|placed| {
                if let Placed::Made(made) = placed {
                    made.keep();
                }
            });
            assert_eq!(std::fs::read_dir(library.join("Media")).unwrap().count(), 3, "again, nothing is added");
        }
    }

    /// A picture whose bytes changed on the way is named as the media bin has it, else as its slide
    /// does; the pack's own name for it and what the zip's reader says are for the log.
    #[test]
    fn what_was_damaged_on_the_way_is_said_by_the_names_people_know() {
        use crate::i18n::{Language, with_language};
        let folder = crate::whole_file::tests::TestDir::new("pack-damaged");
        let dir = &folder.0;
        let (sunrise, clip) = (dir.join("Sunrise.png"), dir.join("Clip.mp4"));
        std::fs::write(&sunrise, vec![5u8; 4000]).unwrap();
        std::fs::write(&clip, vec![7u8; 4000]).unwrap();
        let item = MediaItem::new("Sunrise over the hills.png".to_owned(), sunrise.clone());
        let mut song = sp_model::parse_song_text("River Song", "Light rises\n\nEvening falls\n");
        song.groups[0].slides[0].actions = vec![ShowAction::Media { id: item.id }];
        let mut video = Object::image(clip.to_string_lossy().into_owned(), "Video".to_owned(), 4, 3);
        if let ObjectKind::Image { file_name, .. } = &mut video.kind {
            *file_name = Some("Waves.mp4".to_owned());
        }
        song.groups[0].slides[1].objects.push(video);
        let bin = |id: Uuid| (id == item.id).then(|| item.clone());
        let pack = dir.join("Sunday.sppack");
        let export = Export::plan(vec![song], &[], None, |_| None, &bin, |_| None);
        export.write(&pack).unwrap();
        let mut bytes = std::fs::read(&pack).unwrap();
        for of in [5u8, 7] {
            let at =
                bytes.windows(100).position(|part| part.iter().all(|byte| *byte == of)).expect("the file, as it is");
            bytes[at + 50] ^= 0x5a;
        }
        std::fs::write(&pack, bytes).unwrap();
        let ignored = |language| with_language(language, || open(&pack, &dir.join("staging"))).unwrap().ignored;
        assert_eq!(
            ignored(Language::English),
            [
                "\u{201c}Sunrise over the hills.png\u{201d} (damaged: it wasn't copied whole)",
                "\u{201c}Waves.mp4\u{201d} (damaged: it wasn't copied whole)"
            ]
        );
        assert_eq!(
            ignored(Language::German)[0],
            "\u{201e}Sunrise over the hills.png\u{201c} (beschädigt: nicht vollständig kopiert)"
        );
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
            airplay_left_out: Vec::new(),
            playlist: None,
            media_items: Vec::new(),
            media_playlists: Vec::new(),
            missing: 0,
            things: Vec::new(),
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

    /// A pack's window needs only its list; its opening stops when it is told to; and a song the list
    /// names that isn't in the file is said by its title.
    #[test]
    fn a_pack_says_what_it_holds_before_it_is_opened_and_its_opening_can_be_stopped() {
        let folder = crate::whole_file::tests::TestDir::new("pack-list");
        let dir = &folder.0;
        let song = sp_model::parse_song_text("River Song", "Light rises\n\nEvening falls\n");
        let list = PlaylistFile { name: "Sunday".to_owned(), items: Vec::new() };
        let export = Export::plan(vec![song.clone()], &[], Some(list), |_| None, &|_| None, |_| None);
        let pack = dir.join("Sunday.sppack");
        export.write(&pack).unwrap();
        let said = contents(&pack).expect("its list");
        let songs = vec![(song.id, "River Song".to_owned())];
        assert_eq!((said.name.as_str(), said.playlist.as_deref()), ("Sunday.sppack", Some("Sunday")));
        assert_eq!((&said.songs, said.pictures, said.videos), (&songs, 0, 0));
        assert!(open_until(&pack, &dir.join("stopped"), &AtomicBool::new(true)).is_err());
        let other = dir.join("letter.sppack");
        std::fs::write(&other, "a letter").unwrap();
        assert_eq!(contents(&other), None);

        let less = dir.join("Less.sppack");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&less).unwrap());
        zip.start_file("manifest.json", zip::write::SimpleFileOptions::default()).unwrap();
        let songs = [serde_json::json!({ "id": song.id, "title": song.title })];
        let manifest = serde_json::json!({ "format": FORMAT, "version": 1, "songs": songs });
        zip.write_all(manifest.to_string().as_bytes()).unwrap();
        zip.finish().unwrap();
        assert_eq!(contents(&less).expect("its list").songs.len(), 1);
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let opened = open(&less, &dir.join("less")).unwrap();
            assert!(opened.songs.is_empty());
            assert_eq!(opened.ignored, ["\u{201c}River Song\u{201d} (not in the file)"]);
        });
    }

    #[test]
    fn sizes_read_as_words() {
        assert_eq!(size_words(340 * 1024 * 1024), "340 MB");
        assert_eq!(size_words(1288 * 1024 * 1024), "1.3 GB");
        assert_eq!(size_words(10), "1 MB");
    }
}
