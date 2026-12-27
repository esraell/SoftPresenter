//! Songs from the `.pro` documents ProPresenter 7 saves, so a church's library can move to
//! SoftPresenter in one go. Only ever read, never written.
//!
//! The documents are Protocol Buffers. The field numbers used here come from the unofficial,
//! MIT-licensed definitions published by greyshirtguy (github.com/greyshirtguy/ProPresenter7-Proto,
//! see docs/licences/), whose author says he reverse-engineered them as a user of the program.
//! We use only their numbers and names. Only what a song needs is read: its name, its groups and
//! their slides' words, slide labels, notes and which slides are switched off, its
//! arrangements, and its copyright details; the picture or video each slide shows behind it
//! (where the document says its file is); and the pictures, videos and web pages in boxes on its
//! slides, with each box's place. Everything else the document holds is named and counted
//! ([`ProLeftOut`]), so an import can say what didn't come across.
//!
//! A slide's text boxes are told apart by what they hold, since their names are whatever a
//! church typed: the box set in the largest type across the song is the main words, the next
//! the translation, and a line such as "Psalm 133:3" the reference (the one in the main words'
//! script, when there are two). Any further box with words keeps them in a box of its own, at its
//! place and in its size of type, and its slide is named to be checked. Empty boxes are left out.
//!
//! A slide shows its first picture or video behind it. A further picture is a box over the whole
//! slide, under the rest, and the slide is named to be checked too; a further video is counted.
//!
//! A picture or video is marked as one either on the action that shows it or on its media item
//! (documents differ). A box filled with a picture keeps its place and size, scaled from the
//! document's slide to SoftPresenter's. A document lists a slide's boxes front first: seen in
//! documents whose countdown timer, and whose small picture, come before the picture filling the
//! slide behind them.

use std::collections::{HashMap, HashSet};

use crate::{
    Arrangement, Copyright, Group, ImageFit, Object, ObjectKind, Presentation, Reason, Rgba, Role, SLIDE_HEIGHT,
    SLIDE_WIDTH, Slide, SlideRect, TextStyle, Uuid, group_color, rtf::rtf_largest_font, rtf_to_text,
};

mod left_out;
mod playlists;

use left_out::Part;
pub use left_out::{ProKind, ProLeftOut};
pub use playlists::{ProListsOf, ProPlaylists, ProSongKnown, ProSongsMatched, match_pro_songs, read_pro_playlists};

/// The largest document read. A song is far smaller; anything bigger is refused unread.
pub const LARGEST_PRO_FILE: usize = 64 * 1024 * 1024;

/// The most text boxes read from one slide, and the most of pictures, videos and web pages; and
/// the most boxes made from one document, those besides the words among them. Any more are
/// counted and left out. A presentation has a few.
const MOST_BOXES_ON_A_SLIDE: usize = 100;
const MOST_BOXES: usize = 5_000;
/// The most text, in bytes, in the boxes made from one document besides its slides' words. A
/// slide is made each time a group names it, and its boxes with it.
const MOST_TEXT_IN_BOXES: usize = 4 * 1024 * 1024;
/// The most slides made from one document; any more are counted and left out. A slide is made
/// each time a group names one, so a small document could otherwise name its slides hundreds of
/// thousands of times. A song has tens, a long presentation a few hundred.
pub const MOST_PRO_SLIDES: usize = 2_000;
/// The most slides a document may have, and the most groups and arrangements: one of more is
/// refused. No song comes near it.
const MOST_READ: usize = 20_000;
/// The most slides all its groups name together, and the most groups all its arrangements do.
/// Each name can be two bytes in the document, and takes ten times that and more once read.
const MOST_NAMES: usize = 100_000;
/// The most text, in bytes, in the slides made from one document: each slide made has its own
/// copy of its words, notes and names, however often one slide is named. Over it, the document
/// is refused before any slide is made, as a small one could otherwise fill the memory.
const MOST_TEXT: usize = 64 * 1024 * 1024;

/// One field of a Protocol Buffers message: its number and its value.
enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
    /// A fixed-width number of eight bytes (a double, here), as its bits.
    Fixed64(u64),
    /// One of four bytes, as its bits.
    Fixed32(u32),
}

/// The fields of one message, in order. A damaged message ends the reading with an error.
struct Fields<'a> {
    bytes: &'a [u8],
    at: usize,
}

const DAMAGED: Reason = Reason::DocumentDamaged;

impl<'a> Fields<'a> {
    fn of(bytes: &'a [u8]) -> Fields<'a> {
        Fields { bytes, at: 0 }
    }

    fn varint(&mut self) -> Result<u64, Reason> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = *self.bytes.get(self.at).ok_or(DAMAGED)?;
            self.at += 1;
            value |= u64::from(byte & 0x7F) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(DAMAGED)
    }

    /// The next `N` bytes, for a fixed-width number.
    fn fixed<const N: usize>(&mut self) -> Result<[u8; N], Reason> {
        let end = self.at.checked_add(N).filter(|&end| end <= self.bytes.len()).ok_or(DAMAGED)?;
        let mut out = [0u8; N];
        out.copy_from_slice(&self.bytes[self.at..end]);
        self.at = end;
        Ok(out)
    }
}

impl<'a> Iterator for Fields<'a> {
    type Item = Result<(u64, Value<'a>), Reason>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.at >= self.bytes.len() {
            return None;
        }
        let read = (|| {
            let key = self.varint()?;
            let value = match key & 7 {
                0 => Value::Number(self.varint()?),
                1 => Value::Fixed64(u64::from_le_bytes(self.fixed()?)),
                5 => Value::Fixed32(u32::from_le_bytes(self.fixed()?)),
                2 => {
                    let length = usize::try_from(self.varint()?).map_err(|_| DAMAGED)?;
                    let end = self.at.checked_add(length).filter(|&end| end <= self.bytes.len()).ok_or(DAMAGED)?;
                    let bytes = &self.bytes[self.at..end];
                    self.at = end;
                    Value::Bytes(bytes)
                }
                _ => return Err(DAMAGED),
            };
            Ok((key >> 3, value))
        })();
        if read.is_err() {
            // Stop after the first damage rather than reading on from a wrong place.
            self.at = self.bytes.len();
        }
        Some(read)
    }
}

/// The message or text in a field, or empty for a number.
fn bytes_of<'a>(value: &Value<'a>) -> &'a [u8] {
    match value {
        Value::Bytes(bytes) => bytes,
        _ => &[],
    }
}

fn text_of(value: &Value) -> String {
    String::from_utf8_lossy(bytes_of(value)).into_owned()
}

fn number_of(value: &Value) -> u64 {
    match value {
        Value::Number(n) => *n,
        _ => 0,
    }
}

/// A double, or `None` for anything else, or a double that isn't a finite number.
fn double_of(value: &Value) -> Option<f64> {
    match value {
        Value::Fixed64(bits) => Some(f64::from_bits(*bits)),
        Value::Fixed32(bits) => Some(f64::from(f32::from_bits(*bits))),
        _ => None,
    }
    .filter(|n| n.is_finite())
}

/// The text of the first field with this number in a message (a UUID message's string, say).
fn first_text(message: &[u8], field: u64) -> Result<String, Reason> {
    for read in Fields::of(message) {
        let (number, value) = read?;
        if number == field {
            return Ok(text_of(&value));
        }
    }
    Ok(String::new())
}

/// A text box on a slide, as read.
struct TextBox {
    text: String,
    /// The largest type in it, in half points.
    largest: Option<u32>,
    /// Its place on the document's slide (`None` when the document gives none).
    bounds: Option<[f64; 4]>,
    /// It shows something else in place of its own words: a timer's time, a clock.
    linked: bool,
}

impl TextBox {
    fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
    }
}

/// A slide as read: its text boxes' words, label, notes, whether it is switched on, the
/// picture or video it shows behind it, its boxes of pictures, videos and web pages, and what
/// it shows that doesn't come across.
#[derive(Default)]
struct Cue {
    /// Its text boxes, front first, as the document lists them.
    words: Vec<TextBox>,
    label: Option<String>,
    notes: Option<String>,
    /// `None` when the document doesn't say.
    enabled: Option<bool>,
    media: Option<ProMedia>,
    /// The pictures it shows besides, in the order the document gives them.
    more_pictures: Vec<ProMedia>,
    /// Its boxes, front first, as the document lists them, each with its place on the
    /// document's slide (`None` when the document gives none).
    boxes: Vec<(ProShows, Option<[f64; 4]>)>,
    /// The size of the document's slide, when it says.
    size: Option<[f64; 2]>,
    left_out: ProLeftOut,
}

impl Cue {
    /// How much text, in bytes, a slide made from it has a copy of.
    fn text_bytes(&self) -> usize {
        let names = |media: &ProMedia| media.names.iter().map(String::len).sum::<usize>();
        let words: usize = self.words.iter().map(|words| words.text.len()).sum();
        let said: usize = [&self.label, &self.notes].into_iter().flatten().map(String::len).sum();
        let boxes = self.boxes.iter().map(|(shows, _)| match shows {
            ProShows::Media(media) => names(media),
            ProShows::Web(address) => address.len(),
        });
        let behind = self.media.iter().chain(&self.more_pictures).map(names);
        words + said + behind.sum::<usize>() + boxes.sum::<usize>()
    }
}

/// A picture or video a slide of a `.pro` document shows, as the document names its file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProMedia {
    /// The ways the document names the file, each possibly empty: its address (a `file://`
    /// address on the computer it was made on, or a bare file name in a bundle), its path from
    /// a known folder there ([`ProMedia::folder`]), and a path relative to the document.
    pub names: Vec<String>,
    /// The known folder `names[1]` is a path from.
    pub folder: ProFolder,
    pub video: bool,
    /// A video set to play again from the start when it ends.
    pub looping: bool,
    /// How the document fits it into its place.
    pub fit: ImageFit,
}

/// The known folder on the computer a document was made on that it gives a file's path from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ProFolder {
    /// It doesn't say, or says one SoftPresenter doesn't look in.
    #[default]
    Unknown,
    /// The disk the computer starts from.
    Disk,
    Home,
    Documents,
    Downloads,
    Music,
    Pictures,
    Videos,
    Desktop,
    /// The folder the program kept its libraries and media in: its libraries are folders in a
    /// folder in it.
    Program,
    /// The document's own folder.
    Document,
}

impl ProFolder {
    /// The folder a document's number for it names (the definitions' "root").
    fn of(number: u64) -> ProFolder {
        match number {
            1 => ProFolder::Disk,
            2 => ProFolder::Home,
            3 => ProFolder::Documents,
            4 => ProFolder::Downloads,
            5 => ProFolder::Music,
            6 => ProFolder::Pictures,
            7 => ProFolder::Videos,
            10 => ProFolder::Program,
            11 => ProFolder::Desktop,
            12 => ProFolder::Document,
            _ => ProFolder::Unknown,
        }
    }
}

/// What a box on a slide shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProShows {
    /// A picture or video.
    Media(ProMedia),
    /// A web page, at an `https` address.
    Web(String),
}

/// A box on a slide showing a picture, a video or a web page, at its place.
#[derive(Clone, Debug, PartialEq)]
pub struct ProBox {
    /// Its place, in SoftPresenter's slide units: the document's place for it, scaled from the
    /// document's slide to SoftPresenter's.
    pub frame: SlideRect,
    pub shows: ProShows,
}

/// Why a slide needs a look before it is used: what on it came in as well as could be guessed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProCheck {
    /// Its text boxes besides the words, the translation and the reference, each a box at its
    /// place. One that stands on several slides counts on the first.
    pub text_boxes: usize,
    /// Its pictures besides the one behind it, each a box over the whole slide.
    pub pictures: usize,
}

/// A song read from a `.pro` document, with the picture or video each of its slides shows
/// behind it (by the slide's id), its slides' boxes of pictures, videos and web pages, and what
/// doesn't come across.
#[derive(Debug)]
pub struct ProDocument {
    pub song: Presentation,
    pub media: Vec<(Uuid, ProMedia)>,
    /// Each slide's boxes, by the slide's id, from the back to the front. They aren't on the
    /// song's slides: whoever brings in their files puts them there.
    pub boxes: Vec<(Uuid, ProBox)>,
    /// What it holds that doesn't come across.
    pub left_out: ProLeftOut,
    /// The slides that need a look before they are used, by the slide's id, and why. Whoever
    /// brings the song in marks them, in the person's language.
    pub to_check: Vec<(Uuid, ProCheck)>,
    /// The name the document carries inside it (or its CCLI title), empty when it has none.
    /// Songs used to be named by it; see [`read_pro_file`] for why the file's name comes first.
    pub own_name: String,
    /// How much its song holds, in bytes: the text of its slides, each slide's own copy counted,
    /// and its slides, boxes and arrangements themselves. What many documents read together are
    /// held to.
    pub holds: usize,
}

/// Reads a song from a `.pro` document. `file_title` is the title its file's name gives (its
/// name without the ending; empty when there is none). The song is named by its file when that
/// name has a letter or digit in it. In the libraries seen, the files' names were the ones kept
/// right (hymn numbers and all), while the name kept inside a document was often its first line
/// as first typed (comma and all), a name garbled long ago, or another song's. The document's
/// own name is used when the file gives none. A document with pictures or videos but no words is refused, as its
/// slides would come across empty.
pub fn read_pro_file(bytes: &[u8], file_title: &str) -> Result<Presentation, Reason> {
    let document = read_pro_document(bytes, file_title)?;
    let has_words = |slide: &Slide| slide.objects.iter().any(|o| o.as_text().is_some_and(|t| !t.trim().is_empty()));
    if !document.song.groups.iter().flat_map(|g| &g.slides).any(has_words) {
        return Err(Reason::OnlyPictures);
    }
    Ok(document.song)
}

/// Reads a song from a `.pro` document with the pictures, videos and web pages its slides show,
/// named as [`read_pro_file`] names it. A document with no slides is refused, and so is one
/// whose slides show nothing that comes across: no words, pictures, videos or web pages. The
/// slides of a document with no words have no text boxes.
pub fn read_pro_document(bytes: &[u8], file_title: &str) -> Result<ProDocument, Reason> {
    if bytes.len() > LARGEST_PRO_FILE {
        return Err(Reason::DocumentTooLarge);
    }
    read(bytes, file_title)
}

fn read(bytes: &[u8], file_title: &str) -> Result<ProDocument, Reason> {
    let mut name = String::new();
    let mut selected = String::new();
    let mut arrangements: Vec<(String, String, Vec<String>)> = Vec::new();
    let mut groups: Vec<GroupRead> = Vec::new();
    let mut cues: HashMap<String, Cue> = HashMap::new();
    let mut cue_order: Vec<String> = Vec::new();
    let mut copyright = Copyright::default();
    let mut ccli_title = String::new();
    let (mut groups_named, mut slides_named) = (0, 0);
    // What the document holds that isn't read, besides what its slides do.
    let mut passed = ProLeftOut::default();
    passed.note(Part::Document, bytes);
    for read in Fields::of(bytes) {
        let (number, value) = read?;
        match number {
            3 => name = text_of(&value),
            10 => selected = first_text(bytes_of(&value), 1)?,
            11 => {
                let (mut id, mut arrangement_name, mut ids) = (String::new(), String::new(), Vec::new());
                for read in Fields::of(bytes_of(&value)) {
                    match read? {
                        (1, value) => id = first_text(bytes_of(&value), 1)?,
                        (2, value) => arrangement_name = text_of(&value),
                        (3, value) => {
                            ids.push(first_text(bytes_of(&value), 1)?);
                            groups_named += 1;
                            if groups_named > MOST_NAMES {
                                return Err(Reason::DocumentTooLarge);
                            }
                        }
                        _ => {}
                    }
                }
                passed.note(Part::Arrangement, bytes_of(&value));
                arrangements.push((id, arrangement_name, ids));
            }
            12 => {
                let mut group = GroupRead::default();
                for read in Fields::of(bytes_of(&value)) {
                    match read? {
                        (1, itself) => {
                            for read in Fields::of(bytes_of(&itself)) {
                                match read? {
                                    (1, value) => group.id = first_text(bytes_of(&value), 1)?,
                                    (2, value) => group.name = text_of(&value),
                                    (3, value) => group.color = color_of(bytes_of(&value)),
                                    _ => {}
                                }
                            }
                            passed.note(Part::Group, bytes_of(&itself));
                        }
                        (2, value) => {
                            group.cues.push(first_text(bytes_of(&value), 1)?);
                            slides_named += 1;
                            if slides_named > MOST_NAMES {
                                return Err(Reason::DocumentTooLarge);
                            }
                        }
                        _ => {}
                    }
                }
                passed.note(Part::SlidesInGroup, bytes_of(&value));
                groups.push(group);
            }
            13 => {
                let (id, cue) = read_cue(bytes_of(&value))?;
                cue_order.push(id.clone());
                // Two slides of one id: the last is the one its groups show.
                if cues.insert(id, cue).is_some() {
                    passed.add(ProKind::Unknown, 1);
                }
            }
            14 => {
                for read in Fields::of(bytes_of(&value)) {
                    match read? {
                        (1, value) => copyright.author = text_of(&value),
                        (2, value) if copyright.artist.is_empty() => copyright.artist = text_of(&value),
                        (3, value) => ccli_title = text_of(&value),
                        (4, value) => copyright.publisher = text_of(&value),
                        (5, value) if number_of(&value) > 0 => copyright.year = number_of(&value).to_string(),
                        (6, value) if number_of(&value) > 0 => copyright.ccli_song = number_of(&value).to_string(),
                        _ => {}
                    }
                }
                passed.note(Part::Copyright, bytes_of(&value));
            }
            _ => {}
        }
        if arrangements.len().max(groups.len()).max(cue_order.len()) > MOST_READ {
            return Err(Reason::DocumentTooLarge);
        }
    }
    // The slides to be made, as they are below: those the groups name, then those in no group.
    let placed: HashSet<&String> = groups.iter().flat_map(|group| &group.cues).collect();
    let named = groups.iter().flat_map(|group| &group.cues);
    let loose = cue_order.iter().filter(|id| !placed.contains(id));
    let mut text = 0;
    for cue in named.chain(loose).filter_map(|id| cues.get(id)).take(MOST_PRO_SLIDES) {
        text += cue.text_bytes();
        if text > MOST_TEXT {
            return Err(Reason::DocumentTooLarge);
        }
    }
    // Whether slides are switched on is written only for the ones that are, in some documents,
    // and not at all in others; with no slide saying, every slide is on.
    let says = cues.values().any(|cue| cue.enabled.is_some());
    let mut song_groups = Vec::new();
    let mut group_ids: HashMap<String, Uuid> = HashMap::new();
    let ranking = rank_positions(cues.values());
    let main_cyrillic = main_script(cues.values(), &ranking);
    // A document with no words anywhere is a presentation of what else its slides show: its
    // slides have no empty text box.
    let any_words = cues.values().any(|cue| cue.words.iter().any(|words| !words.is_empty()));
    let mut media = Vec::new();
    let mut boxes = Vec::new();
    let mut left_out = ProLeftOut::default();
    let mut to_check = Vec::new();
    // The boxes made so far, and the text in those that hold words.
    let (mut made_boxes, mut made_text) = (0, 0);
    // Each further text with its place: one that stands on slide after slide (a hymn's number)
    // is checked once, on the first.
    let mut stood: HashSet<(String, [u32; 4])> = HashSet::new();
    let mut make_slide = |cue: &Cue| {
        let mut left = cue.left_out;
        let (objects, further) = if any_words {
            slide_objects(&cue.words, &ranking, main_cyrillic, &mut left)
        } else {
            (Vec::new(), Vec::new())
        };
        let mut slide = Slide::new(objects);
        let mut check = ProCheck::default();
        slide.label = cue.label.clone();
        slide.notes = cue.notes.clone();
        slide.enabled = !says || cue.enabled.unwrap_or(false);
        if let Some(shown) = &cue.media {
            media.push((slide.id, shown.clone()));
        }
        for picture in &cue.more_pictures {
            if made_boxes == MOST_BOXES {
                left.add(ProKind::BoxesCut, 1);
                continue;
            }
            made_boxes += 1;
            check.pictures += 1;
            boxes.push((slide.id, ProBox { frame: crate::WHOLE_SLIDE, shows: ProShows::Media(picture.clone()) }));
        }
        let size = cue.size.unwrap_or([f64::from(SLIDE_WIDTH), f64::from(SLIDE_HEIGHT)]);
        for (shows, bounds) in cue.boxes.iter().rev() {
            let Some(frame) = frame_of(*bounds, size) else {
                left.add(ProKind::HiddenBoxes, 1);
                continue;
            };
            if made_boxes == MOST_BOXES {
                left.add(ProKind::BoxesCut, 1);
                continue;
            }
            made_boxes += 1;
            boxes.push((slide.id, ProBox { frame, shows: shows.clone() }));
        }
        // The document lists its boxes front first: the slide has them from the back.
        for words in further.into_iter().rev() {
            let Some(frame) = frame_of(words.bounds, size) else {
                left.add(ProKind::HiddenBoxes, 1);
                continue;
            };
            if made_boxes == MOST_BOXES || made_text + words.text.len() > MOST_TEXT_IN_BOXES {
                left.add(ProKind::BoxesCut, 1);
                continue;
            }
            made_boxes += 1;
            made_text += words.text.len();
            let place = [frame.x, frame.y, frame.w, frame.h].map(f32::to_bits);
            if stood.insert((words.text.trim().to_owned(), place)) {
                check.text_boxes += 1;
            }
            slide.objects.push(words_at(words, frame, size));
        }
        if check != ProCheck::default() {
            to_check.push((slide.id, check));
        }
        left_out.add_all(left.once());
        slide
    };
    let mut made = 0;
    for GroupRead { id, name, color, cues: cue_ids } in &groups {
        let room = MOST_PRO_SLIDES - made;
        let there = cue_ids.iter().filter_map(|cue| cues.get(cue)).count();
        let slides: Vec<Slide> =
            cue_ids.iter().filter_map(|cue| cues.get(cue)).take(room).map(&mut make_slide).collect();
        made += slides.len();
        passed.add(ProKind::SlidesCut, there - slides.len());
        // Slides it names that the document doesn't have.
        passed.add(ProKind::Unknown, cue_ids.len() - there);
        if slides.is_empty() {
            continue;
        }
        // The colour the church gave the group, or the one its name has here.
        let color = color.filter(|color| !looks_red(*color)).unwrap_or_else(|| group_color(name));
        let group = Group { id: Uuid::new_v4(), name: name.clone(), color, slides };
        group_ids.insert(id.clone(), group.id);
        song_groups.push(group);
    }
    // Slides in no group, if a document has any, come last.
    let loose: Vec<&Cue> = cue_order.iter().filter(|id| !placed.contains(id)).filter_map(|id| cues.get(id)).collect();
    let room = loose.len().min(MOST_PRO_SLIDES - made);
    passed.add(ProKind::SlidesCut, loose.len() - room);
    let loose: Vec<Slide> = loose.into_iter().take(room).map(&mut make_slide).collect();
    if !loose.is_empty() {
        song_groups.push(Group { id: Uuid::new_v4(), name: String::new(), color: group_color(""), slides: loose });
    }
    let mut song_arrangements = Vec::new();
    let mut chosen = None;
    for (id, arrangement_name, ids) in &arrangements {
        let order: Vec<Uuid> = ids.iter().filter_map(|id| group_ids.get(id).copied()).collect();
        if order.is_empty() {
            continue;
        }
        let arrangement =
            Arrangement { id: Uuid::new_v4(), name: arrangement_name.clone(), groups: order, auto: false };
        if !selected.is_empty() && *id == selected {
            chosen = Some(arrangement.id);
        }
        song_arrangements.push(arrangement);
    }
    if song_groups.is_empty() {
        return Err(Reason::NoSlides);
    }
    let has_words = |slide: &Slide| slide.objects.iter().any(|o| o.as_text().is_some_and(|t| !t.trim().is_empty()));
    if media.is_empty() && boxes.is_empty() && !song_groups.iter().flat_map(|g| &g.slides).any(has_words) {
        // Said to show only those only when it does; a slide with a sound alone has nothing on it.
        let shows = [ProKind::Cameras, ProKind::Timers, ProKind::WebPages];
        let nothing = shows.iter().all(|kind| left_out.count(*kind) == 0);
        return Err(if nothing { Reason::NoWordsOrPictures } else { Reason::OnlyLeftOut });
    }
    left_out.add_all(passed);
    let own_name = [name.trim(), ccli_title.trim()].into_iter().find(|t| !t.is_empty()).unwrap_or_default().to_owned();
    let file_title = file_title.trim();
    let title =
        if file_title.chars().any(char::is_alphanumeric) || own_name.is_empty() { file_title } else { &own_name };
    let title = if title.is_empty() { "Untitled" } else { title };
    let song = Presentation {
        id: Uuid::new_v4(),
        title: title.to_owned(),
        groups: song_groups,
        copyright,
        theme: None,
        arrangements: song_arrangements,
        arrangement: chosen,
        loops: false,
        transition: None,
        catalog: None,
    };
    let lists = song.slides().map(|(_, slide)| size_of::<Slide>() + slide.objects.len() * size_of::<Object>());
    let orders = song.arrangements.iter().map(|order| order.groups.len() * size_of::<Uuid>());
    let holds = text + lists.sum::<usize>() + orders.sum::<usize>();
    Ok(ProDocument { song, media, boxes, left_out, to_check, own_name, holds })
}

/// A group of a document, as read.
#[derive(Default)]
struct GroupRead {
    id: String,
    name: String,
    /// The colour the document gives it, when it does.
    color: Option<Rgba>,
    /// Its slides, by their ids.
    cues: Vec<String>,
}

/// A group's colour, from its red, green and blue, each from 0 to 1. `None` when it is wholly
/// see-through, as one that was never set is, or can't be read.
fn color_of(message: &[u8]) -> Option<Rgba> {
    let mut parts = [0.0; 4];
    for read in Fields::of(message) {
        let (number, value) = read.ok()?;
        if (1..=4).contains(&number) {
            parts[number as usize - 1] = double_of(&value).unwrap_or(0.0).clamp(0.0, 1.0);
        }
    }
    let [red, green, blue] = [parts[0], parts[1], parts[2]].map(|part| (part * 255.0).round() as u8);
    (parts[3] > 0.0).then(|| Rgba::rgb(red, green, blue))
}

/// Whether a colour is red to the eye, pinkish and orange reds too. In the app red means "on
/// screen now" and nothing else, so no group has it.
fn looks_red(color: Rgba) -> bool {
    let [red, green, blue] = [color.r, color.g, color.b].map(f32::from);
    let (most, least) = (red.max(green).max(blue), red.min(green).min(blue));
    // Too grey to have a colour.
    if most - least < most * 0.4 || most == 0.0 {
        return false;
    }
    // Where it is on the wheel of colours, in degrees from pure red.
    let turn = (green - blue) / (most - least) * 60.0;
    red == most && (-30.0..=20.0).contains(&turn)
}

/// A text box besides a slide's words, at `frame`: its words in its own size of type, scaled as
/// its place is. It has no role, so no theme moves it or leaves it off the screen; the rest of
/// its look is our theme's.
fn words_at(words: &TextBox, frame: SlideRect, size: [f64; 2]) -> Object {
    let scale = f64::from(SLIDE_HEIGHT) / size[1];
    let own = words.largest.map(|half_points| (f64::from(half_points) / 2.0 * scale).clamp(1.0, 1000.0) as f32);
    Object {
        name: "Text".to_owned(),
        role: None,
        frame: Some(frame),
        kind: ObjectKind::Text {
            text: words.text.trim().to_owned(),
            style: TextStyle { size: own, ..TextStyle::default() },
            spans: Vec::new(),
            paragraphs: Vec::new(),
        },
        ..Object::text(Role::primary(), "")
    }
}

/// A box's place on SoftPresenter's slide, from its place on the document's slide of `size`:
/// the whole slide when the document gives none; `None` for a box with no width or height,
/// which shows nothing. Edges within half a unit of the slide's are put on them (documents
/// write 1919.9999…), and no place is further off the slide than ten slides.
pub(crate) fn frame_of(bounds: Option<[f64; 4]>, size: [f64; 2]) -> Option<SlideRect> {
    let Some([x, y, w, h]) = bounds else { return Some(crate::WHOLE_SLIDE) };
    if !(w > 0.0 && h > 0.0) {
        return None;
    }
    let [width, height] = size;
    let (across, down) = (f64::from(SLIDE_WIDTH) / width, f64::from(SLIDE_HEIGHT) / height);
    let near = |value: f64, edge: f64| if (value - edge).abs() < 0.5 { edge } else { value };
    let (far_x, far_y) = (f64::from(SLIDE_WIDTH) * 10.0, f64::from(SLIDE_HEIGHT) * 10.0);
    let left = near(x * across, 0.0).clamp(-far_x, far_x);
    let top = near(y * down, 0.0).clamp(-far_y, far_y);
    let right = near((x + w) * across, f64::from(SLIDE_WIDTH)).clamp(-far_x, far_x);
    let bottom = near((y + h) * down, f64::from(SLIDE_HEIGHT)).clamp(-far_y, far_y);
    let (w, h) = ((right - left) as f32, (bottom - top) as f32);
    (w > 0.0 && h > 0.0).then_some(SlideRect { x: left as f32, y: top as f32, w, h })
}

/// The positions of a song's text boxes, main words first. Each position is ranked by the size
/// of type it holds most often in the song: that is the size it was set in, where one slide can
/// mislead (long words shrunk to fit, a title slide in big type). Equal sizes keep their order.
/// Ranking once for the whole song keeps the main words in one language from slide to slide.
fn rank_positions<'a>(cues: impl Iterator<Item = &'a Cue>) -> Vec<usize> {
    let mut sizes: Vec<HashMap<u32, usize>> = Vec::new();
    for cue in cues {
        for (at, words) in cue.words.iter().enumerate() {
            if words.is_empty() || is_reference(&words.text) {
                continue;
            }
            if sizes.len() <= at {
                sizes.resize_with(at + 1, HashMap::new);
            }
            *sizes[at].entry(words.largest.unwrap_or(0)).or_default() += 1;
        }
    }
    // The size each position holds most often; of two as often, the larger.
    let usual: Vec<Option<u32>> = sizes
        .iter()
        .map(|counts| counts.iter().max_by_key(|&(size, count)| (*count, *size)).map(|(size, _)| *size))
        .collect();
    let mut order: Vec<usize> = (0..usual.len()).filter(|&at| usual[at].is_some()).collect();
    order.sort_by_key(|&at| (std::cmp::Reverse(usual[at]), at));
    order
}

/// Whether a song's main words are in Cyrillic letters: what the main box holds on most of the
/// slides that have words in two scripts. `None` when no slide has both.
fn main_script<'a>(cues: impl Iterator<Item = &'a Cue>, ranking: &[usize]) -> Option<bool> {
    let (mut cyrillic, mut other) = (0, 0);
    for cue in cues {
        let words = ranked_words(&cue.words, ranking);
        let scripts: Vec<bool> = words.iter().map(|(_, text)| is_cyrillic(text)).collect();
        if scripts.contains(&true) && scripts.contains(&false) {
            if scripts[0] { cyrillic += 1 } else { other += 1 }
        }
    }
    (cyrillic + other > 0).then_some(cyrillic >= other)
}

/// A slide's word boxes (filled, not references), by their place, in the song's ranking.
fn ranked_words<'a>(boxes: &'a [TextBox], ranking: &[usize]) -> Vec<(usize, &'a str)> {
    let rank = |at: usize| ranking.iter().position(|&place| place == at).unwrap_or(usize::MAX);
    let mut words: Vec<(usize, &str)> = boxes
        .iter()
        .enumerate()
        .filter(|(_, words)| !words.is_empty() && !is_reference(&words.text))
        .map(|(at, words)| (at, words.text.as_str()))
        .collect();
    words.sort_by_key(|&(at, _)| (rank(at), at));
    words
}

/// A slide's text objects from its boxes' words, in the song's ranking of positions: the first
/// filled position as the main words, the next as the translation, and a reference line as the
/// reference (the one in the main words' script, when there are two). On a slide whose boxes
/// hold the two languages the other way round from the rest of the song (`main_cyrillic`), the
/// words in the song's main language are still the main words. With them, the filled boxes that
/// are none of these, in the document's order; not one that shows something else in place of its
/// words, which would come in saying what it said on the day it was saved. A second reference,
/// and a box saying the same as one used (a copy for its shadow), are counted in `left`.
fn slide_objects<'a>(
    boxes: &'a [TextBox],
    ranking: &[usize],
    main_cyrillic: Option<bool>,
    left: &mut ProLeftOut,
) -> (Vec<Object>, Vec<&'a TextBox>) {
    let references: Vec<(usize, &str)> = boxes
        .iter()
        .enumerate()
        .filter(|(_, words)| !words.is_empty() && is_reference(&words.text))
        .map(|(at, words)| (at, words.text.as_str()))
        .collect();
    let mut words = ranked_words(boxes, ranking);
    if let Some(main) = main_cyrillic
        && words.first().is_some_and(|(_, text)| is_cyrillic(text) != main)
        && let Some(at) = words.iter().position(|(_, text)| is_cyrillic(text) == main)
    {
        let found = words.remove(at);
        words.insert(0, found);
    }
    // A slide with only a reference on it shows that as its words.
    let (words, references) = if words.is_empty() { (references, Vec::new()) } else { (words, references) };
    let mut objects = vec![Object::text(Role::primary(), words.first().map_or("", |(_, t)| t).to_owned())];
    let mut used: Vec<usize> = words.iter().take(2).map(|(at, _)| *at).collect();
    if let Some((_, translation)) = words.get(1) {
        objects.push(Object::text(Role::translation(), (*translation).to_owned()));
    }
    let main_cyrillic = words.first().is_some_and(|(_, t)| is_cyrillic(t));
    let reference = references.iter().find(|(_, t)| is_cyrillic(t) == main_cyrillic).or(references.first());
    if let Some((at, reference)) = reference {
        used.push(*at);
        objects.push(Object::text(Role::reference(), reference.trim().to_owned()));
    }
    let mut further = Vec::new();
    for (at, words) in boxes.iter().enumerate() {
        if words.is_empty() || words.linked || used.contains(&at) {
            continue;
        }
        if reference.is_some() && is_reference(&words.text) {
            left.add(ProKind::MoreReferences, 1);
        } else if used.iter().any(|&at| boxes[at].text.trim() == words.text.trim()) {
            left.add(ProKind::RepeatedWords, 1);
        } else {
            further.push(words);
        }
    }
    (objects, further)
}

/// True for words in Cyrillic letters.
fn is_cyrillic(text: &str) -> bool {
    text.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c))
}

/// True for a line saying where a passage is from: a book, then chapter and verse ("Psalm
/// 133:3", "1 John 4:7-8", "Псалтирь 132:3").
fn is_reference(text: &str) -> bool {
    let text = text.trim();
    if text.contains('\n') || text.chars().count() > 40 {
        return false;
    }
    let Some((book, place)) = text.rsplit_once(' ') else { return false };
    let place_fits = place.starts_with(|c: char| c.is_ascii_digit())
        && place.contains(':')
        && place.chars().all(|c| c.is_ascii_digit() || ":,.-–".contains(c));
    let book = book.trim();
    let book = match book.split_once(' ') {
        Some((number, rest)) if number.len() == 1 && number.chars().all(|c| c.is_ascii_digit()) => rest,
        _ => book,
    };
    let letters = book.chars().filter(|c| c.is_alphabetic()).count();
    place_fits && letters >= 2 && book.chars().all(|c| c.is_alphabetic() || " .'’".contains(c))
}

/// One slide (a cue) and its id.
fn read_cue(message: &[u8]) -> Result<(String, Cue), Reason> {
    let mut id = String::new();
    let mut cue = Cue::default();
    for read in Fields::of(message) {
        match read? {
            (1, value) => id = first_text(bytes_of(&value), 1)?,
            (12, value) => cue.enabled = Some(number_of(&value) != 0),
            (10, action) => read_action(bytes_of(&action), &mut cue)?,
            _ => {}
        }
    }
    cue.left_out.note(Part::Slide, message);
    Ok((id, cue))
}

/// The parts of a cue's action that make a slide: the slide's words and notes, and its label,
/// or the picture or video it shows. Only a slide's own label is kept: a picture's or a video's
/// action is labelled with its file name. What else the action does is counted.
fn read_action(message: &[u8], cue: &mut Cue) -> Result<(), Reason> {
    let mut label = String::new();
    let mut is_slide = false;
    cue.left_out.note(Part::Action, message);
    for read in Fields::of(message) {
        match read? {
            (3, value) => {
                label = first_text(bytes_of(&value), 2)?;
                cue.left_out.note(Part::ActionLabel, bytes_of(&value));
            }
            // The slide, then the slide shown to the audience.
            (23, slide) => {
                is_slide = true;
                for read in Fields::of(bytes_of(&slide)) {
                    if let (2, presentation_slide) = read? {
                        read_presentation_slide(bytes_of(&presentation_slide), cue)?;
                    }
                }
                cue.left_out.note(Part::SlideAction, bytes_of(&slide));
            }
            (20, media) => show_media(bytes_of(&media), cue),
            _ => {}
        }
    }
    if is_slide && !label.trim().is_empty() {
        cue.label = Some(label.trim().to_owned());
    }
    Ok(())
}

/// What a media action shows behind its slide: the slide's first picture or video; a further
/// picture, kept besides it; or something counted, as it doesn't come across. One that can't be
/// read shows nothing: the words still come.
fn show_media(message: &[u8], cue: &mut Cue) {
    let Ok(item) = read_media(message) else {
        cue.left_out.add(ProKind::Unknown, 1);
        return;
    };
    cue.left_out.add_all(item.left_out);
    if let Some(kind) = item.not_shown(ProKind::WebMedia) {
        cue.left_out.add(kind, 1);
        return;
    }
    if item.in_front {
        cue.left_out.add(ProKind::InFront, 1);
    }
    let Some(media) = item.shown() else { return };
    // The same picture or video again shows nothing more.
    if cue.media.iter().chain(&cue.more_pictures).any(|shown| shown.names == media.names) {
        return;
    }
    if cue.media.is_none() {
        cue.media = Some(media);
    } else if media.video {
        cue.left_out.add(ProKind::MoreVideos, 1);
    } else if cue.more_pictures.len() < MOST_BOXES_ON_A_SLIDE {
        cue.more_pictures.push(media);
    } else {
        cue.left_out.add(ProKind::BoxesCut, 1);
    }
}

/// What a media item is, as it says itself or as the action showing it says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Picture,
    /// A video, and whether it plays again from the start when it ends.
    Video {
        looping: bool,
    },
    Sound,
    /// A live input: a camera, most likely.
    Camera,
    /// A web page.
    Web,
}

/// A media item as read: its kind, where its file is, how it fits its place, and a web page's
/// address.
#[derive(Default)]
struct Item {
    kind: Option<Kind>,
    names: Vec<String>,
    folder: ProFolder,
    fit: ImageFit,
    web: String,
    /// The action showing it plays it in front of the slide.
    in_front: bool,
    /// What it holds that doesn't come across.
    left_out: ProLeftOut,
}

impl Item {
    /// The kind it is counted as when it is no picture or video with a file, `web` for a web
    /// page; `None` for one that is shown.
    fn not_shown(&self, web: ProKind) -> Option<ProKind> {
        match self.kind {
            Some(Kind::Camera) => Some(ProKind::Cameras),
            Some(Kind::Sound) => Some(ProKind::Sounds),
            Some(Kind::Web) => Some(web),
            Some(Kind::Picture | Kind::Video { .. }) => {
                self.names.iter().all(|name| name.trim().is_empty()).then_some(ProKind::NoFile)
            }
            None => Some(ProKind::Unknown),
        }
    }

    /// The picture or video it is, when it is one and the document says where its file is.
    fn shown(self) -> Option<ProMedia> {
        let (video, looping) = match self.kind? {
            Kind::Picture => (false, false),
            Kind::Video { looping } => (true, looping),
            _ => return None,
        };
        self.names.iter().any(|name| !name.trim().is_empty()).then_some(ProMedia {
            names: self.names,
            folder: self.folder,
            video,
            looping,
            fit: self.fit,
        })
    }
}

/// A media action's item: what it is (the action's own word for it, when it has one, else the
/// item's), where its file is, and whether a video plays again when it ends. An action marks
/// itself as a sound or a live input (8, 9) only for an item that doesn't say what it is: some
/// documents have an empty 8 on their pictures.
fn read_media(message: &[u8]) -> Result<Item, Reason> {
    let (mut item, mut kind, mut else_kind, mut in_front) = (Item::default(), None, None, false);
    let mut left_out = ProLeftOut::default();
    left_out.note(Part::MediaAction, message);
    for read in Fields::of(message) {
        match read? {
            (5, element) => item = media_item(bytes_of(&element))?,
            (6, _) => kind = Some(Kind::Picture),
            (7, video) => {
                let mut looping = false;
                for read in Fields::of(bytes_of(&video)) {
                    if let (1, behaviour) = read? {
                        looping = number_of(&behaviour) == 1;
                    }
                }
                left_out.note(Part::VideoAction, bytes_of(&video));
                kind = Some(Kind::Video { looping });
            }
            (8, _) => else_kind = Some(Kind::Sound),
            (9, _) => else_kind = Some(Kind::Camera),
            (10, layer) => in_front = number_of(&layer) == 1,
            _ => {}
        }
    }
    item.kind = kind.or(item.kind).or(else_kind);
    item.in_front = in_front;
    item.left_out.add_all(left_out);
    Ok(item)
}

/// A media item: what it says it is (a picture, a video and whether it plays again when it
/// ends, a sound, a live input, a web page and its address), the names its file goes by, and how
/// it fits its place.
fn media_item(message: &[u8]) -> Result<Item, Reason> {
    let mut item = Item::default();
    for read in Fields::of(message) {
        match read? {
            (2, url) => (item.names, item.folder) = url_names(bytes_of(&url))?,
            (4, _) => item.kind = Some(Kind::Sound),
            (5, picture) => {
                item.kind = Some(Kind::Picture);
                item.fit = fit_in(bytes_of(&picture))?;
                item.left_out.note(Part::Picture, bytes_of(&picture));
                item.left_out.note(Part::Drawing, first_bytes(bytes_of(&picture), 1)?);
            }
            (6, video) => {
                let mut looping = false;
                for read in Fields::of(bytes_of(&video)) {
                    match read? {
                        (1, drawing) => {
                            item.fit = fit_of(bytes_of(&drawing))?;
                            item.left_out.note(Part::Drawing, bytes_of(&drawing));
                        }
                        // How it plays: again from the start when it ends, or not.
                        (3, transport) => {
                            for read in Fields::of(bytes_of(&transport)) {
                                if let (12, behaviour) = read? {
                                    looping = number_of(&behaviour) == 1;
                                }
                            }
                            item.left_out.note(Part::Transport, bytes_of(&transport));
                        }
                        _ => {}
                    }
                }
                item.left_out.note(Part::Video, bytes_of(&video));
                item.kind = Some(Kind::Video { looping });
            }
            (7, _) => item.kind = Some(Kind::Camera),
            (8, web) => {
                item.kind = Some(Kind::Web);
                for read in Fields::of(bytes_of(&web)) {
                    if let (2, url) = read? {
                        item.web = first_text(bytes_of(&url), 1)?;
                    }
                }
            }
            _ => {}
        }
    }
    item.left_out.note(Part::Media, message);
    Ok(item)
}

/// How a picture fits its place, from its properties (whose drawing says).
fn fit_in(properties: &[u8]) -> Result<ImageFit, Reason> {
    for read in Fields::of(properties) {
        if let (1, drawing) = read? {
            return fit_of(bytes_of(&drawing));
        }
    }
    Ok(ImageFit::Fit)
}

/// How a picture or video is fitted into its place, as its drawing says: whole (the default),
/// filling it, or stretched to it.
fn fit_of(drawing: &[u8]) -> Result<ImageFit, Reason> {
    for read in Fields::of(drawing) {
        if let (1, scaling) = read? {
            return Ok(match number_of(&scaling) {
                1 => ImageFit::Fill,
                2 => ImageFit::Stretch,
                _ => ImageFit::Fit,
            });
        }
    }
    Ok(ImageFit::Fit)
}

/// The names an address gives its file: the address itself, its path from a known folder,
/// and a path relative to the document, in that order (any may be empty); and which known
/// folder that is.
fn url_names(message: &[u8]) -> Result<(Vec<String>, ProFolder), Reason> {
    let (mut address, mut local, mut relative) = (String::new(), String::new(), String::new());
    let mut folder = ProFolder::Unknown;
    for read in Fields::of(message) {
        match read? {
            (1, value) => address = text_of(&value),
            (2, value) => relative = text_of(&value),
            (4, value) => {
                for read in Fields::of(bytes_of(&value)) {
                    match read? {
                        (1, root) => folder = ProFolder::of(number_of(&root)),
                        (2, path) => local = text_of(&path),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    Ok((vec![address, local, relative], folder))
}

fn read_presentation_slide(message: &[u8], cue: &mut Cue) -> Result<(), Reason> {
    for read in Fields::of(message) {
        match read? {
            (1, base) => {
                for read in Fields::of(bytes_of(&base)) {
                    match read? {
                        (1, element) => read_element(bytes_of(&element), cue)?,
                        (6, size) => cue.size = slide_size(bytes_of(&size)).ok().flatten(),
                        _ => {}
                    }
                }
                cue.left_out.note(Part::Base, bytes_of(&base));
            }
            (2, notes) => {
                let text = rtf_to_text(first_bytes(bytes_of(&notes), 1)?);
                if !text.trim().is_empty() {
                    cue.notes = Some(text);
                }
                cue.left_out.note(Part::Notes, bytes_of(&notes));
            }
            _ => {}
        }
    }
    cue.left_out.note(Part::ShownSlide, message);
    Ok(())
}

/// One element on a slide, unless it is hidden: its words, and its largest type, when it is a
/// text box; the picture, video or web page it is filled with, as a box at its place; and what
/// it shows that doesn't come across, counted. Only its words can make the document be refused
/// as damaged: a fill, a place or a link that can't be read is counted (a fill showing nothing,
/// a place being the whole slide).
fn read_element(message: &[u8], cue: &mut Cue) -> Result<(), Reason> {
    let (mut graphics, mut timer, mut linked) = (None, false, false);
    for read in Fields::of(message) {
        match read? {
            (1, value) if graphics.is_none() => graphics = Some(bytes_of(&value)),
            // What the box shows instead of its own words: a timer's time, a clock, and others.
            (6, link) => {
                for (what, _) in Fields::of(bytes_of(&link)).flatten() {
                    if what == 3 { timer = true } else { linked = true }
                }
            }
            _ => {}
        }
    }
    let Some(graphics) = graphics else { return Ok(()) };
    let (mut hidden, mut text, mut rtf, mut bounds, mut fill) = (false, None, None, None, None);
    for read in Fields::of(graphics) {
        match read? {
            (3, rect) => bounds = rect_of(bytes_of(&rect)).ok(),
            (9, value) => fill = Some(bytes_of(&value)),
            (16, value) => hidden = number_of(&value) != 0,
            (13, value) => {
                text = Some(bytes_of(&value));
                rtf = Some(first_bytes(bytes_of(&value), 5)?);
            }
            _ => {}
        }
    }
    let words = rtf.map(rtf_to_text);
    let filled = words.as_ref().is_some_and(|words| !words.trim().is_empty());
    let fill = match fill.map(read_fill) {
        Some(Ok(fill)) => fill,
        Some(Err(_)) => {
            cue.left_out.add(ProKind::Unknown, 1);
            Fill::default()
        }
        None => Fill::default(),
    };
    if hidden {
        if filled || fill.item.is_some() {
            cue.left_out.add(ProKind::HiddenBoxes, 1);
        }
        return Ok(());
    }
    cue.left_out.note(Part::Element, message);
    cue.left_out.note(Part::Graphics, graphics);
    if let Some(text) = text.filter(|_| filled) {
        cue.left_out.note(Part::Text, text);
        if left_out::has_chords(text) {
            cue.left_out.add(ProKind::Chords, 1);
        }
    }
    if let Some(text) = words {
        // The words are looked for in the first ones: each is looked at beside every other, for
        // every slide made.
        if cue.words.len() < MOST_BOXES_ON_A_SLIDE {
            let largest = rtf.and_then(rtf_largest_font);
            cue.words.push(TextBox { text, largest, bounds, linked: timer || linked });
        } else if filled {
            cue.left_out.add(ProKind::BoxesCut, 1);
        }
    }
    if timer {
        cue.left_out.add(ProKind::Timers, 1);
    }
    if linked {
        cue.left_out.add(ProKind::LinkedBoxes, 1);
    }
    if fill.plain {
        cue.left_out.add(if filled { ProKind::BoxLooks } else { ProKind::Shapes }, 1);
    }
    let Some(item) = fill.item else { return Ok(()) };
    cue.left_out.add_all(item.left_out);
    let shows = if item.kind == Some(Kind::Web) && is_https(&item.web) {
        ProShows::Web(item.web.trim().to_owned())
    } else if let Some(kind) = item.not_shown(ProKind::WebPages) {
        cue.left_out.add(kind, 1);
        return Ok(());
    } else {
        match item.shown() {
            Some(media) => ProShows::Media(media),
            None => return Ok(()),
        }
    };
    if cue.boxes.len() < MOST_BOXES_ON_A_SLIDE {
        cue.boxes.push((shows, bounds));
    } else {
        cue.left_out.add(ProKind::BoxesCut, 1);
    }
    Ok(())
}

/// What an element is filled with, when its fill is switched on.
#[derive(Default)]
struct Fill {
    /// The media item it shows.
    item: Option<Item>,
    /// A colour, or an effect on what is behind it.
    plain: bool,
}

fn read_fill(fill: &[u8]) -> Result<Fill, Reason> {
    let (mut on, mut read_as) = (false, Fill::default());
    for read in Fields::of(fill) {
        match read? {
            (4, value) => on = number_of(&value) != 0,
            (3, media) => read_as.item = Some(media_item(bytes_of(&media))?),
            _ => read_as.plain = true,
        }
    }
    Ok(if on { read_as } else { Fill::default() })
}

/// True for an `https` address with somewhere to go: the only web pages SoftPresenter opens
/// from another computer's file.
fn is_https(address: &str) -> bool {
    let address = address.trim();
    address.get(..8).is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"))
        && address.len() > 8
        && !address.chars().any(char::is_control)
}

/// A place on a slide: its left, top, width and height (each 0 when the document leaves it
/// out, as it does a 0).
fn rect_of(message: &[u8]) -> Result<[f64; 4], Reason> {
    let mut rect = [0.0; 4];
    for read in Fields::of(message) {
        match read? {
            (1, origin) => [rect[0], rect[1]] = pair_of(bytes_of(&origin))?,
            (2, size) => [rect[2], rect[3]] = pair_of(bytes_of(&size))?,
            _ => {}
        }
    }
    Ok(rect)
}

/// A slide's size, when it is one a slide can be: from 1 to 100,000 units each way.
fn slide_size(message: &[u8]) -> Result<Option<[f64; 2]>, Reason> {
    let size = pair_of(message)?;
    Ok(size.iter().all(|side| (1.0..=100_000.0).contains(side)).then_some(size))
}

/// The two doubles of a point or a size (fields 1 and 2), each 0 when left out or not a number.
fn pair_of(message: &[u8]) -> Result<[f64; 2], Reason> {
    let mut pair = [0.0; 2];
    for read in Fields::of(message) {
        match read? {
            (1, value) => pair[0] = double_of(&value).unwrap_or(0.0),
            (2, value) => pair[1] = double_of(&value).unwrap_or(0.0),
            _ => {}
        }
    }
    Ok(pair)
}

/// The bytes of the first field with this number in a message.
fn first_bytes(message: &[u8], field: u64) -> Result<&[u8], Reason> {
    for read in Fields::of(message) {
        let (number, value) = read?;
        if number == field {
            return Ok(bytes_of(&value));
        }
    }
    Ok(&[])
}

/// `.pro` documents written for tests, with text written for them: only the fields the reader
/// reads, laid out as the reader expects. Not part of the app.
#[cfg(any(test, feature = "test-documents"))]
#[doc(hidden)]
pub mod example {
    /// Writes Protocol Buffers messages, for documents made up in the tests.
    pub fn varint(mut n: u64, out: &mut Vec<u8>) {
        loop {
            let byte = (n & 0x7F) as u8;
            n >>= 7;
            if n == 0 {
                out.push(byte);
                return;
            }
            out.push(byte | 0x80);
        }
    }

    pub fn field(number: u64, bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        varint(number << 3 | 2, &mut out);
        varint(bytes.len() as u64, &mut out);
        out.extend_from_slice(bytes);
        out
    }

    pub fn number(number: u64, value: u64) -> Vec<u8> {
        let mut out = Vec::new();
        varint(number << 3, &mut out);
        varint(value, &mut out);
        out
    }

    pub fn uuid(id: &str) -> Vec<u8> {
        field(1, id.as_bytes())
    }

    pub fn text_box(rtf: &str) -> Vec<u8> {
        let graphics = [field(2, b"Box"), field(13, &field(5, rtf.as_bytes()))].concat();
        field(1, &field(1, &graphics))
    }

    pub fn cue(id: &str, boxes: &[&str], label: &str, enabled: bool) -> Vec<u8> {
        let base: Vec<u8> = boxes.iter().flat_map(|b| text_box(b)).collect();
        let presentation_slide = [field(1, &base), field(2, &field(1, br"{\rtf1 Wait for the band}"))].concat();
        let action =
            [field(3, &field(2, label.as_bytes())), number(9, 11), field(23, &field(2, &presentation_slide))].concat();
        [field(1, &uuid(id)), field(10, &action), if enabled { number(12, 1) } else { Vec::new() }].concat()
    }

    pub fn group(id: &str, name: &str, cues: &[&str]) -> Vec<u8> {
        let mut out = field(1, &[field(1, &uuid(id)), field(2, name.as_bytes())].concat());
        for cue in cues {
            out.extend(field(2, &uuid(cue)));
        }
        out
    }

    /// A song made up for this test: two groups, one two-language slide, one switched off,
    /// an arrangement chosen, and its details.
    pub fn document() -> Vec<u8> {
        let arrangement = [
            field(1, &uuid("arr")),
            field(2, b"Short"),
            field(3, &uuid("g2")),
            field(3, &uuid("g1")),
            field(3, &uuid("g2")),
        ]
        .concat();
        let ccli = [field(1, b"Anna Writer"), field(4, b"Harbour Music"), number(5, 2021), number(6, 1234567)].concat();
        [
            field(1, b"application info, passed over"),
            field(3, b"Lantern Song"),
            field(10, &uuid("arr")),
            field(11, &arrangement),
            field(12, &group("g1", "Verse 1", &["c1", "c2"])),
            field(12, &group("g2", "Chorus", &["c3"])),
            field(
                13,
                &cue(
                    "c1",
                    &[
                        r"{\rtf1\ansi A light along the shore\par A road we walked}",
                        r"{\rtf1\ansi\uc1 \u1057?\u1074?\u1077?\u1090?}",
                    ],
                    "",
                    true,
                ),
            ),
            field(13, &cue("c2", &[r"{\rtf1 Home again}"], "Quiet", false)),
            field(13, &cue("c3", &[r"{\rtf1 Shine on}"], "", true)),
            field(14, &ccli),
        ]
        .concat()
    }

    /// A media action showing a picture, or a video (looping or not), at an address (and a
    /// path from a known folder, when not empty), labelled with the file's name as documents
    /// label them.
    pub fn media_action(address: &str, local: &str, video: Option<bool>) -> Vec<u8> {
        let mut url = field(1, address.as_bytes());
        if !local.is_empty() {
            url.extend(field(4, &[number(1, 12), field(2, local.as_bytes())].concat()));
        }
        let element = [field(1, &uuid("media")), field(2, &url)].concat();
        let kind = match video {
            None => field(6, &[]),
            Some(looping) => field(7, &number(1, u64::from(looping))),
        };
        let name = address.rsplit('/').next().unwrap_or(address);
        let media = [field(5, &element), kind].concat();
        [field(3, &field(2, name.as_bytes())), number(9, 2), field(20, &media)].concat()
    }

    /// A slide with words and, after its slide action, the extra actions given.
    pub fn cue_showing(id: &str, words: &str, actions: &[Vec<u8>]) -> Vec<u8> {
        let mut out = cue(id, &[words], "", true);
        for action in actions {
            out.extend(field(10, action));
        }
        out
    }

    /// "Harbour Lights", made up for tests: one verse whose slides each show one of the
    /// pictures or videos given (an address, a path from a known folder, and `None` for a
    /// picture or whether a video loops), then a slide showing nothing.
    pub fn song_showing(media: &[(&str, &str, Option<bool>)]) -> Vec<u8> {
        titled_song_showing("Harbour Lights", media)
    }

    /// The same, under another title.
    pub fn titled_song_showing(title: &str, media: &[(&str, &str, Option<bool>)]) -> Vec<u8> {
        let ids: Vec<String> = (0..=media.len()).map(|n| format!("s{n}")).collect();
        let names: Vec<&str> = ids.iter().map(String::as_str).collect();
        let mut out = [field(3, title.as_bytes()), field(12, &group("g", "Verse 1", &names))].concat();
        for (at, (address, local, video)) in media.iter().enumerate() {
            let words = format!(r"{{\rtf1 Lamp number {at}}}");
            out.extend(field(13, &cue_showing(&ids[at], &words, &[media_action(address, local, *video)])));
        }
        out.extend(field(13, &cue_showing(&ids[media.len()], r"{\rtf1 The harbour sleeps}", &[])));
        out
    }

    /// A double (eight bytes).
    pub fn double(number: u64, value: f64) -> Vec<u8> {
        let mut out = Vec::new();
        varint(number << 3 | 1, &mut out);
        out.extend_from_slice(&value.to_le_bytes());
        out
    }

    /// A number of four bytes, as documents write a colour's parts.
    pub fn float(number: u64, value: f32) -> Vec<u8> {
        let mut out = Vec::new();
        varint(number << 3 | 5, &mut out);
        out.extend_from_slice(&value.to_le_bytes());
        out
    }

    /// The item marks itself as a picture.
    pub const PICTURE: u64 = 5;
    /// As a video.
    pub const VIDEO: u64 = 6;
    /// As a sound.
    pub const SOUND: u64 = 4;
    /// As a live input (a camera), which has no file.
    pub const CAMERA: u64 = 7;
    /// As a web page.
    pub const WEB_PAGE: u64 = 8;

    /// A media item at an address (none when empty), marking itself as `kind` with these
    /// properties of its kind.
    pub fn item(address: &str, kind: u64, properties: &[u8]) -> Vec<u8> {
        let mut item = field(1, &uuid("media"));
        if !address.is_empty() {
            item.extend(field(2, &field(1, address.as_bytes())));
        }
        item.extend(field(kind, properties));
        item
    }

    /// A video's properties: whether it plays again from the start when it ends.
    pub fn video_playing(looping: bool) -> Vec<u8> {
        field(3, &number(12, u64::from(looping)))
    }

    /// A picture's properties: fitted into its place stretched to it.
    pub fn picture_stretched() -> Vec<u8> {
        field(1, &number(1, 2))
    }

    /// A web page's properties: its address.
    pub fn web_page_at(address: &str) -> Vec<u8> {
        field(2, &field(1, address.as_bytes()))
    }

    /// A media action showing this item, which says what it is: the action marks it as nothing
    /// but an empty field 8, as some documents have it.
    pub fn typed_media_action(item: &[u8]) -> Vec<u8> {
        let media = [field(5, item), field(8, &[])].concat();
        [field(3, &field(2, b"Picture.jpg")), number(9, 2), field(20, &media)].concat()
    }

    /// An element filled with a media item, at a place (left, top, width and height on the
    /// document's slide; none, for no place given), with the empty text every element has.
    pub fn filled_element(item: &[u8], place: Option<[f64; 4]>) -> Vec<u8> {
        let mut graphics = field(2, b"Picture");
        if let Some([x, y, w, h]) = place {
            let origin = [double(1, x), double(2, y)].concat();
            let size = [double(1, w), double(2, h)].concat();
            graphics.extend(field(3, &[field(1, &origin), field(2, &size)].concat()));
        }
        graphics.extend(field(9, &[number(4, 1), field(3, item)].concat()));
        graphics.extend(field(13, &field(5, br"{\rtf1 }")));
        field(1, &graphics)
    }

    /// An element showing a timer's time, with no words of its own.
    pub fn timer_element() -> Vec<u8> {
        let graphics = [field(2, b"Time left"), field(13, &field(5, br"{\rtf1 }"))].concat();
        [field(1, &graphics), field(6, &field(3, &field(2, b"Time left")))].concat()
    }

    /// An empty text box, as an element.
    pub fn empty_element() -> Vec<u8> {
        field(1, &[field(2, b"Box"), field(13, &field(5, br"{\rtf1 }"))].concat())
    }

    /// A text box with its words at a place, as an element.
    pub fn text_element(rtf: &str, [x, y, w, h]: [f64; 4]) -> Vec<u8> {
        let place =
            [field(1, &[double(1, x), double(2, y)].concat()), field(2, &[double(1, w), double(2, h)].concat())];
        field(1, &[field(3, &place.concat()), field(13, &field(5, rtf.as_bytes()))].concat())
    }

    /// An action holding this message in the field that says what it does.
    pub fn action(does: u64, what: &[u8]) -> Vec<u8> {
        [field(1, &uuid("does")), number(6, 1), field(does, what)].concat()
    }

    /// A slide of these elements, front first, on a slide of this size, then these actions.
    pub fn slide_of(id: &str, elements: &[Vec<u8>], size: [f64; 2], actions: &[Vec<u8>]) -> Vec<u8> {
        let mut base: Vec<u8> = elements.iter().flat_map(|element| field(1, element)).collect();
        base.extend(field(6, &[double(1, size[0]), double(2, size[1])].concat()));
        let slide = [number(9, 11), field(23, &field(2, &field(1, &base)))].concat();
        let mut out = [field(1, &uuid(id)), field(10, &slide), number(12, 1)].concat();
        for action in actions {
            out.extend(field(10, action));
        }
        out
    }

    /// A presentation of these slides, in one group, titled.
    pub fn presentation_of(title: &str, slides: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let ids: Vec<&str> = slides.iter().map(|(id, _)| *id).collect();
        let mut out = [field(3, title.as_bytes()), field(12, &group("g", "", &ids))].concat();
        for (_, slide) in slides {
            out.extend(field(13, slide));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::example::*;
    use super::*;

    #[test]
    fn a_song_comes_with_its_groups_words_translation_labels_and_details() {
        let song = read_pro_file(&document(), "").unwrap();
        assert_eq!(song.title, "Lantern Song", "a file with no name: the document's own");
        let names: Vec<&str> = song.groups.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["Verse 1", "Chorus"]);
        let first = &song.groups[0].slides[0];
        assert_eq!(first.text_for(&Role::primary()), Some("A light along the shore\nA road we walked"));
        assert_eq!(first.text_for(&Role::translation()), Some("Свет"));
        assert_eq!(first.notes.as_deref(), Some("Wait for the band"));
        let second = &song.groups[0].slides[1];
        assert_eq!(second.label.as_deref(), Some("Quiet"));
        assert!(!second.enabled, "the slide switched off stays off");
        assert!(song.groups[1].slides[0].enabled);
        assert_eq!(song.copyright.author, "Anna Writer");
        assert_eq!(song.copyright.publisher, "Harbour Music");
        assert_eq!((song.copyright.year.as_str(), song.copyright.ccli_song.as_str()), ("2021", "1234567"));
    }

    #[test]
    fn the_arrangement_comes_too_and_stays_chosen() {
        let song = read_pro_file(&document(), "file").unwrap();
        assert_eq!(song.arrangements.len(), 1);
        let arrangement = &song.arrangements[0];
        assert_eq!(arrangement.name, "Short");
        let chorus = song.groups[1].id;
        let verse = song.groups[0].id;
        assert_eq!(arrangement.groups, vec![chorus, verse, chorus]);
        assert_eq!(song.arrangement, Some(arrangement.id));
    }

    #[test]
    fn with_no_slide_saying_whether_it_is_on_every_slide_is_on() {
        let doc =
            [field(12, &group("g", "Verse", &["a"])), field(13, &cue("a", &[r"{\rtf1 Words}"], "", false))].concat();
        let song = read_pro_file(&doc, "Fallback name").unwrap();
        assert!(song.groups[0].slides[0].enabled);
        assert_eq!(song.title, "Fallback name");
    }

    #[test]
    fn a_song_is_named_by_its_file_and_by_the_name_inside_when_the_file_gives_none() {
        let inside = document();
        let read = |file: &str| read_pro_document(&inside, file).unwrap();
        assert_eq!(read("12 - Lantern Song").song.title, "12 - Lantern Song");
        assert_eq!(read("12 - Lantern Song").own_name, "Lantern Song");
        assert_eq!(read("").song.title, "Lantern Song");
        assert_eq!(read(" - ").song.title, "Lantern Song", "no letter or digit in the file's name");
        assert_eq!(read("100").song.title, "100", "a number is a name");
        let nameless =
            [field(12, &group("g", "Verse", &["a"])), field(13, &cue("a", &[r"{\rtf1 Words}"], "", false))].concat();
        assert_eq!(read_pro_file(&nameless, "").unwrap().title, "Untitled");
    }

    #[test]
    fn the_box_in_larger_type_is_the_main_words_and_a_reference_line_is_the_reference() {
        let boxes = [
            r"{\rtf1 }",
            r"{\rtf1 \fs80 Let your light shine}",
            r"{\rtf1 \fs100 \u1057?\u1074?\u1077?\u1090?}",
            r"{\rtf1 \fs90 Psalm 133:3}",
            r"{\rtf1 \fs90 \u1055?\u1089? 132:3}",
        ];
        let doc = [field(12, &group("g", "", &["a"])), field(13, &cue("a", &boxes, "", true))].concat();
        let document = read_pro_document(&doc, "x").unwrap();
        let slide = &document.song.groups[0].slides[0];
        assert_eq!(slide.text_for(&Role::primary()), Some("Свет"), "the larger type is the main words");
        assert_eq!(slide.text_for(&Role::translation()), Some("Let your light shine"));
        assert_eq!(slide.text_for(&Role::reference()), Some("Пс 132:3"), "the reference in the main words' script");
        assert_eq!(slide.objects.len(), 3, "neither the empty box nor the other reference");
        assert_eq!(document.left_out.count(ProKind::MoreReferences), 1, "which is counted");
        assert!(document.to_check.is_empty(), "and there is nothing to check");
    }

    #[test]
    fn the_main_words_stay_in_one_language_when_a_long_slide_was_shrunk_to_fit() {
        // The first box is set at 100 and the second at 80. On one slide the first box's long
        // words were shrunk to 60, and on another the second box holds a title in 300.
        let doc = [
            field(12, &group("g", "", &["a", "b", "c", "d"])),
            field(13, &cue("a", &[r"{\rtf1 \fs100 \'c4\'ee\'ec}", r"{\rtf1 \fs80 Home}"], "", true)),
            field(13, &cue("b", &[r"{\rtf1 \fs60 \'c4\'ee\'ec \'c4\'ee\'ec}", r"{\rtf1 \fs80 Home again}"], "", true)),
            field(13, &cue("c", &[r"{\rtf1 \fs100 \'c4\'ee\'ec}", r"{\rtf1 \fs300 Home Title}"], "", true)),
            field(13, &cue("d", &[r"{\rtf1 \fs100 \'c4\'ee\'ec}", r"{\rtf1 \fs80 Home last}"], "", true)),
        ]
        .concat();
        let song = read_pro_file(&doc, "x").unwrap();
        for slide in &song.groups[0].slides {
            assert!(slide.text_for(&Role::primary()).is_some_and(|t| t.starts_with('Ä')), "{:?}", slide.texts());
            assert!(slide.text_for(&Role::translation()).is_some_and(|t| t.starts_with("Home")));
        }
    }

    #[test]
    fn a_slide_with_its_languages_the_other_way_round_keeps_the_songs_main_language() {
        let cyrillic = r"{\rtf1 {\fonttbl\f0\fcharset204 PT;}\f0 \fs100 \'c4\'ee\'ec}";
        let swapped = r"{\rtf1 {\fonttbl\f0\fcharset204 PT;}\f0 \fs80 \'c4\'ee\'ec}";
        let doc = [
            field(12, &group("g", "", &["a", "b", "c"])),
            field(13, &cue("a", &[cyrillic, r"{\rtf1 \fs80 Home}"], "", true)),
            field(13, &cue("b", &[cyrillic, r"{\rtf1 \fs80 Home}"], "", true)),
            // Here the big box holds the English and the small one the Russian.
            field(13, &cue("c", &[r"{\rtf1 \fs100 Home}", swapped], "", true)),
        ]
        .concat();
        let song = read_pro_file(&doc, "x").unwrap();
        for slide in &song.groups[0].slides {
            assert_eq!(slide.text_for(&Role::primary()), Some("Дом"));
            assert_eq!(slide.text_for(&Role::translation()), Some("Home"));
        }
    }

    #[test]
    fn references_are_told_from_words() {
        for reference in ["Psalm 133:3", "1 John 4:7-8", "Псалтирь 132:3", "Ps. 23:1,2"] {
            assert!(is_reference(reference), "{reference}");
        }
        for words in ["Shine on", "Verse 2", "Psalm 133", "Count to 10:30 tonight we sing", "Shine\nPsalm 1:1"] {
            assert!(!is_reference(words), "{words}");
        }
    }

    #[test]
    fn a_pictures_file_name_is_not_kept_as_a_label_and_a_document_without_words_is_refused() {
        let picture = [field(3, &field(2, b"photo 12.jpg")), number(9, 2)].concat();
        let words = cue("a", &[r"{\rtf1 Words}"], "", true);
        let with_picture = [words, field(10, &picture)].concat();
        let doc = [field(12, &group("g", "", &["a"])), field(13, &with_picture)].concat();
        assert_eq!(read_pro_file(&doc, "x").unwrap().groups[0].slides[0].label, None);
        let empty = [field(12, &group("g", "", &["b"])), field(13, &cue("b", &[r"{\rtf1 }"], "", true))].concat();
        assert_eq!(read_pro_file(&empty, "x").unwrap_err(), Reason::NoWordsOrPictures);
    }

    #[test]
    fn each_slides_picture_or_video_is_read_with_every_name_its_file_has() {
        let doc = song_showing(&[
            ("file:///Volumes/Church/Backgrounds/Sky%20Blue.jpg", "Backgrounds/Sky Blue.jpg", None),
            ("Waves.mov", "Waves.mov", Some(true)),
            ("file:///Volumes/Church/Clips/Count.mp4", "", Some(false)),
        ]);
        let document = read_pro_document(&doc, "x").unwrap();
        let slides: Vec<&Slide> = document.song.groups[0].slides.iter().collect();
        assert_eq!(slides.len(), 4);
        assert_eq!(document.media.len(), 3, "the last slide shows nothing");
        let (first, picture) = &document.media[0];
        assert_eq!(*first, slides[0].id);
        assert_eq!(picture.names[0], "file:///Volumes/Church/Backgrounds/Sky%20Blue.jpg");
        assert_eq!(picture.names[1], "Backgrounds/Sky Blue.jpg");
        assert!(!picture.video);
        assert_eq!(
            document.media[1],
            (
                slides[1].id,
                ProMedia {
                    names: vec!["Waves.mov".into(), "Waves.mov".into(), String::new()],
                    folder: ProFolder::Document,
                    video: true,
                    looping: true,
                    fit: ImageFit::Fit,
                }
            )
        );
        assert!(document.media[2].1.video && !document.media[2].1.looping);
        // The file's name the media action is labelled with is not kept as the slide's label.
        assert!(slides.iter().all(|slide| slide.label.is_none()));
        // Read for its words alone, the same document is the same song.
        let words = read_pro_file(&doc, "x").unwrap();
        assert_eq!(words.slide_count(), 4);
    }

    #[test]
    fn a_document_of_pictures_alone_comes_with_them_but_is_refused_for_its_words() {
        let doc = [
            field(12, &group("g", "", &["a"])),
            field(13, &cue_showing("a", r"{\rtf1 }", &[media_action("Sky.png", "Sky.png", None)])),
        ]
        .concat();
        assert_eq!(read_pro_document(&doc, "x").unwrap().media.len(), 1);
        assert_eq!(read_pro_file(&doc, "x").unwrap_err(), Reason::OnlyPictures);
        // A sound is not a picture: a slide that plays one shows nothing.
        let element = [field(1, &uuid("m")), field(2, &field(1, b"Bell.mp3"))].concat();
        let sound = [number(9, 2), field(20, &[field(5, &element), field(8, &[])].concat())].concat();
        let doc =
            [field(12, &group("g", "", &["a"])), field(13, &cue_showing("a", r"{\rtf1 Words}", &[sound]))].concat();
        assert!(read_pro_document(&doc, "x").unwrap().media.is_empty());
    }

    /// A slide of one empty box and a media action whose item says what it is.
    fn showing_typed(item: &[u8]) -> Vec<u8> {
        presentation_of(
            "Talk",
            &[("a", slide_of("a", &[empty_element()], [1920.0, 1080.0], &[typed_media_action(item)]))],
        )
    }

    #[test]
    fn a_picture_or_video_typed_on_its_media_item_is_read() {
        let picture = showing_typed(&item("file:///Volumes/Church/Sky.jpg", PICTURE, &[]));
        let document = read_pro_document(&picture, "x").unwrap();
        assert_eq!(document.media.len(), 1);
        assert!(!document.media[0].1.video);
        assert_eq!(document.media[0].1.names[0], "file:///Volumes/Church/Sky.jpg");
        assert_eq!(read_pro_file(&picture, "x").unwrap_err(), Reason::OnlyPictures, "pictures, but no words");
        for looping in [false, true] {
            let video = showing_typed(&item("Waves.mp4", VIDEO, &video_playing(looping)));
            let shown = &read_pro_document(&video, "x").unwrap().media[0].1;
            assert!(shown.video);
            assert_eq!(shown.looping, looping, "as the item says it plays");
        }
        // A sound is no picture, and a slide that only plays one shows nothing.
        let sound = showing_typed(&item("Bell.mp3", SOUND, &[]));
        assert_eq!(read_pro_document(&sound, "x").unwrap_err(), Reason::NoWordsOrPictures);
        // The action's own word wins: a video the item calls a picture plays.
        let media = [field(5, &item("Clip.mov", PICTURE, &[])), field(7, &number(1, 0))].concat();
        let action = [number(9, 2), field(20, &media)].concat();
        let doc = presentation_of("Talk", &[("a", slide_of("a", &[], [1920.0, 1080.0], &[action]))]);
        assert!(read_pro_document(&doc, "x").unwrap().media[0].1.video);
    }

    #[test]
    fn a_slide_whose_shape_is_filled_with_a_picture_shows_it() {
        let address = "file:///Volumes/Church/Hills/Hills%201.jpg";
        let fill = filled_element(&item(address, PICTURE, &[]), Some([0.0, 0.0, 1920.0, 1080.0]));
        let doc = presentation_of("Harvest Talk", &[("a", slide_of("a", &[fill], [1920.0, 1080.0], &[]))]);
        let document = read_pro_document(&doc, "Harvest Talk").unwrap();
        let slide = &document.song.groups[0].slides[0];
        assert!(document.media.is_empty(), "nothing behind the slide");
        let media = ProMedia { names: vec![address.into(), String::new(), String::new()], ..ProMedia::default() };
        assert_eq!(
            document.boxes,
            vec![(slide.id, ProBox { frame: crate::WHOLE_SLIDE, shows: ProShows::Media(media) })]
        );
        assert!(slide.objects.is_empty(), "a presentation with no words has no empty text boxes");
        assert_eq!(read_pro_file(&doc, "x").unwrap_err(), Reason::OnlyPictures);
    }

    #[test]
    fn a_smaller_fill_is_a_box_at_its_place_and_size_scaled_to_the_slide() {
        // On a slide of 1280 by 720, a picture at 240, 180, 440 by 210: on SoftPresenter's
        // 1920 by 1080, at 360, 270, 660 by 315. Its fit comes too.
        let small =
            filled_element(&item("Logo.png", PICTURE, &picture_stretched()), Some([240.0, 180.0, 440.0, 210.0]));
        let doc = presentation_of("Greeting", &[("a", slide_of("a", &[small], [1280.0, 720.0], &[]))]);
        let document = read_pro_document(&doc, "x").unwrap();
        let (_, shown) = &document.boxes[0];
        assert_eq!(shown.frame, SlideRect { x: 360.0, y: 270.0, w: 660.0, h: 315.0 });
        let ProShows::Media(media) = &shown.shows else { panic!("a picture") };
        assert_eq!(media.fit, ImageFit::Stretch);
        // A place with no width shows nothing; no place given is the whole slide.
        let flat = filled_element(&item("Logo.png", PICTURE, &[]), Some([10.0, 10.0, 0.0, 50.0]));
        let whole = filled_element(&item("Back.png", PICTURE, &[]), None);
        let doc = presentation_of("Greeting", &[("a", slide_of("a", &[flat, whole], [1920.0, 1080.0], &[]))]);
        let boxes = read_pro_document(&doc, "x").unwrap().boxes;
        assert_eq!(boxes.len(), 1);
        assert_eq!(boxes[0].1.frame, crate::WHOLE_SLIDE);
    }

    #[test]
    fn a_slides_boxes_come_back_to_front_behind_its_media() {
        // The document lists the small picture first: it is in front of the one filling the slide.
        let front = filled_element(&item("Badge.png", PICTURE, &[]), Some([600.0, 300.0, 700.0, 400.0]));
        let back = filled_element(&item("Scene.png", PICTURE, &[]), Some([-20.0, -10.0, 1960.0, 1100.0]));
        let behind = typed_media_action(&item("Clip.mp4", VIDEO, &video_playing(true)));
        let doc = presentation_of("Harvest Day", &[("a", slide_of("a", &[front, back], [1920.0, 1080.0], &[behind]))]);
        let document = read_pro_document(&doc, "x").unwrap();
        let names: Vec<&str> = document
            .boxes
            .iter()
            .map(|(_, shown)| match &shown.shows {
                ProShows::Media(media) => media.names[0].as_str(),
                ProShows::Web(address) => address.as_str(),
            })
            .collect();
        assert_eq!(names, ["Scene.png", "Badge.png"], "from the back to the front");
        assert_eq!(document.boxes[0].1.frame, SlideRect { x: -20.0, y: -10.0, w: 1960.0, h: 1100.0 });
        assert!(document.media[0].1.looping, "the video behind it, as the slide's own");
    }

    #[test]
    fn a_camera_a_timer_and_a_page_not_https_are_counted_and_a_secure_page_is_a_box() {
        let camera = filled_element(&item("", CAMERA, &[]), Some([0.0, 0.0, 1920.0, 1080.0]));
        let page = filled_element(&item("", WEB_PAGE, &web_page_at("https://example.org/live")), None);
        let plain = filled_element(&item("", WEB_PAGE, &web_page_at("http://example.org/")), None);
        let doc = presentation_of(
            "Mixed",
            &[
                ("a", slide_of("a", &[camera.clone(), camera.clone()], [1920.0, 1080.0], &[])),
                ("b", slide_of("b", &[timer_element(), page], [1920.0, 1080.0], &[])),
                ("c", slide_of("c", &[plain], [1920.0, 1080.0], &[])),
            ],
        );
        let document = read_pro_document(&doc, "x").unwrap();
        let left_out: Vec<(ProKind, usize)> = document.left_out.list().collect();
        assert_eq!(left_out, [(ProKind::Cameras, 1), (ProKind::Timers, 1), (ProKind::WebPages, 1)], "by slides");
        assert_eq!(document.boxes.len(), 1);
        assert_eq!(document.boxes[0].1.shows, ProShows::Web("https://example.org/live".into()));
        // A document whose slides show only what doesn't come across has nothing to bring in.
        let only = presentation_of(
            "Live",
            &[
                ("a", slide_of("a", &[camera], [1920.0, 1080.0], &[])),
                ("b", slide_of("b", &[timer_element()], [1920.0, 1080.0], &[])),
            ],
        );
        assert_eq!(read_pro_document(&only, "x").unwrap_err(), Reason::OnlyLeftOut);
    }

    #[test]
    fn a_document_of_empty_boxes_or_of_no_slides_is_empty() {
        let empty = presentation_of(
            "Blank",
            &[("a", slide_of("a", &[empty_element(), empty_element()], [1920.0, 1080.0], &[]))],
        );
        assert_eq!(read_pro_document(&empty, "x").unwrap_err(), Reason::NoWordsOrPictures);
        assert_eq!(read_pro_document(&field(3, b"Just a name"), "x").unwrap_err(), Reason::NoSlides);
        // A fill that is switched off shows nothing.
        let item = item("Sky.png", PICTURE, &[]);
        let off = field(1, &field(9, &[number(4, 0), field(3, &item)].concat()));
        let doc = presentation_of("Off", &[("a", slide_of("a", &[off], [1920.0, 1080.0], &[]))]);
        assert_eq!(read_pro_document(&doc, "x").unwrap_err(), Reason::NoWordsOrPictures);
    }

    #[test]
    fn a_song_with_a_picture_behind_its_words_keeps_its_words_and_text_boxes() {
        let fill = filled_element(&item("Sky.png", PICTURE, &[]), None);
        let words = field(1, &[field(2, b"Box"), field(13, &field(5, br"{\rtf1 Shine on}"))].concat());
        let doc = presentation_of("Song", &[("a", slide_of("a", &[words, fill], [1920.0, 1080.0], &[]))]);
        let document = read_pro_document(&doc, "x").unwrap();
        let slide = &document.song.groups[0].slides[0];
        assert_eq!(slide.text_for(&Role::primary()), Some("Shine on"));
        assert_eq!(document.boxes.len(), 1);
        assert!(read_pro_file(&doc, "x").is_ok());
    }

    #[test]
    fn a_document_naming_its_slides_over_and_over_makes_at_most_so_many() {
        let names: Vec<&str> = vec!["a"; MOST_PRO_SLIDES + 500];
        let doc = [
            field(12, &group("g", "Verse", &names)),
            field(12, &group("h", "Chorus", &["a"])),
            field(13, &cue("a", &[r"{\rtf1 Again}"], "", true)),
        ]
        .concat();
        let song = read_pro_document(&doc, "x").unwrap().song;
        assert_eq!(song.slide_count(), MOST_PRO_SLIDES);
        assert_eq!(song.groups.len(), 1, "the group past the most has none left");
        let left_out = read_pro_document(&doc, "x").unwrap().left_out;
        assert_eq!(left_out.count(ProKind::SlidesCut), 501, "and the slides past it are said");
    }

    /// Each slide made has a copy of its words: a small document naming one long slide over and
    /// over would fill the memory. It is refused before any slide is made.
    #[test]
    fn a_document_whose_slides_would_fill_the_memory_is_refused() {
        let long = format!(r"{{\rtf1 {}}}", "a".repeat(1024 * 1024));
        let naming = |times: usize| {
            [field(12, &group("g", "Verse", &vec!["a"; times])), field(13, &cue("a", &[long.as_str()], "", true))]
                .concat()
        };
        assert_eq!(read_pro_document(&naming(MOST_PRO_SLIDES), "x").err(), Some(Reason::DocumentTooLarge));
        assert_eq!(read_pro_document(&naming(2), "x").unwrap().song.slide_count(), 2);
        assert!(read_pro_document(&document(), "x").is_ok());
        // The names of what it shows count too.
        let address = format!("https://example.org/{}", "a".repeat(1024 * 1024));
        let boxes = [
            field(12, &group("g", "Verse", &["a"; MOST_PRO_SLIDES])),
            field(13, &cue_showing("a", "Words", &[media_action(&address, "", Some(false))])),
        ]
        .concat();
        assert_eq!(read_pro_document(&boxes, "x").err(), Some(Reason::DocumentTooLarge));
    }

    #[test]
    fn a_document_of_more_slides_than_one_may_have_is_refused() {
        let of = |count: usize| {
            let mut doc = field(12, &group("g", "Verse", &["0"]));
            for n in 0..count {
                doc.extend(field(13, &cue(&n.to_string(), &[r"{\rtf1 Words}"], "", true)));
            }
            doc
        };
        assert_eq!(read_pro_document(&of(MOST_READ + 1), "x").err(), Some(Reason::DocumentTooLarge));
        assert!(read_pro_document(&of(MOST_READ), "x").is_ok());
        // Nor of more groups, or arrangements.
        let words = field(13, &cue("a", &[r"{\rtf1 Words}"], "", true));
        let groups = [words.clone(), field(12, &group("g", "", &["a"])).repeat(MOST_READ + 1)].concat();
        assert_eq!(read_pro_document(&groups, "x").err(), Some(Reason::DocumentTooLarge));
        let arrangements = [words, field(11, &field(2, b"Short")).repeat(MOST_READ + 1)].concat();
        assert_eq!(read_pro_document(&arrangements, "x").err(), Some(Reason::DocumentTooLarge));
    }

    /// A name can be two bytes: one arrangement or group naming millions would fill the memory.
    #[test]
    fn a_document_of_more_names_than_one_may_have_is_refused_and_those_it_keeps_are_counted() {
        let slide = field(13, &cue("a", &[r"{\rtf1 Words}"], "", true));
        let own = field(12, &group("", "", &["a"]));
        let ordered = |names: usize| {
            let order = [field(2, b"Long"), field(3, &[]).repeat(names)].concat();
            read_pro_document(&[slide.clone(), own.clone(), field(11, &order)].concat(), "x")
        };
        assert_eq!(ordered(MOST_NAMES + 1).err(), Some(Reason::DocumentTooLarge));
        let (short, long) = (ordered(1).unwrap(), ordered(1001).unwrap());
        assert_eq!(long.song.arrangements[0].groups.len(), 1001);
        assert_eq!(long.holds - short.holds, 1000 * size_of::<Uuid>());
        let grouped = |names: usize| {
            read_pro_document(&[slide.clone(), field(12, &field(2, &[]).repeat(names))].concat(), "x").err()
        };
        assert_eq!((grouped(MOST_NAMES), grouped(MOST_NAMES + 1)), (None, Some(Reason::DocumentTooLarge)));
    }

    #[test]
    fn a_group_has_the_colour_the_document_gives_it_or_its_names() {
        let coloured = |id: &str, colour: &[u8]| {
            let itself = [field(1, &uuid(id)), field(2, b"Chorus"), field(3, colour)].concat();
            field(12, &[field(1, &itself), field(2, &uuid("a"))].concat())
        };
        let doc = [
            coloured("g", &[float(1, 1.0), float(2, 0.5), float(4, 1.0)].concat()),
            coloured("h", &[]),
            field(12, &group("i", "Chorus", &["a"])),
            // Out of range, and no number at all.
            coloured("j", &[float(1, -7.0), float(2, f32::NAN), float(3, 2.0), float(4, 1.0)].concat()),
            // Red, and a pinkish red.
            coloured("k", &[float(1, 1.0), float(4, 1.0)].concat()),
            coloured("l", &[float(1, 0.8), float(3, 0.3), float(4, 1.0)].concat()),
            field(13, &cue("a", &[r"{\rtf1 Shine on}"], "", true)),
        ]
        .concat();
        let song = read_pro_file(&doc, "x").unwrap();
        let colours: Vec<Rgba> = song.groups.iter().map(|group| group.color).collect();
        let named = group_color("Chorus");
        assert_eq!(colours, [Rgba::rgb(255, 128, 0), named, named, Rgba::rgb(0, 0, 255), named, named]);
    }

    /// Red means "on screen now": no name's own colour is taken for it, and dark and light reds are.
    #[test]
    fn reds_are_told_from_the_groups_own_colours() {
        for name in ["", "Verse", "Chorus", "Bridge", "Pre-Chorus", "Intro", "Ending", "Tag", "Vamp", "Refrain"] {
            assert!(!looks_red(group_color(name)), "{name}");
        }
        for (r, g, b) in [(255, 0, 0), (90, 0, 10), (255, 110, 110), (230, 40, 90), (240, 60, 20)] {
            assert!(looks_red(Rgba::rgb(r, g, b)), "{r} {g} {b}");
        }
        for (r, g, b) in [(0, 0, 0), (255, 255, 255), (130, 120, 120), (255, 160, 0), (220, 0, 220)] {
            assert!(!looks_red(Rgba::rgb(r, g, b)), "{r} {g} {b}");
        }
    }

    #[test]
    fn a_line_on_every_slide_is_checked_once_and_a_copy_of_the_words_is_left_out() {
        let slide = |id: &str, words: &str| {
            let sized = |size: u32| format!(r"{{\rtf1 \fs{size} {words}}}");
            let boxes = [
                text_element(r"{\rtf1 \fs40 Hymn 12}", [0.0, 0.0, 300.0, 60.0]),
                text_element(&sized(120), [0.0, 100.0, 1920.0, 400.0]),
                text_element(r"{\rtf1 \fs100 Brilla}", [0.0, 500.0, 1920.0, 200.0]),
                text_element(&sized(90), [4.0, 104.0, 1920.0, 400.0]),
            ];
            slide_of(id, &boxes, [1920.0, 1080.0], &[])
        };
        let doc = presentation_of("Song", &[("a", slide("a", "Shine on")), ("b", slide("b", "Shine again"))]);
        let document = read_pro_document(&doc, "x").unwrap();
        let slides: Vec<&Slide> = document.song.slides().map(|(_, slide)| slide).collect();
        assert_eq!(slides.len(), 2);
        for slide in &slides {
            let further: Vec<&str> =
                slide.objects.iter().filter(|o| o.role.is_none()).filter_map(Object::as_text).collect();
            assert_eq!(further, ["Hymn 12"], "the line is on both, the copy of the words on neither");
        }
        assert_eq!(document.to_check, [(slides[0].id, ProCheck { text_boxes: 1, pictures: 0 })]);
        assert_eq!(document.left_out.count(ProKind::RepeatedWords), 2);
    }

    #[test]
    fn a_further_text_box_stays_at_its_place_and_its_slide_is_to_be_checked() {
        // On a slide of 1280 by 720: a clock, a line in front, one behind it, and the words.
        let clock =
            [text_element(r"{\rtf1 \fs30 10:42 now}", [0.0, 0.0, 90.0, 40.0]), field(6, &field(4, &[]))].concat();
        let boxes = [
            clock,
            text_element(r"{\rtf1 \fs40 Sung by the choir}", [240.0, 600.0, 640.0, 60.0]),
            text_element(r"{\rtf1 \fs50 From the harbour book}", [0.0, 0.0, 640.0, 60.0]),
            text_element(r"{\rtf1 \fs120 Shine on}", [0.0, 100.0, 1280.0, 200.0]),
            text_element(r"{\rtf1 \fs100 Brilla}", [0.0, 300.0, 1280.0, 200.0]),
            text_element(r"{\rtf1 \fs20 Of no size}", [0.0, 0.0, 0.0, 0.0]),
        ];
        let doc = presentation_of("Song", &[("a", slide_of("a", &boxes, [1280.0, 720.0], &[]))]);
        let document = read_pro_document(&doc, "x").unwrap();
        let slide = &document.song.groups[0].slides[0];
        let words: Vec<&str> = slide.objects.iter().filter_map(Object::as_text).collect();
        assert_eq!(words, ["Shine on", "Brilla", "From the harbour book", "Sung by the choir"], "from the back");
        let choir = &slide.objects[3];
        assert_eq!(choir.role, None, "no theme moves it or leaves it out");
        assert_eq!(choir.frame, Some(SlideRect { x: 360.0, y: 900.0, w: 960.0, h: 90.0 }));
        let ObjectKind::Text { style, .. } = &choir.kind else { panic!("words") };
        assert_eq!(style.size, Some(30.0), "20 points on a slide of 720 lines");
        assert_eq!(document.to_check, [(slide.id, ProCheck { text_boxes: 2, pictures: 0 })]);
        assert_eq!(document.left_out.count(ProKind::LinkedBoxes), 1, "the clock's old time is no words");
        assert_eq!(document.left_out.count(ProKind::HiddenBoxes), 1, "a box of no size shows nothing");
    }

    #[test]
    fn a_slides_second_picture_is_a_box_under_the_rest_and_its_second_video_is_counted() {
        let shown = |name: &str, kind: u64| typed_media_action(&item(name, kind, &[]));
        let badge = filled_element(&item("Badge.png", PICTURE, &[]), Some([600.0, 300.0, 700.0, 400.0]));
        let media = [
            shown("Sky.png", PICTURE),
            shown("Sky.png", PICTURE),
            shown("Sea.png", PICTURE),
            shown("Waves.mp4", VIDEO),
        ];
        let doc = presentation_of("Song", &[("a", slide_of("a", &[badge], [1920.0, 1080.0], &media))]);
        let document = read_pro_document(&doc, "x").unwrap();
        assert_eq!(document.media.len(), 1);
        assert_eq!(document.media[0].1.names[0], "Sky.png", "the first is behind the slide");
        let boxes: Vec<(&str, SlideRect)> = document
            .boxes
            .iter()
            .map(|(_, shown)| match &shown.shows {
                ProShows::Media(media) => (media.names[0].as_str(), shown.frame),
                ProShows::Web(address) => (address.as_str(), shown.frame),
            })
            .collect();
        let badge = SlideRect { x: 600.0, y: 300.0, w: 700.0, h: 400.0 };
        assert_eq!(boxes, [("Sea.png", crate::WHOLE_SLIDE), ("Badge.png", badge)], "the same one twice is one");
        assert_eq!(document.to_check[0].1, ProCheck { text_boxes: 0, pictures: 1 });
        assert_eq!(document.left_out.list().collect::<Vec<_>>(), [(ProKind::MoreVideos, 1)]);
    }

    #[test]
    fn boxes_and_words_past_the_most_are_cut_and_said() {
        let line = |n: usize| text_element(&format!(r"{{\rtf1 Shine on {n}}}"), [0.0, 0.0, 100.0, 40.0]);
        let lines: Vec<Vec<u8>> = (0..103).map(line).collect();
        let doc = presentation_of("Song", &[("a", slide_of("a", &lines, [1920.0, 1080.0], &[]))]);
        let document = read_pro_document(&doc, "x").unwrap();
        assert_eq!(document.song.groups[0].slides[0].objects.len(), MOST_BOXES_ON_A_SLIDE);
        assert_eq!(document.left_out.count(ProKind::BoxesCut), 3);
        // One long box, on a slide the document names over and over.
        let long = format!(r"{{\rtf1 \fs10 {}}}", "shine ".repeat(MOST_TEXT_IN_BOXES / 24));
        let slide = cue("a", &[r"{\rtf1 \fs30 One}", r"{\rtf1 \fs20 Two}", &long], "", true);
        let doc = [field(12, &group("g", "", &["a"; 10])), field(13, &slide)].concat();
        let document = read_pro_document(&doc, "x").unwrap();
        let objects = document.song.slides().flat_map(|(_, slide)| &slide.objects);
        let further = objects.filter(|object| object.role.is_none()).count();
        assert_eq!((further, document.left_out.count(ProKind::BoxesCut)), (4, 6));
        assert_eq!(document.song.slide_count(), 10, "the words of every slide come");
    }

    /// The boxes of a slide are looked through again for each slide made, each beside every other:
    /// thousands on one slide would hold up the app. The words are looked for in the first ones.
    #[test]
    fn text_boxes_past_the_most_on_a_slide_are_not_read() {
        let of = |before: usize| {
            let mut boxes = vec![r"{\rtf1 \fs20 Small}"; before];
            boxes.push(r"{\rtf1 \fs90 Large}");
            let doc = [field(12, &group("g", "", &["a"])), field(13, &cue("a", &boxes, "", true))].concat();
            let song = read_pro_document(&doc, "x").unwrap().song;
            song.groups[0].slides[0].text_for(&Role::primary()).unwrap_or_default().to_owned()
        };
        assert_eq!(of(MOST_BOXES_ON_A_SLIDE - 1), "Large");
        assert_eq!(of(MOST_BOXES_ON_A_SLIDE), "Small", "the largest is one past the most");
    }

    #[test]
    fn damaged_media_fields_never_panic() {
        // A presentation of every kind of box, changed byte by byte and cut short at every
        // length: each reads, or is refused, and nothing panics.
        let doc = presentation_of(
            "Every kind",
            &[
                (
                    "a",
                    slide_of(
                        "a",
                        &[
                            filled_element(
                                &item("Badge.png", PICTURE, &picture_stretched()),
                                Some([1.0, 2.0, 3.0, 4.0]),
                            ),
                            filled_element(&item("", WEB_PAGE, &web_page_at("https://example.org")), None),
                            filled_element(&item("", CAMERA, &[]), None),
                            timer_element(),
                        ],
                        [1280.0, 720.0],
                        &[typed_media_action(&item("Clip.mp4", VIDEO, &video_playing(true)))],
                    ),
                ),
                ("b", slide_of("b", &[], [f64::NAN, -1.0], &[media_action("Sky.png", "Sky.png", None)])),
            ],
        );
        assert!(read_pro_document(&doc, "x").is_ok());
        for at in 0..doc.len() {
            for byte in [0x00, 0x01, 0x07, 0x7F, 0x80, 0xFF] {
                let mut changed = doc.clone();
                changed[at] = byte;
                let _ = read_pro_document(&changed, "x");
            }
            let _ = read_pro_document(&doc[..at], "x");
        }
        // Places that are no numbers, or far off the slide.
        for place in [[f64::NAN, 0.0, 10.0, 10.0], [f64::INFINITY, 0.0, 1.0, 1.0], [1e300, -1e300, 1e300, 1e300]] {
            let fill = filled_element(&item("Sky.png", PICTURE, &[]), Some(place));
            let doc = presentation_of("Odd", &[("a", slide_of("a", &[fill], [1920.0, 1080.0], &[]))]);
            if let Ok(document) = read_pro_document(&doc, "x") {
                for (_, shown) in &document.boxes {
                    let SlideRect { x, y, w, h } = shown.frame;
                    assert!([x, y, w, h].iter().all(|n| n.is_finite()) && w > 0.0 && h > 0.0, "{:?}", shown.frame);
                }
            }
        }
    }

    #[test]
    fn damaged_documents_are_refused_not_half_read() {
        let mut doc = document();
        doc.truncate(doc.len() - 3);
        assert!(read_pro_file(&doc, "x").is_err());
        assert!(read_pro_file(&[0x0A, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F], "x").is_err(), "a length past the end");
        assert!(read_pro_file(&[0x0B], "x").is_err(), "an old group field");
        assert!(read_pro_file(b"plain text, not a document", "x").is_err());
        assert_eq!(
            read_pro_file(&[0x0B], "x").unwrap_err().to_string(),
            "the file is damaged or isn't a song document"
        );
    }
}
