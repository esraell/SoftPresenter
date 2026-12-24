//! Playlists from the one file the program that made the `.pro` documents keeps them in (the file
//! `Library` in its folder `Playlists`), its lists of pictures and videos and of sounds, kept the
//! same way beside it (`Media`, `Audio`), and the list in an exported playlist (its entry `data`).
//! Only ever read, never written.
//!
//! The field numbers are from the same definitions as the song documents'
//! (`docs/licences/song-documents.md`). What comes: the folders and playlists in their order, and
//! in each its headings, songs, pictures, videos and sounds. A thing with no place in
//! [`CarriedItem`] keeps its name and its place in the order, and everything else the file holds
//! is counted, a field this reader doesn't know too.
//!
//! No song is opened here, nor is any path in the file: a song in a playlist is only a key to look
//! up among the songs the library's own folder gave ([`match_pro_songs`]).
//!
//! The file is a stranger's. One that can't be read right through is refused whole, so a playlist
//! never comes in with a hole nobody was told of. Folders are gone through with a list of what
//! waits, and an item's link is followed once, so nothing in the file can make the reader call
//! itself.

use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
};

use super::{
    DAMAGED, Fields, Item, Kind, LARGEST_PRO_FILE, ProFolder, ProKind, ProLeftOut, Value, bytes_of, first_bytes,
    left_out::{Part, any_says, says},
    number_of, read_media, url_names,
};
use crate::{
    ImageFit, Presentation, Reason,
    carried::{
        CarriedFile, CarriedItem, CarriedPlaylist, LeftBehind, LeftKind, MOST_CARRIED_ITEMS, MOST_CARRIED_PLAYLISTS,
    },
    tidy::{nfc, one_line},
};

/// The most items of all the playlists of one file; any more are counted and left out, as are
/// those past [`MOST_CARRIED_ITEMS`] in one playlist.
const MOST_ITEMS: usize = 100_000;
/// The most folders a playlist may be in, one in the other; what is deeper is counted.
const MOST_FOLDERS_DEEP: usize = 16;
/// The most characters of a name; a longer one is cut, and counted.
const MOST_NAME: usize = 1_000;
/// The most text, in bytes, in the names and paths handed over, each playlist's copy of its
/// folders' names counted. Over it the file is refused, as a small one could otherwise fill the
/// memory.
const MOST_TEXT: usize = 32 * 1024 * 1024;
/// The most names given of one kind of thing left behind.
const MOST_NAMES: usize = 10;

/// What a file's lists are of, as it says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProListsOf {
    /// It doesn't say, or says one this reader doesn't know.
    #[default]
    Unknown,
    /// Playlists of songs and what else a service has.
    Services,
    /// Lists of pictures and videos.
    Media,
    /// Lists of sounds.
    Sounds,
}

/// The playlists read from one file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProPlaylists {
    pub of: ProListsOf,
    /// In the file's order. Until [`match_pro_songs`] has gone over them, a song's key is only
    /// what the file says of its place.
    pub playlists: Vec<CarriedPlaylist>,
    /// What the file holds that doesn't come, or doesn't come whole.
    pub left: Vec<LeftBehind>,
}

/// Reads the playlists of one file: the bytes of `Playlists/Library`, `Playlists/Media` or
/// `Playlists/Audio`, or of the entry `data` of an exported playlist (the zip is the caller's to
/// open, with limits).
///
/// A song's key is its place in the folder `Libraries`, with `/` between the parts
/// (`Main/Lantern Song.pro`), or its file's name alone when the file says no more; never a whole
/// path. The song may be missing or another by that name: pass the songs found to
/// [`match_pro_songs`]. A key isn't cleaned as names are, so it can be matched: never show it.
///
/// **A path here is only text from a stranger's file.** Never open a song by its key; look it up
/// among the songs read from the library's own folder. Addresses and paths of pictures, videos and
/// sounds are handed over as they stand: a [`CarriedFile::path`] is whole (as on the computer the
/// file was made on) or from the program's own folder, and may be `//server/share/…`,
/// `\\server\share\…` or climb with `..`. **Whoever opens them must refuse those**, before so much as
/// looking whether they are there, as looking at a server can send the user's sign-in to it; and
/// must hold them to the other rules for the paths in song documents too: no links, and only what
/// ends as a picture, video or sound does.
///
/// A file that isn't one of these, or is damaged in a part that is read, is refused, and so is one
/// over the limits of size and text, or one that has its playlists only in the newer form later
/// versions know ([`Reason::NewerPlaylists`]). Past the limits of count and depth, what is left out
/// is counted, and so is a field that holds another sort of value than it should.
pub fn read_pro_playlists(bytes: &[u8]) -> Result<ProPlaylists, Reason> {
    if bytes.len() > LARGEST_PRO_FILE {
        return Err(Reason::PlaylistsTooLarge);
    }
    let mut reading = Reading::default();
    let (of, root) = reading.outer(bytes)?;
    reading.tree(root)?;
    Ok(ProPlaylists { of, playlists: reading.playlists, left: reading.left.list() })
}

/// What is counted as left behind, by kind, with the first names of each.
#[derive(Default)]
struct Left(BTreeMap<LeftKind, (usize, Vec<String>)>);

impl Left {
    fn add(&mut self, kind: LeftKind, count: usize, name: &str) {
        if count == 0 {
            return;
        }
        let (counted, names) = self.0.entry(kind).or_default();
        *counted += count;
        if !name.is_empty() && names.len() < MOST_NAMES && !names.iter().any(|named| named == name) {
            names.push(name.to_owned());
        }
    }

    fn list(self) -> Vec<LeftBehind> {
        self.0.into_iter().map(|(kind, (count, names))| LeftBehind { kind, count, names }).collect()
    }
}

/// A folder or playlist waiting to be read, with the folder it is in (its place among the folders
/// read) and how many folders that makes.
struct Waiting<'a> {
    message: &'a [u8],
    within: Option<usize>,
    deep: usize,
}

/// An item as the file has it: its name, the field saying what it is with what that holds, and
/// whether it is switched off.
#[derive(Default)]
struct ItemParts<'a> {
    name: &'a [u8],
    what: Option<(u64, &'a [u8])>,
    hidden: bool,
    /// It has one of the coloured marks a church can give items.
    marked: bool,
}

#[derive(Default)]
struct Reading {
    playlists: Vec<CarriedPlaylist>,
    /// Each folder's name, and the one it is in.
    folders: Vec<(String, Option<usize>)>,
    items: usize,
    text: usize,
    left: Left,
}

impl Reading {
    /// What the lists are of, and the message everything is in. A file holds it in an outer
    /// message, or is that message itself: the descriptions of an exported playlist differ. The
    /// two can't be taken for each other, as a field that is a number in one is a message or text
    /// in the other; nor can a song document for either.
    fn outer<'a>(&mut self, bytes: &'a [u8]) -> Result<(ProListsOf, &'a [u8]), Reason> {
        let (mut wrapped, mut bare, mut of, mut root) = (true, true, None, None);
        let mut newer = false;
        for read in Fields::of(bytes) {
            let (field, value) = read?;
            let (number, message) = (matches!(value, Value::Number(_)), matches!(value, Value::Bytes(_)));
            match field {
                2 => {
                    (wrapped, bare) = (wrapped && number, bare && message);
                    of = Some(number_of(&value));
                }
                3 => {
                    (wrapped, bare) = (wrapped && message, bare && number);
                    root = Some(bytes_of(&value));
                }
                // Where the newest definitions keep the lists, in another form. In the message by
                // itself they are other things.
                7 | 8 => newer |= says(&value),
                12 | 13 => (wrapped, bare) = (false, bare && message),
                _ => {}
            }
        }
        let in_root = root.is_some_and(|root| any_says(root, &[12, 13]));
        if wrapped && newer && of.is_some() && !in_root {
            return Err(Reason::NewerPlaylists);
        }
        // Which kind of list it is (3) is said by every one: without it, it is something else.
        let Some(root) = root.filter(|_| wrapped != bare) else { return Err(DAMAGED) };
        if bare {
            return Ok((ProListsOf::Unknown, bytes));
        }
        let of = match of {
            Some(1) => ProListsOf::Services,
            Some(2) => ProListsOf::Media,
            Some(3) => ProListsOf::Sounds,
            _ => ProListsOf::Unknown,
        };
        self.other_sorts(bytes, &[1, 4, 5, 6], &[], "")?;
        let mut roots = 0;
        for read in Fields::of(bytes) {
            match read? {
                // The program that wrote it, and the marks items can have (counted on the items).
                (1 | 2 | 4, _) => {}
                (3, _) => roots += 1,
                // The program's own two lists, of live inputs and downloads.
                (5 | 6, value) => {
                    let holds = any_says(bytes_of(&value), &[8, 9, 12, 13]);
                    self.left.add(LeftKind::Unknown, usize::from(holds), "");
                }
                _ => self.left.add(LeftKind::Unknown, 1, ""),
            }
        }
        self.left.add(LeftKind::Unknown, roots - 1, "");
        Ok((of, root))
    }

    /// Everything in the root, whose own name nobody sees.
    fn tree(&mut self, root: &[u8]) -> Result<(), Reason> {
        let mut waiting = Vec::new();
        self.node(&Waiting { message: root, within: None, deep: 0 }, true, &mut waiting)?;
        while let Some(next) = waiting.pop() {
            self.node(&next, false, &mut waiting)?;
        }
        Ok(())
    }

    /// One folder or playlist: a playlist's items are read, and what is in a folder is put on top
    /// of what waits, its first on the very top.
    fn node<'a>(&mut self, node: &Waiting<'a>, is_root: bool, waiting: &mut Vec<Waiting<'a>>) -> Result<(), Reason> {
        let name = self.name(first_bytes(node.message, 2)?)?;
        self.other_sorts(node.message, &[1, 2, 5, 6, 7, 8, 9, 12, 13, 14, 15, 16], &[3, 4, 10, 11], &name)?;
        let (mut kind, mut inside, mut items, mut timed, mut follows) = (0, None, None, false, false);
        for read in Fields::of(node.message) {
            match read? {
                // Its id and name, and whether it was open in the program's list.
                (1 | 2 | 4, _) => {}
                (3, value) => kind = number_of(&value),
                // The layer it plays on.
                (5, value) => self.count(LeftKind::Playback, any_says(bytes_of(&value), &[1]), &name),
                (6, value) => follows |= says(&value),
                (7, value) => self.count(LeftKind::Shortcuts, any_says(bytes_of(&value), &[1, 2]), &name),
                // Two more places for what 12 and 13 hold, which nobody says are used: not read.
                (8 | 9, value) => self.count(LeftKind::Unknown, says(&value), &name),
                (10 | 11, value) => timed |= says(&value),
                (12, value) => {
                    let again = inside.replace(bytes_of(&value)).is_some();
                    self.count(LeftKind::Unknown, again, &name);
                }
                (13, value) => {
                    let again = items.replace(bytes_of(&value)).is_some();
                    self.count(LeftKind::Unknown, again, &name);
                }
                (14, value) => follows |= any_says(bytes_of(&value), &[1]),
                // The plan online it was made from: the link is lost, its items come.
                (15, value) => self.count(LeftKind::Notes, says(&value), &name),
                // It starts when the program does.
                (16, value) => self.count(LeftKind::Actions, any_says(bytes_of(&value), &[1]), &name),
                _ => self.left.add(LeftKind::Unknown, 1, &name),
            }
        }
        self.count(LeftKind::Movement, timed, &name);
        // A list of whatever is in a folder of files, which it only names.
        self.count(LeftKind::Unknown, follows || kind == 3, &name);
        self.count(LeftKind::Unknown, kind > 4, &name);

        let mut children = Vec::new();
        let mut cut = 0;
        for read in Fields::of(inside.unwrap_or_default()) {
            match read? {
                (1, Value::Bytes(message)) => {
                    let known = self.playlists.len() + self.folders.len() + waiting.len() + children.len();
                    if node.deep > MOST_FOLDERS_DEEP || known >= MOST_CARRIED_PLAYLISTS {
                        cut += 1;
                    } else {
                        children.push(message);
                    }
                }
                _ => self.left.add(LeftKind::Unknown, 1, &name),
            }
        }
        self.left.add(LeftKind::Cut, cut, &name);
        let is_folder = is_root || !children.is_empty() || cut > 0 || matches!(kind, 2 | 4);

        let carried = self.items(items.unwrap_or_default(), &name)?;
        if !is_folder || !carried.is_empty() {
            let folders = self.folders_down_to(node.within)?;
            let id = self.name(first_bytes(first_bytes(node.message, 1)?, 1)?)?;
            self.playlists.push(CarriedPlaylist {
                id,
                name: name.clone(),
                folders,
                items: carried,
                ..Default::default()
            });
        } else if children.is_empty() && cut == 0 && !is_root {
            // A folder with nothing in it.
            self.left.add(LeftKind::Notes, 1, &name);
        }
        let within = if is_root {
            None
        } else if children.is_empty() {
            return Ok(());
        } else {
            self.folders.push((name, node.within));
            Some(self.folders.len() - 1)
        };
        let next = children.into_iter().rev().map(|message| Waiting { message, within, deep: node.deep + 1 });
        waiting.extend(next);
        Ok(())
    }

    /// The names of the folders down to this one, the outermost first.
    fn folders_down_to(&mut self, mut within: Option<usize>) -> Result<Vec<String>, Reason> {
        let mut names = Vec::new();
        while let Some(at) = within {
            let (name, outer) = self.folders[at].clone();
            self.charge(name.len())?;
            names.push(name);
            within = outer;
        }
        names.reverse();
        Ok(names)
    }

    fn items(&mut self, message: &[u8], list: &str) -> Result<Vec<CarriedItem>, Reason> {
        let mut items = Vec::new();
        for read in Fields::of(message) {
            match read? {
                (1, Value::Bytes(message)) => {
                    if items.len() == MOST_CARRIED_ITEMS || self.items == MOST_ITEMS {
                        self.left.add(LeftKind::Cut, 1, list);
                        continue;
                    }
                    self.items += 1;
                    items.push(self.item(message)?);
                }
                _ => self.left.add(LeftKind::Unknown, 1, list),
            }
        }
        Ok(items)
    }

    /// One item. One made from a plan online holds the plan's item, and in it the item of this
    /// library it was linked to, which is the one that comes. A place kept can hold an item the
    /// same way. Each is gone into once.
    fn item(&mut self, message: &[u8]) -> Result<CarriedItem, Reason> {
        let mut item = self.parts(message)?;
        let (mut planned, mut kept, mut heading) = (false, false, false);
        if let Some((6, plan)) = item.what {
            self.other_sorts(plan, &[1, 2], &[], "")?;
            let (mut of_plan, mut linked) = (&[][..], &[][..]);
            for read in Fields::of(plan) {
                match read? {
                    (1, value) => of_plan = bytes_of(&value),
                    (2, value) => linked = bytes_of(&value),
                    _ => self.left.add(LeftKind::Unknown, 1, ""),
                }
            }
            let linked = self.parts(linked)?;
            planned = true;
            self.other_sorts(of_plan, &[5], &[1], "")?;
            heading = plan_heading(of_plan)?;
            // Its own name, else the linked item's, else the plan's.
            let names = [item.name, linked.name, first_bytes(of_plan, 5)?];
            item = ItemParts {
                name: names.into_iter().find(|name| !is_blank(name)).unwrap_or_default(),
                what: linked.what,
                hidden: item.hidden || linked.hidden,
                marked: item.marked || linked.marked,
            };
        }
        if let Some((8, place)) = item.what {
            self.other_sorts(place, &[1], &[], "")?;
            let mut linked = &[][..];
            for read in Fields::of(place) {
                match read? {
                    (1, value) => linked = bytes_of(&value),
                    _ => self.left.add(LeftKind::Unknown, 1, ""),
                }
            }
            let linked = self.parts(linked)?;
            (kept, heading) = (true, false);
            item = ItemParts {
                name: if is_blank(item.name) { linked.name } else { item.name },
                what: linked.what,
                hidden: item.hidden || linked.hidden,
                marked: item.marked || linked.marked,
            };
        }
        let mut name = item.name;
        if let Some((5, cue)) = item.what
            && is_blank(name)
        {
            name = first_bytes(cue, 2)?;
        }
        let name = self.name(name)?;
        // The link to the plan is lost, and so are marks.
        self.count(LeftKind::Notes, planned, &name);
        self.count(LeftKind::Notes, item.marked, &name);
        // Switched off there. Nothing here can be, so it stands in the list like any other.
        self.count(LeftKind::Notes, item.hidden, &name);
        match item.what {
            Some((3, heading)) => self.heading(heading, name),
            Some((4, song)) => self.song(song, name),
            Some((5, cue)) => self.cue(cue, name),
            // Nothing held or linked to: a heading of the plan, or a place kept.
            None if planned || kept => Ok(if heading { CarriedItem::Heading(name) } else { CarriedItem::Other(name) }),
            // None the reader knows, or a plan's item or a kept place in another.
            _ => {
                self.left.add(LeftKind::Unknown, 1, &name);
                Ok(CarriedItem::Other(name))
            }
        }
    }

    fn parts<'a>(&mut self, message: &'a [u8]) -> Result<ItemParts<'a>, Reason> {
        self.other_sorts(message, &[1, 2, 3, 4, 5, 6, 7, 8], &[9], "")?;
        let mut parts = ItemParts::default();
        for read in Fields::of(message) {
            match read? {
                (1, _) => {}
                (2, value) => parts.name = bytes_of(&value),
                (field @ (3..=6 | 8), value) => {
                    let again = parts.what.replace((field, bytes_of(&value))).is_some();
                    self.count(LeftKind::Unknown, again, "");
                }
                (7, _) => parts.marked = true,
                (9, value) => parts.hidden = number_of(&value) != 0,
                _ => self.left.add(LeftKind::Unknown, 1, ""),
            }
        }
        Ok(parts)
    }

    fn heading(&mut self, message: &[u8], name: String) -> Result<CarriedItem, Reason> {
        self.other_sorts(message, &[1, 2], &[], &name)?;
        for read in Fields::of(message) {
            match read? {
                (1, color) => self.count(LeftKind::Looks, any_says(bytes_of(&color), &[1, 2, 3, 4]), &name),
                (2, _) => self.left.add(LeftKind::Actions, 1, &name),
                _ => self.left.add(LeftKind::Unknown, 1, &name),
            }
        }
        Ok(CarriedItem::Heading(name))
    }

    fn song(&mut self, message: &[u8], name: String) -> Result<CarriedItem, Reason> {
        self.other_sorts(message, &[1, 2, 4, 5], &[3], &name)?;
        let (mut key, mut order_id, mut order) = (String::new(), false, &[][..]);
        for read in Fields::of(message) {
            match read? {
                (1, url) => {
                    let (names, _) = self.places(bytes_of(&url))?;
                    key = song_key(&names);
                }
                (2, id) => order_id = any_says(bytes_of(&id), &[1]),
                // It ran on the layer for announcements.
                (3, layer) => self.count(LeftKind::Playback, says(&layer), &name),
                (4, value) => self.count(LeftKind::Chords, any_says(bytes_of(&value), &[1, 2]), &name),
                (5, value) => order = bytes_of(&value),
                _ => self.left.add(LeftKind::Unknown, 1, &name),
            }
        }
        self.charge(key.len())?;
        let title = if name.is_empty() {
            let file = last_part(&key);
            self.name(file.strip_suffix(".pro").unwrap_or(file).as_bytes())?
        } else {
            name
        };
        let arrangement = Some(self.name(order)?).filter(|order| !order.is_empty());
        // An order given by its id alone, which the songs read don't keep.
        self.count(LeftKind::Unknown, order_id && arrangement.is_none(), &title);
        Ok(CarriedItem::Song { key, title, arrangement })
    }

    /// An item that does something by itself: it shows a picture or video, or plays a sound, which
    /// comes; or it is a camera, a web page, a slide or another action, which doesn't.
    fn cue(&mut self, message: &[u8], name: String) -> Result<CarriedItem, Reason> {
        self.other_sorts(message, &[2, 10], &[], &name)?;
        let mut left = ProLeftOut::default();
        left.note(Part::Slide, message);
        let (mut shown, mut slides, mut more): (Option<Item>, usize, usize) = (None, 0, 0);
        for read in Fields::of(message) {
            let (10, action) = read? else { continue };
            self.other_sorts(bytes_of(&action), &[20, 23], &[], &name)?;
            left.note(Part::Action, bytes_of(&action));
            for read in Fields::of(bytes_of(&action)) {
                match read? {
                    (20, media) => {
                        let media = bytes_of(&media);
                        self.fits(media.len())?;
                        let item = read_media(media)?;
                        if shown.is_none() { shown = Some(item) } else { more += 1 }
                    }
                    (23, _) => slides += 1,
                    _ => {}
                }
            }
        }
        self.left.add(LeftKind::Media, more, &name);
        self.left.add(LeftKind::Unknown, slides, &name);
        if let Some(item) = &shown {
            left.add_all(item.left_out);
            // Playing in front of a slide, or fitted into the screen another way, has no place here.
            self.count(LeftKind::Playback, item.in_front || item.fit != ImageFit::Fit, &name);
        }
        for (kind, count) in left.once().list() {
            self.left.add(kind_of(kind), count, &name);
        }
        let Some(item) = shown else {
            // Not even an action the counts above name.
            self.count(LeftKind::Unknown, slides == 0 && left.is_empty(), &name);
            return Ok(CarriedItem::Other(name));
        };
        let (kind, looping) = match item.kind {
            Some(Kind::Picture | Kind::Sound) => (LeftKind::Media, false),
            Some(Kind::Video { looping }) => (LeftKind::Media, looping),
            Some(Kind::Camera) => (LeftKind::Cameras, false),
            Some(Kind::Web) => (LeftKind::WebPages, false),
            None => (LeftKind::Unknown, false),
        };
        let mut paths = file_paths(&item.names, item.folder).into_iter().filter(|_| kind == LeftKind::Media);
        match paths.next() {
            Some(path) => {
                let other = paths.next();
                self.charge(path.len() + other.as_ref().map_or(0, String::len))?;
                let name = if name.is_empty() { self.name(last_part(&path).as_bytes())? } else { name };
                Ok(CarriedItem::Media(CarriedFile {
                    path: PathBuf::from(path),
                    other: other.map(PathBuf::from),
                    name,
                    looping,
                }))
            }
            // One of the others, or with no name a file could have here.
            None => {
                self.left.add(kind, 1, &name);
                Ok(CarriedItem::Other(name))
            }
        }
    }

    /// Counts one more of this kind, when there is one.
    fn count(&mut self, kind: LeftKind, there: bool, name: &str) {
        self.left.add(kind, usize::from(there), name);
    }

    /// Counts the fields of a message that hold another sort of value than they should: a number
    /// where a message or text belongs (`messages`), or the other way round (`numbers`). Nothing
    /// is read from such a field.
    fn other_sorts(&mut self, message: &[u8], messages: &[u64], numbers: &[u64], name: &str) -> Result<(), Reason> {
        for read in Fields::of(message) {
            let (field, value) = read?;
            let wrong = (messages.contains(&field) && !matches!(value, Value::Bytes(_)))
                || (numbers.contains(&field) && !matches!(value, Value::Number(_)));
            self.count(LeftKind::Unknown, wrong, name);
        }
        Ok(())
    }

    /// A name to hand over: made clean ([`clean_name`]), of at most [`MOST_NAME`] characters.
    fn name(&mut self, bytes: &[u8]) -> Result<String, Reason> {
        // A character is four bytes at most: no more is looked at, however long it says it is.
        let start = &bytes[..bytes.len().min(MOST_NAME * 4)];
        let clean = clean_name(&String::from_utf8_lossy(start));
        let mut letters = clean.chars();
        let name: String = letters.by_ref().take(MOST_NAME).collect();
        if letters.next().is_some() || start.len() < bytes.len() {
            self.left.add(LeftKind::Cut, 1, &name);
        }
        self.charge(name.len())?;
        Ok(name)
    }

    /// The ways an address names its file, and the known folder of the second.
    fn places(&mut self, url: &[u8]) -> Result<(Vec<String>, ProFolder), Reason> {
        self.fits(url.len())?;
        self.other_sorts(url, &[1, 2, 4], &[], "")?;
        url_names(url)
    }

    /// Refuses a part that alone is more than the text of a whole file may be, before it is read.
    fn fits(&self, length: usize) -> Result<(), Reason> {
        if length > MOST_TEXT { Err(Reason::PlaylistsTooLarge) } else { Ok(()) }
    }

    fn charge(&mut self, length: usize) -> Result<(), Reason> {
        self.text += length;
        self.fits(self.text)
    }
}

/// A name on one line, its spaces and invisible letters tidied as a song's title is, without the
/// marks that turn the direction of writing, which could make it read as another.
fn clean_name(text: &str) -> String {
    let turns = |c: &char| matches!(*c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let plain: String = text.chars().filter(|c| !turns(c)).map(|c| if c.is_control() { ' ' } else { c }).collect();
    one_line(&plain)
}

/// Whether an item of a plan online is a heading there.
fn plan_heading(item: &[u8]) -> Result<bool, Reason> {
    let mut heading = false;
    for read in Fields::of(item) {
        if let (1, kind) = read? {
            heading = number_of(&kind) == 3;
        }
    }
    Ok(heading)
}

fn is_blank(text: &[u8]) -> bool {
    text.trim_ascii().is_empty()
}

/// What a kind of thing an action or a media item holds is counted as here.
fn kind_of(kind: ProKind) -> LeftKind {
    match kind {
        ProKind::Cameras => LeftKind::Cameras,
        ProKind::Timers | ProKind::TimerActions => LeftKind::Timers,
        ProKind::WebPages | ProKind::WebMedia => LeftKind::WebPages,
        ProKind::Sounds => LeftKind::Sounds,
        ProKind::MoreVideos | ProKind::NoFile => LeftKind::Media,
        ProKind::InFront | ProKind::Effects | ProKind::Playback | ProKind::Announcements => LeftKind::Playback,
        ProKind::HiddenBoxes
        | ProKind::LinkedBoxes
        | ProKind::MoreReferences
        | ProKind::RepeatedWords
        | ProKind::Shapes => LeftKind::Boxes,
        ProKind::BoxLooks | ProKind::TextLooks => LeftKind::Looks,
        ProKind::Builds | ProKind::Transitions | ProKind::Timelines | ProKind::GoesOnByItself => LeftKind::Movement,
        ProKind::Chords | ProKind::ChordCharts | ProKind::MusicKeys => LeftKind::Chords,
        ProKind::SongNotes | ProKind::SongDetails => LeftKind::Notes,
        ProKind::GroupKeys | ProKind::SlideKeys => LeftKind::Shortcuts,
        ProKind::Macros
        | ProKind::Props
        | ProKind::Messages
        | ProKind::Clears
        | ProKind::StageLayouts
        | ProKind::ScreenLooks
        | ProKind::Devices
        | ProKind::OtherActions => LeftKind::Actions,
        ProKind::SlidesCut | ProKind::BoxesCut => LeftKind::Cut,
        ProKind::Unknown => LeftKind::Unknown,
    }
}

/// The path in a `file://` address of this computer's own, with its `%20`s and the like turned
/// back into letters; another name as it is. `None` for any other address, or one of another
/// computer, whose name must not be lost on the way to whoever refuses it.
fn own_path(address: &str) -> Option<String> {
    let Some(rest) = address.get(..7).filter(|scheme| scheme.eq_ignore_ascii_case("file://")).map(|_| &address[7..])
    else {
        return (!address.contains("://")).then(|| address.to_owned());
    };
    let host = &rest[..rest.find('/')?];
    if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
        return None;
    }
    let path = crate::address_path(address);
    // `/C:/Users/…`, a path on a drive.
    let on_a_drive = matches!(path.as_bytes(), [b'/', drive, b':', ..] if drive.is_ascii_alphabetic());
    Some(if on_a_drive { path[1..].to_owned() } else { path })
}

/// The parts of a path written on either system, but for empty ones and `.`.
fn parts_of(path: &str) -> Vec<&str> {
    path.split(['/', '\\']).filter(|part| !part.is_empty() && *part != ".").collect()
}

fn last_part(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or_default().trim()
}

/// A song's key from the ways its file is named (see [`read_pro_playlists`]): its place in the
/// folder `Libraries` by the first of them that goes through one, the path from a known folder
/// before the address, which is of the computer the file was made on; else the file's name. Empty
/// when none gives one.
fn song_key(names: &[String]) -> String {
    let name = |at: usize| names.get(at).map(|name| name.trim()).filter(|name| !name.is_empty());
    let address = name(0).and_then(own_path);
    let paths = [name(1), address.as_deref(), name(2)];
    let mut file = "";
    for path in paths.into_iter().flatten() {
        let parts = parts_of(path);
        if parts.contains(&"..") {
            continue;
        }
        let libraries = parts.iter().rposition(|part| part.eq_ignore_ascii_case("Libraries"));
        if let Some(inside) = libraries.map(|at| &parts[at + 1..]).filter(|inside| !inside.is_empty()) {
            return inside.join("/");
        }
        if file.is_empty() {
            file = parts.last().copied().unwrap_or_default();
        }
    }
    file.to_owned()
}

/// Where a picture, video or sound may be, from the ways it is named, the likeliest first: its path
/// from the program's own folder, which holds wherever the library is now; its address; its path
/// from the disk; its path from the file's own folder. None that can't be said as one path.
fn file_paths(names: &[String], folder: ProFolder) -> Vec<String> {
    let name = |at: usize| names.get(at).map(|name| name.trim()).filter(|name| !name.is_empty());
    let local = |from: ProFolder| name(1).filter(|_| folder == from);
    let all = [
        local(ProFolder::Program).map(str::to_owned),
        name(0).and_then(own_path),
        local(ProFolder::Disk).map(|path| format!("/{}", path.trim_start_matches('/'))),
        name(2).map(str::to_owned),
    ];
    let mut paths: Vec<String> = all.into_iter().flatten().filter(|path| !last_part(path).is_empty()).collect();
    paths.dedup();
    paths
}

/// A song found in the library, as [`match_pro_songs`] needs to know it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProSongKnown {
    /// Its file's place in the folder `Libraries`, with `/` between the parts, the library's
    /// folder among them however little of the library was chosen (`Main/Lantern Song.pro`).
    pub key: String,
    /// The names of its orders.
    pub orders: Vec<String>,
    /// Which of them it is sung in when nobody asks for another.
    pub own: Option<usize>,
}

impl ProSongKnown {
    pub fn of(key: impl Into<String>, song: &Presentation) -> ProSongKnown {
        ProSongKnown {
            key: key.into(),
            orders: song.arrangements.iter().map(|order| order.name.clone()).collect(),
            own: song.arrangements.iter().position(|order| Some(order.id) == song.arrangement),
        }
    }
}

/// What [`match_pro_songs`] couldn't settle: the titles of the items, one for each.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProSongsMatched {
    /// How many items found their song, those found by name only among them.
    pub found: usize,
    /// Those found by their file's name only, as the playlist gives no place in the libraries (it
    /// names a file elsewhere, or a name alone): it may be another song, or another copy of it, so
    /// the person must be told to check.
    pub by_name: Vec<String>,
    /// Those whose song isn't among the songs found.
    pub missing: Vec<String>,
    /// Those that could be either of two songs or more: none was chosen.
    pub several: Vec<String>,
    /// Those that ask for an order their song has none of, or two of by that name: they have the
    /// song's own.
    pub orders: Vec<String>,
}

/// Joins the songs in playlists to the songs found in the library, giving each item its song's
/// key. A song is the one at the place the playlist says (letters' case and how accents are
/// written aside, as both systems hold them equal). When the playlist gives no place in the
/// libraries, but a name alone or a file elsewhere, it is the one song of that file name, and the
/// item is named as found by name only ([`ProSongsMatched::by_name`]). Between two songs of the name
/// none is guessed: such an item, and one whose song isn't there, is named, and its key stays what
/// the playlist says.
///
/// An order an item asks for is left on it when its song has one of that name and it isn't the
/// song's own.
pub fn match_pro_songs(playlists: &mut [CarriedPlaylist], songs: &[ProSongKnown]) -> ProSongsMatched {
    let folded = |text: &str| nfc(text).to_lowercase();
    let (mut places, mut files): (HashMap<String, Vec<usize>>, HashMap<String, Vec<usize>>) = Default::default();
    for (at, song) in songs.iter().enumerate() {
        places.entry(folded(&song.key)).or_default().push(at);
        files.entry(folded(last_part(&song.key))).or_default().push(at);
    }
    let mut matched = ProSongsMatched::default();
    for playlist in playlists {
        playlist.by_name.clear();
        for item in &mut playlist.items {
            let CarriedItem::Song { key, title, arrangement } = item else { continue };
            let by_name = !key.contains('/');
            let known = if by_name { &files } else { &places };
            let there: &[usize] = known.get(&folded(key)).map_or(&[][..], Vec::as_slice);
            let song = match there {
                [] => {
                    matched.missing.push(title.clone());
                    continue;
                }
                [one] => &songs[*one],
                // Places the two systems hold equal, and a disk that doesn't: the one written the same.
                several => {
                    let mut same = several.iter().map(|&at| &songs[at]).filter(|song| !by_name && song.key == *key);
                    let (Some(one), None) = (same.next(), same.next()) else {
                        matched.several.push(title.clone());
                        continue;
                    };
                    one
                }
            };
            matched.found += 1;
            if by_name {
                matched.by_name.push(title.clone());
                playlist.by_name.push(title.clone());
            }
            key.clone_from(&song.key);
            let Some(asked) = arrangement.take() else { continue };
            let mut named = song.orders.iter().enumerate().filter(|(_, order)| clean_name(order) == asked);
            match (named.next(), named.next()) {
                (Some((at, _)), None) if Some(at) == song.own => {}
                // By the name as the song has it.
                (Some((_, order)), None) => *arrangement = Some(order.clone()),
                _ => matched.orders.push(title.clone()),
            }
        }
    }
    matched
}

#[cfg(test)]
mod tests {
    use super::super::example::*;
    use super::*;

    /// A list or folder: its name, its kind, and what is in it.
    fn list(name: &str, kind: u64, holds: &[u8]) -> Vec<u8> {
        [field(1, &uuid("list")), field(2, name.as_bytes()), number(3, kind), holds.to_vec()].concat()
    }

    fn playlist(name: &str, items: &[Vec<u8>]) -> Vec<u8> {
        let items: Vec<u8> = items.iter().flat_map(|item| field(1, item)).collect();
        list(name, 1, &field(13, &items))
    }

    fn folder(name: &str, inside: &[Vec<u8>]) -> Vec<u8> {
        let inside: Vec<u8> = inside.iter().flat_map(|list| field(1, list)).collect();
        list(name, 2, &field(12, &inside))
    }

    /// A file of these lists.
    fn file(of: u64, lists: &[Vec<u8>]) -> Vec<u8> {
        let inside: Vec<u8> = lists.iter().flat_map(|list| field(1, list)).collect();
        [field(1, b""), number(2, of), field(3, &list("", 4, &field(12, &inside)))].concat()
    }

    fn holding(name: &str, field_number: u64, what: &[u8]) -> Vec<u8> {
        [field(1, &uuid("item")), field(2, name.as_bytes()), field(field_number, what)].concat()
    }

    fn heading(name: &str) -> Vec<u8> {
        holding(name, 3, &[])
    }

    /// An address, and a path from a known folder.
    fn url(address: &str, root: u64, local: &str) -> Vec<u8> {
        [field(1, address.as_bytes()), field(4, &[number(1, root), field(2, local.as_bytes())].concat())].concat()
    }

    /// A song at a place in the program's own folder.
    fn song(name: &str, place: &str) -> Vec<u8> {
        holding(name, 4, &field(1, &url("", 10, place)))
    }

    /// The same, asking for an order.
    fn song_in_order(name: &str, place: &str, order: &str) -> Vec<u8> {
        let asks = [field(1, &url("", 10, place)), field(2, &uuid("order")), field(5, order.as_bytes())].concat();
        holding(name, 4, &asks)
    }

    fn showing(name: &str, media: &[u8]) -> Vec<u8> {
        holding(name, 5, &field(10, &typed_media_action(media)))
    }

    fn carried(key: &str, title: &str) -> CarriedItem {
        CarriedItem::Song { key: key.to_owned(), title: title.to_owned(), arrangement: None }
    }

    fn known(key: &str) -> ProSongKnown {
        ProSongKnown { key: key.to_owned(), ..ProSongKnown::default() }
    }

    fn left(read: &ProPlaylists) -> Vec<(LeftKind, usize)> {
        read.left.iter().map(|left| (left.kind, left.count)).collect()
    }

    fn items_of(items: &[Vec<u8>]) -> (Vec<CarriedItem>, ProPlaylists) {
        let read = read_pro_playlists(&file(1, &[playlist("Sunday", items)])).unwrap();
        (read.playlists[0].items.clone(), read)
    }

    #[test]
    fn a_playlist_comes_with_its_headings_songs_and_media_in_order() {
        let place = |name: &str| holding(name, 8, &[]);
        let clip = item("file:///Users/anna/Movies/Dawn%20light.mp4", VIDEO, &video_playing(true));
        let (items, read) = items_of(&[
            heading("Worship"),
            song("Lantern Song", "Libraries/Main/Lantern Song.pro"),
            song_in_order("Harbour Lights", "Libraries/Main/Harbour Lights.pro", "Short"),
            showing("Dawn", &clip),
            place("Sermon slides"),
        ]);
        assert_eq!(read.of, ProListsOf::Services);
        assert_eq!(read.playlists.len(), 1);
        assert_eq!((read.playlists[0].name.as_str(), read.playlists[0].id.as_str()), ("Sunday", "list"));
        assert!(read.playlists[0].folders.is_empty());
        let harbour = CarriedItem::Song {
            key: "Main/Harbour Lights.pro".into(),
            title: "Harbour Lights".into(),
            arrangement: Some("Short".into()),
        };
        let dawn = CarriedFile {
            path: "/Users/anna/Movies/Dawn light.mp4".into(),
            other: None,
            name: "Dawn".into(),
            looping: true,
        };
        let expected = [
            CarriedItem::Heading("Worship".into()),
            carried("Main/Lantern Song.pro", "Lantern Song"),
            harbour,
            CarriedItem::Media(dawn),
            CarriedItem::Other("Sermon slides".into()),
        ];
        assert_eq!(items, expected);
        assert!(read.left.is_empty(), "{:?}", read.left);
    }

    #[test]
    fn folders_in_folders_keep_their_names_and_the_files_order() {
        let read = read_pro_playlists(&file(
            1,
            &[
                playlist("First", &[]),
                folder(
                    "2026",
                    &[playlist("May", &[]), folder("Feasts", &[playlist("Easter", &[])]), playlist("June", &[])],
                ),
                folder("Empty", &[]),
                playlist("Last", &[heading("End")]),
            ],
        ))
        .unwrap();
        let lists: Vec<(&str, Vec<&str>)> = read
            .playlists
            .iter()
            .map(|list| (list.name.as_str(), list.folders.iter().map(String::as_str).collect()))
            .collect();
        let expected = [
            ("First", vec![]),
            ("May", vec!["2026"]),
            ("Easter", vec!["2026", "Feasts"]),
            ("June", vec!["2026"]),
            ("Last", vec![]),
        ];
        assert_eq!(lists, expected);
        assert_eq!(read.left, [LeftBehind { kind: LeftKind::Notes, count: 1, names: vec!["Empty".into()] }]);
    }

    #[test]
    fn the_list_of_an_exported_playlist_is_read_without_the_outer_message_too() {
        let bare = list("PLAYLIST", 1, &field(12, &field(1, &playlist("Sunday", &[heading("Worship")]))));
        let read = read_pro_playlists(&bare).unwrap();
        assert_eq!(read.of, ProListsOf::Unknown);
        assert_eq!(read.playlists.len(), 1);
        assert_eq!(read.playlists[0].name, "Sunday");
        assert_eq!(read.playlists[0].items, [CarriedItem::Heading("Worship".into())]);
        assert!(read.left.is_empty(), "{:?}", read.left);
    }

    #[test]
    fn a_songs_key_is_its_place_in_the_libraries_and_never_a_whole_path() {
        let key = |address: &str, root: u64, local: &str| {
            let (items, _) = items_of(&[holding("", 4, &field(1, &url(address, root, local)))]);
            let CarriedItem::Song { key, title, .. } = items[0].clone() else { panic!("{items:?}") };
            (key, title)
        };
        let is = |key: &str, title: &str| (key.to_owned(), title.to_owned());
        assert_eq!(key("", 10, "Libraries/Main/Tide.pro"), is("Main/Tide.pro", "Tide"));
        assert_eq!(key("", 3, r"Songs\Libraries\Main\Tide.pro"), is("Main/Tide.pro", "Tide"));
        let address = "file:///C:/Users/Anna/Documents/Songs/Libraries/Main/Deep%20Tide.pro";
        assert_eq!(key(address, 0, ""), is("Main/Deep Tide.pro", "Deep Tide"));
        // No place in the libraries: the file's name alone, whatever the rest is.
        assert_eq!(key("file:///Users/anna/Desktop/Tide.pro", 0, ""), is("Tide.pro", "Tide"));
        assert_eq!(key("Tide.pro", 0, ""), is("Tide.pro", "Tide"));
        // Another computer, another kind of address, a path that climbs: nothing of them.
        for bad in ["file://server/Libraries/Main/Tide.pro", "https://example.org/Libraries/Main/Tide.pro"] {
            assert_eq!(key(bad, 0, ""), is("", ""), "{bad}");
        }
        assert_eq!(key("", 10, "Libraries/../../Tide.pro"), is("", ""));
        assert_eq!(key("file:///Libraries/%2e%2e/Tide.pro", 0, ""), is("", ""));
    }

    #[test]
    fn a_picture_or_video_has_one_path_and_none_of_another_computers() {
        let path = |address: &str, root: u64, local: &str| {
            let media = [field(1, &uuid("media")), field(2, &url(address, root, local)), field(PICTURE, &[])].concat();
            let (items, read) = items_of(&[showing("", &media)]);
            match &items[0] {
                CarriedItem::Media(file) => Some((file.path.to_string_lossy().into_owned(), file.name.clone())),
                _ => {
                    assert_eq!(left(&read), [(LeftKind::Media, 1)]);
                    None
                }
            }
        };
        let is = |path: &str, name: &str| Some((path.to_owned(), name.to_owned()));
        let old = "file:///Users/anna/Old/Sky.png";
        assert_eq!(path(old, 10, "Media/Sky.png"), is("Media/Sky.png", "Sky.png"), "where the library is now");
        assert_eq!(path(old, 2, "Old/Sky.png"), is("/Users/anna/Old/Sky.png", "Sky.png"));
        assert_eq!(path("file:///D:/Pictures/Sky.png", 0, ""), is("D:/Pictures/Sky.png", "Sky.png"));
        assert_eq!(path("", 1, "Pictures/Sky.png"), is("/Pictures/Sky.png", "Sky.png"));
        assert_eq!(path("file://server/share/Sky.png", 0, ""), None);
        assert_eq!(path("https://example.org/Sky.png", 0, ""), None);
        assert_eq!(path("", 0, ""), None);
        // For the import to refuse: handed over as it is, not made into another.
        assert_eq!(path("file:////server/share/Sky.png", 0, ""), is("//server/share/Sky.png", "Sky.png"));
        assert_eq!(path("", 10, "../../Sky.png"), is("../../Sky.png", "Sky.png"));
        // The next place it names is handed over too, once.
        let names = |local: &str| [old.to_owned(), local.to_owned(), String::new()];
        assert_eq!(
            file_paths(&names("Media/Sky.png"), ProFolder::Program),
            ["Media/Sky.png", "/Users/anna/Old/Sky.png"]
        );
        assert_eq!(file_paths(&names("Users/anna/Old/Sky.png"), ProFolder::Disk), ["/Users/anna/Old/Sky.png"]);
    }

    #[test]
    fn lists_of_media_and_of_sounds_say_so() {
        let bell = showing("Bell", &item("file:///Music/Bell.mp3", SOUND, &[]));
        let read =
            read_pro_playlists(&file(3, &[playlist("Before the service", std::slice::from_ref(&bell))])).unwrap();
        assert_eq!(read.of, ProListsOf::Sounds);
        let file_of = CarriedFile { path: "/Music/Bell.mp3".into(), other: None, name: "Bell".into(), looping: false };
        assert_eq!(read.playlists[0].items, [CarriedItem::Media(file_of)]);
        assert!(read.left.is_empty(), "{:?}", read.left);
        assert_eq!(read_pro_playlists(&file(2, &[])).unwrap().of, ProListsOf::Media);
        assert_eq!(read_pro_playlists(&file(9, &[])).unwrap().of, ProListsOf::Unknown);
    }

    #[test]
    fn an_item_that_doesnt_come_keeps_its_place_and_is_counted() {
        let action_item = |name: &str, does: u64| holding(name, 5, &field(10, &action(does, &[])));
        for (what, item, counted) in [
            ("a camera", showing("It", &item("", CAMERA, &[])), LeftKind::Cameras),
            (
                "a web page",
                showing("It", &item("", WEB_PAGE, &web_page_at("https://example.org/"))),
                LeftKind::WebPages,
            ),
            ("a picture with no file", showing("It", &item("", PICTURE, &[])), LeftKind::Media),
            ("a macro", action_item("It", 40), LeftKind::Actions),
            ("a slide of its own", action_item("It", 23), LeftKind::Unknown),
            ("nothing", holding("It", 5, &[]), LeftKind::Unknown),
            ("a kind from a later version", holding("It", 98, b"new"), LeftKind::Unknown),
            ("a place in a place", holding("It", 8, &field(1, &holding("", 8, &[]))), LeftKind::Unknown),
        ] {
            let (items, read) = items_of(&[heading("Before"), item, heading("After")]);
            assert_eq!(items.len(), 3, "{what}");
            assert_eq!(items[1], CarriedItem::Other("It".into()), "{what}");
            assert!(read.left.iter().any(|left| left.kind == counted), "{what}: {:?}", read.left);
            assert!(read.left.iter().any(|left| left.names == ["It"]), "{what}: {:?}", read.left);
        }
    }

    #[test]
    fn an_item_of_a_plan_online_comes_as_the_item_it_was_linked_to() {
        let plan = |name: &str, kind: u64| field(1, &[number(1, kind), field(5, name.as_bytes())].concat());
        let linked = |item: &[u8]| field(2, item);
        let planned = |name: &str, holds: &[Vec<u8>]| holding(name, 6, &holds.concat());
        let twice = planned("Deep", &[linked(&planned("Deeper", &[]))]);
        let (items, read) = items_of(&[
            planned("", &[plan("Opening song", 1), linked(&song("", "Libraries/Main/Tide.pro"))]),
            planned("Welcome", &[plan("Welcome", 3)]),
            planned("", &[plan("Offering", 0)]),
            twice,
        ]);
        let expected = [
            carried("Main/Tide.pro", "Opening song"),
            CarriedItem::Heading("Welcome".into()),
            CarriedItem::Other("Offering".into()),
            CarriedItem::Other("Deep".into()),
        ];
        assert_eq!(items, expected);
        assert_eq!(left(&read), [(LeftKind::Notes, 4), (LeftKind::Unknown, 1)]);
    }

    #[test]
    fn what_has_no_place_here_is_counted_and_a_field_the_reader_doesnt_know_too() {
        let new = || field(99, b"from a later version");
        let in_list = |holds: Vec<u8>| file(1, &[[playlist("It", &[]), holds].concat()]);
        let in_item = |item: Vec<u8>| file(1, &[playlist("It", &[item])]);
        for (what, bytes, counted) in [
            ("the file", [file(1, &[]), new()].concat(), LeftKind::Unknown),
            ("a list", in_list(new()), LeftKind::Unknown),
            ("the items of a list", file(1, &[list("It", 1, &field(13, &new()))]), LeftKind::Unknown),
            ("an item", in_item([heading("It"), new()].concat()), LeftKind::Unknown),
            ("a heading", in_item(holding("It", 3, &new())), LeftKind::Unknown),
            ("a song", in_item(holding("It", 4, &new())), LeftKind::Unknown),
            ("a list that follows a folder", in_list(field(14, &field(1, b"x"))), LeftKind::Unknown),
            ("another place for lists", in_list(field(9, &playlist("Other", &[]))), LeftKind::Unknown),
            (
                "the program's own list",
                [file(1, &[]), field(5, &playlist("", &[heading("Cam")]))].concat(),
                LeftKind::Unknown,
            ),
            ("a list's plan", in_list(field(15, &field(4, b"Plan"))), LeftKind::Notes),
            ("a list's key", in_list(field(7, &number(1, 5))), LeftKind::Shortcuts),
            ("a list that starts by itself", in_list(field(16, &number(1, 1))), LeftKind::Actions),
            ("a list run by the clock", in_list(number(11, 2)), LeftKind::Movement),
            ("an item switched off", in_item([heading("It"), number(9, 1)].concat()), LeftKind::Notes),
            ("an item's mark", in_item([heading("It"), field(7, &uuid("tag"))].concat()), LeftKind::Notes),
            ("a heading's colour", in_item(holding("It", 3, &field(1, &float(1, 0.9)))), LeftKind::Looks),
            ("a song's key", in_item(holding("It", 4, &field(4, &number(1, 3)))), LeftKind::Chords),
            ("a song as announcements", in_item(holding("It", 4, &number(3, 1))), LeftKind::Playback),
            ("an order with no name", in_item(holding("It", 4, &field(2, &uuid("order")))), LeftKind::Unknown),
        ] {
            let read = read_pro_playlists(&bytes).unwrap();
            assert_eq!(left(&read), [(counted, 1)], "{what}");
        }
    }

    #[test]
    fn a_song_is_the_one_at_its_place_and_two_of_one_name_are_said_not_guessed() {
        let (_, mut read) = items_of(&[
            song("Tide", "Libraries/Main/Tide.pro"),
            song("Tide in Youth", "Libraries/youth/TIDE.pro"),
            song("Some Tide", "Tide.pro"),
            song("Lantern", "Lantern.pro"),
            song("Moved", "Libraries/Main/Lantern.pro"),
            song("Accents", "Libraries/Main/E\u{301}t\u{e9}.pro"),
            song("Gone", "Libraries/Main/Gone.pro"),
        ]);
        let songs = ["Main/Tide.pro", "Youth/Tide.pro", "Old/Lantern.pro", "Main/\u{c9}t\u{e9}.pro"].map(known);
        let matched = match_pro_songs(&mut read.playlists, &songs);
        assert_eq!(matched.found, 4);
        assert_eq!(matched.by_name, ["Lantern"]);
        assert_eq!(
            read.playlists.iter().flat_map(|list| &list.by_name).collect::<Vec<_>>(),
            ["Lantern"],
            "each on its list"
        );
        assert_eq!(matched.several, ["Some Tide"]);
        assert_eq!(matched.missing, ["Moved", "Gone"], "one of that name in another library may be another song");
        let expected = [
            carried("Main/Tide.pro", "Tide"),
            carried("Youth/Tide.pro", "Tide in Youth"),
            carried("Tide.pro", "Some Tide"),
            carried("Old/Lantern.pro", "Lantern"),
            carried("Main/Lantern.pro", "Moved"),
            carried("Main/\u{c9}t\u{e9}.pro", "Accents"),
            carried("Main/Gone.pro", "Gone"),
        ];
        assert_eq!(read.playlists[0].items, expected);
    }

    #[test]
    fn a_song_named_at_another_place_is_said_to_be_found_by_name_only() {
        let elsewhere = holding("Tide", 4, &field(1, &url("file:///Users/anna/Desktop/Tide.pro", 0, "")));
        let (_, read) = items_of(&[elsewhere, song("In its place", "Libraries/Main/Tide.pro")]);
        // In a library, or beside them.
        for place in ["Main/Tide.pro", "Tide.pro"] {
            let mut playlists = read.playlists.clone();
            let matched = match_pro_songs(&mut playlists, &[known(place)]);
            assert_eq!(matched.by_name, ["Tide"], "{place}");
            assert_eq!(playlists[0].items[0], carried(place, "Tide"));
        }
        let matched = match_pro_songs(&mut read.playlists.clone(), &["Main/Tide.pro", "Tide.pro"].map(known));
        assert_eq!((matched.found, matched.several), (1, vec!["Tide".to_owned()]));
    }

    #[test]
    fn a_kept_place_that_holds_a_song_hands_it_over() {
        let held = |name: &str| holding(name, 8, &field(1, &song("Tide", "Libraries/Main/Tide.pro")));
        let (items, read) = items_of(&[held(""), held("Closing song"), holding("Closing", 8, &[])]);
        let expected = [
            carried("Main/Tide.pro", "Tide"),
            carried("Main/Tide.pro", "Closing song"),
            CarriedItem::Other("Closing".into()),
        ];
        assert_eq!(items, expected);
        assert!(read.left.is_empty(), "{:?}", read.left);
    }

    #[test]
    fn playlists_in_the_newer_form_are_said_to_be_newer_not_damaged() {
        let node = field(7, &[field(1, &uuid("node")), field(2, b"Sunday")].concat());
        let without = [number(2, 1), node.clone()].concat();
        let empty = [file(1, &[]), node.clone()].concat();
        assert_eq!(read_pro_playlists(&without), Err(Reason::NewerPlaylists));
        assert_eq!(read_pro_playlists(&empty), Err(Reason::NewerPlaylists));
        // With playlists in the form this reader knows, those come, and the other is counted.
        let both = read_pro_playlists(&[file(1, &[playlist("Sunday", &[])]), node].concat()).unwrap();
        assert_eq!(both.playlists.len(), 1);
        assert_eq!(left(&both), [(LeftKind::Unknown, 1)]);
    }

    #[test]
    fn a_known_field_with_another_sort_of_value_is_counted() {
        let in_item = |item: Vec<u8>| file(1, &[playlist("It", &[item])]);
        for (what, bytes) in [
            ("the items of a list", file(1, &[list("It", 1, &number(13, 5))])),
            ("the lists in a folder", file(1, &[list("It", 1, &number(12, 5))])),
            ("an item", file(1, &[list("It", 1, &field(13, &number(1, 5)))])),
            ("a list", [number(2, 1), field(3, &field(12, &number(1, 5)))].concat()),
            ("a list's kind", file(1, &[[field(2, b"It"), field(3, b"1")].concat()])),
            ("an item's name", in_item([number(2, 5), field(3, &[])].concat())),
            ("a song's address", in_item(holding("It", 4, &number(1, 5)))),
            ("a song's place", in_item(holding("It", 4, &field(1, &number(4, 5))))),
            ("a heading's colour", in_item(holding("It", 3, &number(1, 5)))),
            ("what a kept place holds", in_item(holding("It", 8, &number(1, 5)))),
        ] {
            assert_eq!(left(&read_pro_playlists(&bytes).unwrap()), [(LeftKind::Unknown, 1)], "{what}");
        }
    }

    #[test]
    fn names_have_no_marks_that_turn_the_writing_and_nothing_invisible() {
        let (items, read) = items_of(&[
            heading("\u{202e}Wor\u{200b}ship\u{2069}\u{feff}"),
            heading("One\u{2028}two\u{a0} three\t"),
            song_in_order("Tide", "Libraries/Main/Tide.pro", "Sho\u{200b}rt"),
            heading(&"\u{200c}".repeat(MOST_NAME)),
        ]);
        assert_eq!(items[3], CarriedItem::Heading(String::new()));
        assert_eq!(items[..2], [CarriedItem::Heading("Worship".into()), CarriedItem::Heading("One two three".into())]);
        assert!(read.left.is_empty(), "{:?}", read.left);
        // The song's order by the same name, written with the same sign, is still the one.
        let songs = [ProSongKnown { orders: vec!["Sho\u{200b}rt".into()], ..known("Main/Tide.pro") }];
        assert!(match_pro_songs(&mut read.playlists.clone(), &songs).orders.is_empty());
    }

    #[test]
    fn two_places_alike_but_for_their_letters_are_told_apart_only_when_written_the_same() {
        let songs = ["Main/Tide.pro", "Main/tide.pro"].map(known);
        let (_, mut read) =
            items_of(&[song("Low", "Libraries/Main/tide.pro"), song("Either", "Libraries/main/TIDE.pro")]);
        let matched = match_pro_songs(&mut read.playlists, &songs);
        assert_eq!((matched.found, matched.several), (1, vec!["Either".to_owned()]));
        assert_eq!(read.playlists[0].items[0], carried("Main/tide.pro", "Low"));
    }

    #[test]
    fn an_order_asked_for_stays_only_when_its_song_has_it_and_it_isnt_the_usual_one() {
        let orders = ["Whole", "Short", "Twice", "Twice"].map(str::to_owned).to_vec();
        let songs = [ProSongKnown { orders, own: Some(0), ..known("Main/Tide.pro") }];
        let asks = |order: &str| song_in_order(order, "Libraries/Main/Tide.pro", order);
        let (_, mut read) = items_of(&["Whole", "Short", "Twice", "None such"].map(asks));
        let matched = match_pro_songs(&mut read.playlists, &songs);
        assert_eq!(matched.found, 4);
        assert_eq!(matched.orders, ["Twice", "None such"]);
        let asked: Vec<Option<&str>> = read.playlists[0]
            .items
            .iter()
            .map(|item| match item {
                CarriedItem::Song { arrangement, .. } => arrangement.as_deref(),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(asked, [None, Some("Short"), None, None]);
    }

    #[test]
    fn a_damaged_file_and_a_file_of_something_else_are_refused_and_nothing_panics() {
        for (what, bytes) in [
            ("nothing", Vec::new()),
            ("text", b"plain text, not playlists".to_vec()),
            ("a zip", b"PK\x03\x04 and the rest".to_vec()),
            ("a song document", document()),
            ("a length past the end", vec![0x1A, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F]),
            ("a length no computer has", [vec![0x1A], vec![0xFF; 9], vec![0x01]].concat()),
            ("a list's length past its end", [number(2, 1), field(3, &[0x62, 0x7F, 0x0A])].concat()),
            ("an item's length past its end", file(1, &[playlist("It", &[vec![0x12, 0x20, b'x']])])),
        ] {
            assert_eq!(read_pro_playlists(&bytes), Err(Reason::DocumentDamaged), "{what}");
        }
        let clip = item("file:///Dawn.mp4", VIDEO, &video_playing(true));
        let songs = [song_in_order("Tide", "Libraries/Main/Tide.pro", "Short"), showing("Dawn", &clip), heading("End")];
        let whole = file(1, &[folder("2026", &[playlist("May", &songs)])]);
        assert!(read_pro_playlists(&whole).is_ok());
        for at in 0..whole.len() {
            assert!(read_pro_playlists(&whole[..at]).is_err(), "cut short at {at}");
            for change in [0x5A, 0x80, 0xFF, 0x01] {
                let mut changed = whole.clone();
                changed[at] ^= change;
                let _ = read_pro_playlists(&changed);
            }
        }
    }

    #[test]
    fn very_deep_folders_and_links_are_cut_and_counted() {
        let mut deep = playlist("Deepest", &[]);
        for at in 0..2_000 {
            deep = folder(&at.to_string(), &[deep]);
        }
        let read = read_pro_playlists(&file(1, &[playlist("First", &[]), deep, playlist("Last", &[])])).unwrap();
        let names: Vec<&str> = read.playlists.iter().map(|list| list.name.as_str()).collect();
        assert_eq!(names, ["First", "Last"]);
        assert_eq!(left(&read), [(LeftKind::Cut, 1)]);
        // A playlist in as many folders as may be still comes.
        let mut deep = playlist("Deepest", &[]);
        for at in 0..MOST_FOLDERS_DEEP {
            deep = folder(&at.to_string(), &[deep]);
        }
        let read = read_pro_playlists(&file(1, &[deep])).unwrap();
        assert_eq!(read.playlists[0].folders.len(), MOST_FOLDERS_DEEP);
        assert!(read.left.is_empty(), "{:?}", read.left);
        // An item linked to an item linked to an item.
        let mut linked = heading("Deepest");
        for _ in 0..2_000 {
            linked = holding("Plan", 6, &field(2, &linked));
        }
        assert_eq!(items_of(&[linked]).0, [CarriedItem::Other("Plan".into())]);
    }

    #[test]
    fn past_the_most_items_playlists_and_letters_the_rest_is_counted() {
        let (items, read) = items_of(&vec![Vec::new(); MOST_CARRIED_ITEMS + 3]);
        assert_eq!(items.len(), MOST_CARRIED_ITEMS);
        assert_eq!(left(&read), [(LeftKind::Cut, 3), (LeftKind::Unknown, MOST_CARRIED_ITEMS)]);

        let read = read_pro_playlists(&file(1, &vec![Vec::new(); MOST_CARRIED_PLAYLISTS + 3])).unwrap();
        assert_eq!(read.playlists.len(), MOST_CARRIED_PLAYLISTS);
        assert_eq!(left(&read), [(LeftKind::Cut, 3)]);

        let full = playlist("Full", &vec![Vec::new(); MOST_CARRIED_ITEMS]);
        let read = read_pro_playlists(&file(1, &vec![full; MOST_ITEMS / MOST_CARRIED_ITEMS + 1])).unwrap();
        assert_eq!(read.playlists.iter().map(|list| list.items.len()).sum::<usize>(), MOST_ITEMS);
        assert_eq!(left(&read)[0], (LeftKind::Cut, MOST_CARRIED_ITEMS));

        let (items, read) = items_of(&[heading(&"\u{436}".repeat(MOST_NAME + 1)), heading("Two\nlines")]);
        let cut = CarriedItem::Heading("\u{436}".repeat(MOST_NAME));
        assert_eq!(items, [cut, CarriedItem::Heading("Two lines".into())]);
        assert_eq!(left(&read), [(LeftKind::Cut, 1)]);
    }

    #[test]
    fn a_small_file_cant_be_made_to_fill_the_memory() {
        // Every playlist has its own copy of the names of the sixteen folders it is in.
        let name = "a".repeat(MOST_NAME);
        let mut deep = folder(&name, &vec![Vec::new(); 3_000]);
        for _ in 1..MOST_FOLDERS_DEEP {
            deep = folder(&name, &[deep]);
        }
        let bytes = file(1, &[deep]);
        assert!(bytes.len() < 100_000);
        assert_eq!(read_pro_playlists(&bytes), Err(Reason::PlaylistsTooLarge));
        assert_eq!(read_pro_playlists(&vec![0; LARGEST_PRO_FILE + 1]), Err(Reason::PlaylistsTooLarge));
    }
}
