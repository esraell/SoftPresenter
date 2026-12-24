//! What a `.pro` document holds that doesn't come across, or doesn't come whole: every kind of
//! it named and counted, in one list ([`ProLeftOut`]), so nothing is dropped in silence.
//!
//! [`passed_over`] is the rule: for each part of a document the reader looks into, it says of
//! every field whether it is read, is of no use to a church (an id, a date), is one of the kinds
//! named here, or is one this reader doesn't know, which is counted too. A thing counts when the
//! document really holds it, not when it only has an empty place for it, as documents do. The
//! numbers are the definitions' (see `docs/licences/song-documents.md`).
//!
//! It looks a fixed number of messages deep and never calls itself on what a document holds, so
//! no document can make it dig without end. A part that can't be read is counted as if it said
//! something: the document isn't refused for it.

use super::{Fields, Value, bytes_of, double_of, first_bytes, number_of};

/// A kind of thing in a document that doesn't come across, or doesn't come whole. Those a slide
/// holds are counted by how many slides hold them, unless its own words say otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProKind {
    /// A live input with no file or address: a camera, most likely.
    Cameras,
    /// A box showing a timer, whose settings the document doesn't hold.
    Timers,
    /// A box showing a web page at an address SoftPresenter doesn't open (one not `https`).
    WebPages,
    /// A web page shown behind a slide, not in a box.
    WebMedia,
    /// A sound a slide plays.
    Sounds,
    /// A video shown besides what is behind the slide.
    MoreVideos,
    /// A picture or video set to play in front, which comes behind the words like any other.
    InFront,
    /// A picture or video whose document gives no name a file could have on this computer.
    NoFile,
    /// A box switched off, or of no size, with something in it.
    HiddenBoxes,
    /// A box that fills itself in: a clock, the next slide's words, a news feed.
    LinkedBoxes,
    /// A line saying where a passage is from, besides the one that came in as the reference.
    MoreReferences,
    /// A box saying the same as the words that came in: a copy for their shadow, say.
    RepeatedWords,
    /// A drawn shape.
    Shapes,
    /// How a box or slide looks besides its words: its colour, line, shadow, turn; and the colour
    /// of a slide's label. The words come in our own theme's box.
    BoxLooks,
    /// How words look: their font, size, colour and place in the box. They follow our theme.
    TextLooks,
    /// A picture's or video's effects, crop, flip or turn.
    Effects,
    /// How a video plays, when it isn't once through or over and over: a set number of times,
    /// from a place in it, slower, fading, or with markers.
    Playback,
    /// Boxes and lines coming onto a slide one by one, and moving words.
    Builds,
    /// How the document or a slide comes onto the screen.
    Transitions,
    /// Chords over the words.
    Chords,
    /// A chord chart kept in a file of its own.
    ChordCharts,
    /// The song's key.
    MusicKeys,
    /// Notes on the whole document.
    SongNotes,
    /// Details with no place here: a category, an album, its picture, a Bible passage.
    SongDetails,
    /// A timeline that runs the slides.
    Timelines,
    /// A slide, or the document, that goes on by itself.
    GoesOnByItself,
    /// A group's key on the keyboard, by groups.
    GroupKeys,
    /// A slide's key on the keyboard.
    SlideKeys,
    /// A macro a slide runs.
    Macros,
    /// A prop a slide puts on or takes off.
    Props,
    /// A message a slide shows.
    Messages,
    /// A timer a slide starts, stops or sets.
    TimerActions,
    /// A layer a slide clears.
    Clears,
    /// A change of what the stage screen shows.
    StageLayouts,
    /// A change of what each screen shows: a look, a mask, a set of screens.
    ScreenLooks,
    /// A command to another device (MIDI, a video switcher).
    Devices,
    /// The document ran as announcements, on a layer of its own.
    Announcements,
    /// Another action of a slide, or one that waits first.
    OtherActions,
    /// Slides past the most made from one document, by slides.
    SlidesCut,
    /// Boxes past the most read from one slide or document, by boxes.
    BoxesCut,
    /// Something this reader has no name for: a field it doesn't know, or a part it couldn't
    /// read or find.
    Unknown,
}

impl ProKind {
    /// Every kind, in the order of the list.
    pub const ALL: [ProKind; KINDS] = [
        ProKind::Cameras,
        ProKind::Timers,
        ProKind::WebPages,
        ProKind::WebMedia,
        ProKind::Sounds,
        ProKind::MoreVideos,
        ProKind::InFront,
        ProKind::NoFile,
        ProKind::HiddenBoxes,
        ProKind::LinkedBoxes,
        ProKind::MoreReferences,
        ProKind::RepeatedWords,
        ProKind::Shapes,
        ProKind::BoxLooks,
        ProKind::TextLooks,
        ProKind::Effects,
        ProKind::Playback,
        ProKind::Builds,
        ProKind::Transitions,
        ProKind::Chords,
        ProKind::ChordCharts,
        ProKind::MusicKeys,
        ProKind::SongNotes,
        ProKind::SongDetails,
        ProKind::Timelines,
        ProKind::GoesOnByItself,
        ProKind::GroupKeys,
        ProKind::SlideKeys,
        ProKind::Macros,
        ProKind::Props,
        ProKind::Messages,
        ProKind::TimerActions,
        ProKind::Clears,
        ProKind::StageLayouts,
        ProKind::ScreenLooks,
        ProKind::Devices,
        ProKind::Announcements,
        ProKind::OtherActions,
        ProKind::SlidesCut,
        ProKind::BoxesCut,
        ProKind::Unknown,
    ];

    /// Its name in the log and in answers to programs, never translated.
    pub fn name(self) -> &'static str {
        match self {
            ProKind::Cameras => "live-cameras",
            ProKind::Timers => "timers",
            ProKind::WebPages => "web-pages-not-https",
            ProKind::WebMedia => "web-pages-behind",
            ProKind::Sounds => "sounds",
            ProKind::MoreVideos => "more-videos",
            ProKind::InFront => "media-in-front",
            ProKind::NoFile => "media-with-no-file",
            ProKind::HiddenBoxes => "hidden-boxes",
            ProKind::LinkedBoxes => "linked-boxes",
            ProKind::MoreReferences => "more-references",
            ProKind::RepeatedWords => "repeated-words",
            ProKind::Shapes => "shapes",
            ProKind::BoxLooks => "box-looks",
            ProKind::TextLooks => "text-looks",
            ProKind::Effects => "effects",
            ProKind::Playback => "playback",
            ProKind::Builds => "builds",
            ProKind::Transitions => "transitions",
            ProKind::Chords => "chords",
            ProKind::ChordCharts => "chord-charts",
            ProKind::MusicKeys => "music-keys",
            ProKind::SongNotes => "song-notes",
            ProKind::SongDetails => "song-details",
            ProKind::Timelines => "timelines",
            ProKind::GoesOnByItself => "goes-on-by-itself",
            ProKind::GroupKeys => "group-keys",
            ProKind::SlideKeys => "slide-keys",
            ProKind::Macros => "macros",
            ProKind::Props => "props",
            ProKind::Messages => "messages",
            ProKind::TimerActions => "timer-actions",
            ProKind::Clears => "clears",
            ProKind::StageLayouts => "stage-layouts",
            ProKind::ScreenLooks => "screen-looks",
            ProKind::Devices => "devices",
            ProKind::Announcements => "announcements",
            ProKind::OtherActions => "other-actions",
            ProKind::SlidesCut => "slides-past-the-most",
            ProKind::BoxesCut => "boxes-past-the-most",
            ProKind::Unknown => "unknown",
        }
    }
}

const KINDS: usize = ProKind::Unknown as usize + 1;

/// What a document holds that doesn't come across, by kind: the one list an import's report and
/// `sp` read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProLeftOut {
    counts: [usize; KINDS],
}

impl Default for ProLeftOut {
    fn default() -> ProLeftOut {
        ProLeftOut { counts: [0; KINDS] }
    }
}

impl ProLeftOut {
    pub fn count(&self, kind: ProKind) -> usize {
        self.counts[kind as usize]
    }

    pub fn add(&mut self, kind: ProKind, more: usize) {
        self.counts[kind as usize] += more;
    }

    /// The kinds there are any of, each with how many.
    pub fn list(&self) -> impl Iterator<Item = (ProKind, usize)> {
        ProKind::ALL.into_iter().zip(self.counts).filter(|(_, count)| *count > 0)
    }

    pub fn is_empty(&self) -> bool {
        self.list().next().is_none()
    }

    /// Whether nothing is left out but how things look, which is so of nearly every song: its
    /// words follow our theme.
    pub fn only_looks(&self) -> bool {
        self.list().all(|(kind, _)| matches!(kind, ProKind::BoxLooks | ProKind::TextLooks))
    }

    pub(super) fn add_all(&mut self, other: ProLeftOut) {
        for (count, more) in self.counts.iter_mut().zip(other.counts) {
            *count += more;
        }
    }

    /// Each kind counted once for a slide, however many it holds; what was cut stays as counted.
    pub(super) fn once(mut self) -> ProLeftOut {
        for (kind, count) in ProKind::ALL.into_iter().zip(&mut self.counts) {
            if !matches!(kind, ProKind::SlidesCut | ProKind::BoxesCut) {
                *count = (*count).min(1);
            }
        }
        self
    }

    /// Counts what `message`, this part of a document, holds that isn't read.
    pub(super) fn note(&mut self, part: Part, message: &[u8]) {
        for read in Fields::of(message) {
            let kind = match read {
                Ok((field, value)) => passed_over(part, field, &value),
                Err(_) => Some(ProKind::Unknown),
            };
            if let Some(kind) = kind {
                self.add(kind, 1);
            }
        }
    }
}

/// The parts of a document the reader looks into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Document,
    Copyright,
    Arrangement,
    /// A group with the slides in it, and the group itself.
    SlidesInGroup,
    Group,
    Slide,
    Action,
    ActionLabel,
    /// What an action that shows a slide holds: the slide, and that slide's own parts.
    SlideAction,
    ShownSlide,
    Notes,
    Base,
    /// A box as the slide has it, then as it is drawn.
    Element,
    Graphics,
    Text,
    /// An action that shows media, and how it plays a video.
    MediaAction,
    VideoAction,
    /// A media item and the properties of its kind.
    Media,
    Picture,
    Video,
    Drawing,
    Transport,
}

/// The kind a field that isn't read is counted as, in this part of a document; `None` when it is
/// read, or says nothing a church would miss.
fn passed_over(part: Part, field: u64, value: &Value) -> Option<ProKind> {
    // What the field holds: whether it says anything, or any of these fields in it does.
    let said = says(value);
    let any = |fields: &[u64]| any_says(bytes_of(value), fields);
    let (counts, kind) = match (part, field) {
        // Read: name, arrangements, groups, slides, copyright. No use: the program that wrote it,
        // its id, when it was used and changed.
        (Part::Document, 1..=5 | 10..=14) => return None,
        (Part::Document, 6) => (said, ProKind::SongDetails),
        (Part::Document, 7) => (said, ProKind::SongNotes),
        (Part::Document, 8) => (any(&[3]), ProKind::BoxLooks),
        (Part::Document, 9) => (any(&[1, 2, 4, 5]), ProKind::ChordCharts),
        (Part::Document, 15) => (any(&[1, 2, 3, 4, 5, 6, 7, 8]), ProKind::SongDetails),
        (Part::Document, 17) => (any(&[1, 8, 11]), ProKind::Timelines),
        (Part::Document, 18) => (any(&[3]), ProKind::Transitions),
        (Part::Document, 19) => (said, ProKind::Announcements),
        (Part::Document, 20) => (said, ProKind::GoesOnByItself),
        (Part::Document, 21) => (any(&[1, 2]), ProKind::SongDetails),
        (Part::Document, 22) => (said, ProKind::MusicKeys),
        (Part::Document, 23) => (any(&[1, 2]), ProKind::MusicKeys),

        // Whether the copyright line shows (7) is the theme's to say here.
        (Part::Copyright, 1..=7) => return None,
        (Part::Copyright, 8 | 9) => (said, ProKind::SongDetails),

        (Part::Arrangement, 1..=3) | (Part::SlidesInGroup, 1 | 2) => return None,
        // Which of the program's own groups it is one of (5, 6).
        (Part::Group, 1..=3 | 5 | 6) => return None,
        (Part::Group, 4) => (any(&[1, 2]), ProKind::GroupKeys),

        // 2 is a name nobody sees; 4 to 6 and 13 say how the going on of 3 is done.
        (Part::Slide, 1 | 2 | 4..=6 | 10 | 12 | 13) => return None,
        (Part::Slide, 3) => (said, ProKind::GoesOnByItself),
        (Part::Slide, 7) => (any(&[1]), ProKind::GoesOnByItself),
        (Part::Slide, 8) => (any(&[1, 2]), ProKind::SlideKeys),

        // Its id, name, old kind, whether it is on, its layer's name, and its kind, which the
        // field holding what it does says too.
        (Part::Action, 1..=3 | 5..=7 | 9 | 20 | 23) => return None,
        (Part::Action, 4 | 8) => (said, ProKind::OtherActions),
        (Part::Action, 16..=18 | 21 | 34 | 36 | 38 | 42 | 43) => (true, ProKind::OtherActions),
        (Part::Action, 19) => (true, ProKind::Transitions),
        (Part::Action, 22) => (said, ProKind::Effects),
        (Part::Action, 24) => (said, ProKind::BoxLooks),
        (Part::Action, 25) => (true, ProKind::TimerActions),
        (Part::Action, 26 | 41) => (true, ProKind::Clears),
        (Part::Action, 27) => (true, ProKind::StageLayouts),
        (Part::Action, 39) => (any(&[1]), ProKind::StageLayouts),
        (Part::Action, 28) => (true, ProKind::Props),
        (Part::Action, 29 | 33 | 37) => (true, ProKind::ScreenLooks),
        (Part::Action, 30) => (true, ProKind::Messages),
        (Part::Action, 32) => (true, ProKind::Devices),
        (Part::Action, 40) => (true, ProKind::Macros),
        (Part::ActionLabel, 2) => return None,
        (Part::ActionLabel, 3) => (any(&[1, 2, 3]), ProKind::BoxLooks),

        (Part::SlideAction, 2) => return None,
        (Part::SlideAction, 3) => (true, ProKind::Props),
        // Lines to place boxes by (3).
        (Part::ShownSlide, 1..=3) | (Part::Notes, 1 | 2) => return None,
        (Part::ShownSlide, 4) => (any(&[1, 2, 4, 5]), ProKind::ChordCharts),
        (Part::ShownSlide, 5) => (any(&[3]), ProKind::Transitions),
        // The order its boxes come on in, lines to place them by, a colour used when 4 says so.
        (Part::Base, 1..=3 | 5..=7) => return None,
        (Part::Base, 4) => (said, ProKind::BoxLooks),

        // What it was made as (4); what fills it in (6) is told apart by the reader.
        (Part::Element, 1 | 4 | 6) => return None,
        (Part::Element, 2 | 3) => (any(&[1, 2, 5]), ProKind::Builds),
        (Part::Element, 5 | 7 | 8) => (said, ProKind::Builds),
        (Part::Element, 9) => (any(&[1]), ProKind::Builds),
        // Its id, name and locks, its place, fill, words and whether it is hidden.
        (Part::Graphics, 1..=3 | 6 | 7 | 9 | 13 | 16) => return None,
        (Part::Graphics, 4 | 15) => (said, ProKind::BoxLooks),
        (Part::Graphics, 5) => (double_of(value).is_some_and(|solid| solid < 1.0), ProKind::BoxLooks),
        // An outline that isn't a plain rectangle (1), which every box says it has.
        (Part::Graphics, 8) => {
            let shape = first_bytes(bytes_of(value), 3).unwrap_or_default();
            let kind = Fields::of(shape).flatten().find(|(field, _)| *field == 1);
            (kind.is_some_and(|(_, kind)| number_of(&kind) > 1), ProKind::BoxLooks)
        }
        (Part::Graphics, 10) => (any(&[5]), ProKind::BoxLooks),
        (Part::Graphics, 11) => (any(&[7]), ProKind::BoxLooks),
        (Part::Graphics, 12) => (any(&[3]), ProKind::BoxLooks),
        (Part::Graphics, 14) => (any(&[1]), ProKind::BoxLooks),
        // Chords (12) are told by the marks in the words, not by whether they are shown.
        (Part::Text, 5 | 12) => return None,
        (Part::Text, 3 | 6..=8 | 10 | 11) => (said, ProKind::TextLooks),
        (Part::Text, 4) => (any(&[7]), ProKind::TextLooks),
        (Part::Text, 9) => return None,

        // Its fade's length (1), and whether it starts again when shown again (11).
        (Part::MediaAction, 1 | 5..=11) => return None,
        (Part::MediaAction, 2) => (any(&[1]), ProKind::Effects),
        (Part::MediaAction, 3) => (any(&[3]), ProKind::Transitions),
        (Part::MediaAction, 4) => (any(&[2]), ProKind::Effects),
        (Part::MediaAction, 12) => (true, ProKind::Playback),
        // Played a set number of times (2) or for a set time (3); 3, 4 and 6 say how long.
        (Part::VideoAction, 1) => (number_of(value) > 1, ProKind::Playback),
        (Part::VideoAction, 2 | 5) => (said, ProKind::Playback),
        (Part::VideoAction, 3 | 4 | 6) => return None,

        // Its id, and what the program noted of the file (3).
        (Part::Media, 1..=8) | (Part::Picture, 1 | 2) | (Part::Video, 1 | 3 | 5) => return None,
        (Part::Video, 2) => (any(&[3]), ProKind::Playback),
        (Part::Video, 4) => (any(&[4, 5]), ProKind::Playback),
        // Whole, filling or stretched comes; a place of its own in the box (3) doesn't. 5, 7, 8,
        // 14 and 15 only add to the others.
        (Part::Drawing, 1) => (number_of(value) > 2, ProKind::Effects),
        (Part::Drawing, 2..=4 | 6 | 9 | 10 | 13 | 16) => (said, ProKind::Effects),
        (Part::Drawing, 11) => (any(&[1]), ProKind::Effects),
        (Part::Drawing, 12) => (any(&[2]), ProKind::Effects),
        (Part::Drawing, 5 | 7 | 8 | 14 | 15) => return None,
        (Part::Transport, 1) => (said && double_of(value) != Some(1.0), ProKind::Playback),
        (Part::Transport, 2 | 9 | 10) => (said, ProKind::Playback),
        (Part::Transport, 12) => (number_of(value) > 1, ProKind::Playback),
        // Where it ends, which is most often its own end, and lengths the others use.
        (Part::Transport, 3 | 7 | 8 | 11 | 13..=15) => return None,

        _ => (true, ProKind::Unknown),
    };
    counts.then_some(kind)
}

/// Whether a field holds anything but nothing: a number that isn't 0, bytes that aren't none.
pub(super) fn says(value: &Value) -> bool {
    match value {
        Value::Number(number) => *number != 0,
        Value::Fixed64(bits) => *bits != 0,
        Value::Fixed32(bits) => *bits != 0,
        Value::Bytes(bytes) => !bytes.is_empty(),
    }
}

/// Whether any of these fields of a message holds anything, or the message can't be read.
pub(super) fn any_says(message: &[u8], fields: &[u64]) -> bool {
    Fields::of(message).any(|read| match read {
        Ok((field, value)) => fields.contains(&field) && says(&value),
        Err(_) => true,
    })
}

/// Whether a text box's words have a chord over any of them.
pub(super) fn has_chords(text: &[u8]) -> bool {
    messages(text, 3).any(|look| messages(look, 13).any(|mark| any_says(mark, &[7])))
}

/// The messages in a message's fields with this number, up to where it can't be read.
fn messages(message: &[u8], field: u64) -> impl Iterator<Item = &[u8]> {
    Fields::of(message).flatten().filter(move |(number, _)| *number == field).map(|(_, value)| bytes_of(&value))
}

#[cfg(test)]
mod tests {
    use super::super::example::*;
    use super::super::{MOST_BOXES_ON_A_SLIDE, MOST_PRO_SLIDES, ProDocument, ProShows, read_pro_document};
    use super::*;
    use crate::{Role, group_color};

    /// What is put in a song to have one kind of thing in it: boxes, actions, and fields of the
    /// slide and of the document.
    #[derive(Default)]
    struct Holds {
        elements: Vec<Vec<u8>>,
        actions: Vec<Vec<u8>>,
        slide: Vec<u8>,
        document: Vec<u8>,
    }

    fn element(element: Vec<u8>) -> Holds {
        Holds { elements: vec![element], ..Holds::default() }
    }

    fn doing(action: Vec<u8>) -> Holds {
        Holds { actions: vec![action], ..Holds::default() }
    }

    fn slide(slide: Vec<u8>) -> Holds {
        Holds { slide, ..Holds::default() }
    }

    fn whole(document: Vec<u8>) -> Holds {
        Holds { document, ..Holds::default() }
    }

    fn drawn(graphics: Vec<u8>) -> Vec<u8> {
        field(1, &graphics)
    }

    fn worded(words: &str, look: &[u8]) -> Vec<u8> {
        drawn(field(13, &[field(5, words.as_bytes()), look.to_vec()].concat()))
    }

    fn media(name: &str, kind: u64, properties: &[u8]) -> Vec<u8> {
        typed_media_action(&item(name, kind, properties))
    }

    /// A song of one slide of words, "Shine on", holding this besides.
    fn song(holds: &Holds) -> Vec<u8> {
        let elements = [vec![worded(r"{\rtf1 \fs90 Shine on}", &[])], holds.elements.clone()].concat();
        let made = [slide_of("a", &elements, [1920.0, 1080.0], &holds.actions), holds.slide.clone()].concat();
        [presentation_of("Harbour", &[("a", made)]), holds.document.clone()].concat()
    }

    fn read(holds: &Holds) -> ProDocument {
        read_pro_document(&song(holds), "Harbour").unwrap()
    }

    /// Something of this kind, as a document holds it.
    fn one_of(kind: ProKind) -> Holds {
        let boxes_past = vec![filled_element(&item("Sky.png", PICTURE, &[]), None); MOST_BOXES_ON_A_SLIDE + 1];
        match kind {
            ProKind::Cameras => element(filled_element(&item("", CAMERA, &[]), None)),
            ProKind::Timers => element(timer_element()),
            ProKind::WebPages => {
                element(filled_element(&item("", WEB_PAGE, &web_page_at("http://example.org/")), None))
            }
            ProKind::WebMedia => doing(media("", WEB_PAGE, &web_page_at("https://example.org/"))),
            ProKind::Sounds => doing(media("Bell.mp3", SOUND, &[])),
            ProKind::MoreVideos => Holds {
                actions: vec![media("Tide.mp4", VIDEO, &[]), media("Waves.mp4", VIDEO, &[])],
                ..Holds::default()
            },
            ProKind::InFront => doing(action(20, &[field(5, &item("Clip.mp4", VIDEO, &[])), number(10, 1)].concat())),
            ProKind::NoFile => doing(media("", PICTURE, &[])),
            ProKind::HiddenBoxes => {
                element(drawn([field(13, &field(5, br"{\rtf1 Not shown}")), number(16, 1)].concat()))
            }
            ProKind::LinkedBoxes => element([empty_element(), field(6, &field(4, &[]))].concat()),
            ProKind::MoreReferences => {
                let line = |words: &str| worded(words, &[]);
                let elements = vec![line(r"{\rtf1 \fs60 Psalm 133:3}"), line(r"{\rtf1 \fs60 Psalm 133:4}")];
                Holds { elements, ..Holds::default() }
            }
            ProKind::RepeatedWords => {
                let line = |words: &str| worded(words, &[]);
                let elements = vec![line(r"{\rtf1 \fs80 Brilla}"), line(r"{\rtf1 \fs20 Shine on}")];
                Holds { elements, ..Holds::default() }
            }
            ProKind::Shapes => element(drawn(field(9, &[field(1, &float(1, 1.0)), number(4, 1)].concat()))),
            ProKind::BoxLooks => element(drawn(double(4, 30.0))),
            ProKind::TextLooks => element(worded(r"{\rtf1 \fs80 Brilla}", &field(3, &field(1, b"a font")))),
            ProKind::Effects => doing(media("Hills.png", PICTURE, &field(1, &number(3, 1)))),
            ProKind::Playback => doing(media("Dawn.mp4", VIDEO, &field(3, &number(12, 2)))),
            ProKind::Builds => element([empty_element(), field(2, &field(1, &uuid("on")))].concat()),
            ProKind::Transitions => whole(field(18, &[double(1, 0.5), field(3, &field(3, b"Dissolve"))].concat())),
            ProKind::Chords => element(worded(r"{\rtf1 \fs70 Shining}", &field(3, &field(13, &field(7, b"G"))))),
            ProKind::ChordCharts => whole(field(9, &field(1, b"file:///Chart.pdf"))),
            ProKind::MusicKeys => whole(field(22, b"G")),
            ProKind::SongNotes => whole(field(7, b"Slowly")),
            ProKind::SongDetails => whole(field(6, b"Hymns")),
            ProKind::Timelines => whole(field(17, &field(11, &double(1, 2.0)))),
            ProKind::GoesOnByItself => slide(number(3, 1)),
            ProKind::GroupKeys => whole(field(12, &field(1, &field(4, &number(1, 7))))),
            ProKind::SlideKeys => slide(field(8, &number(1, 7))),
            ProKind::Macros => doing(action(40, &[])),
            ProKind::Props => doing(action(28, &[])),
            ProKind::Messages => doing(action(30, &[])),
            ProKind::TimerActions => doing(action(25, &[])),
            ProKind::Clears => doing(action(26, &[])),
            ProKind::StageLayouts => doing(action(27, &[])),
            ProKind::ScreenLooks => doing(action(37, &[])),
            ProKind::Devices => doing(action(32, &[])),
            ProKind::Announcements => whole(number(19, 1)),
            ProKind::OtherActions => doing(action(42, &[])),
            ProKind::SlidesCut => whole(field(12, &group("again", "", &["a"; MOST_PRO_SLIDES]))),
            ProKind::BoxesCut => Holds { elements: boxes_past, ..Holds::default() },
            ProKind::Unknown => whole(field(99, b"from a later version")),
        }
    }

    #[test]
    fn each_kind_of_thing_left_out_is_counted_as_itself_and_the_words_still_come() {
        for (at, kind) in ProKind::ALL.into_iter().enumerate() {
            assert_eq!(kind as usize, at, "the list is in the order of the kinds: {kind:?}");
            let document = read(&one_of(kind));
            // A chord is a mark in how the words look.
            let beside = |other: ProKind| kind == ProKind::Chords && other == ProKind::TextLooks;
            let list: Vec<(ProKind, usize)> = document.left_out.list().filter(|(other, _)| !beside(*other)).collect();
            assert_eq!(list, [(kind, 1)], "{kind:?}");
            let first = &document.song.groups[0].slides[0];
            assert_eq!(first.text_for(&Role::primary()), Some("Shine on"), "{kind:?}");
        }
    }

    #[test]
    fn one_song_holding_one_of_everything_has_each_thing_in_it_or_in_the_count() {
        let mut everything = Holds::default();
        for kind in ProKind::ALL {
            let more = one_of(kind);
            everything.elements.extend(more.elements);
            everything.actions.extend(more.actions);
            everything.slide.extend(more.slide);
            everything.document.extend(more.document);
        }
        let page = filled_element(&item("", WEB_PAGE, &web_page_at("https://example.org/live")), None);
        everything.elements.insert(0, page);
        everything.elements.insert(0, worded(r"{\rtf1 \fs60 Psalm 133:3}", &[]));
        let document = read(&everything);
        for kind in ProKind::ALL {
            assert!(document.left_out.count(kind) > 0, "{kind:?}");
        }
        let slide = &document.song.groups[0].slides[0];
        assert_eq!(slide.text_for(&Role::primary()), Some("Shine on"));
        assert_eq!(slide.text_for(&Role::translation()), Some("Brilla"));
        assert_eq!(slide.text_for(&Role::reference()), Some("Psalm 133:3"));
        let further = |slide: &crate::Slide| slide.objects.iter().any(|o| o.as_text() == Some("Shining"));
        assert!(further(slide), "the third box, chords and all");
        let mine: Vec<&ProShows> =
            document.boxes.iter().filter(|(id, _)| *id == slide.id).map(|(_, b)| &b.shows).collect();
        assert!(mine.contains(&&ProShows::Web("https://example.org/live".into())));
        assert!(document.media.iter().any(|(id, _)| *id == slide.id), "a picture or video behind it");
        assert_eq!(document.to_check[0].0, slide.id);
        // Cut short anywhere, or with a byte changed, it is read or refused, and never panics.
        let small = Holds { elements: everything.elements.into_iter().take(12).collect(), ..everything };
        let bytes = song(&Holds { document: Vec::new(), ..small });
        for at in 0..bytes.len() {
            let _ = read_pro_document(&bytes[..at], "x");
            let mut changed = bytes.clone();
            changed[at] ^= 0x5A;
            let _ = read_pro_document(&changed, "x");
        }
    }

    #[test]
    fn an_ordinary_song_and_empty_places_for_things_leave_nothing_out() {
        assert!(read_pro_document(&document(), "x").unwrap().left_out.is_empty());
        // Places a document has for things it doesn't hold, and settings as they always are.
        let rectangle = field(8, &field(3, &number(1, 1)));
        let settings = [double(5, 1.0), rectangle, field(10, &double(2, 3.0)), field(11, &double(2, 5.0))].concat();
        let transport = field(3, &[double(1, 1.0), double(11, 60.0), number(12, 1)].concat());
        let empty = Holds {
            elements: vec![[drawn(settings), field(2, &[]), field(9, &number(1, 0))].concat()],
            actions: vec![media("Clip.mp4", VIDEO, &transport)],
            slide: [field(7, &[]), field(8, &[]), number(5, 1)].concat(),
            document: [
                field(1, b"the program's own"),
                field(8, &field(1, &float(4, 1.0))),
                field(17, &double(5, 300.0)),
                field(18, &double(1, 0.5)),
                field(23, &field(3, &number(1, 4))),
            ]
            .concat(),
        };
        let left_out: Vec<(ProKind, usize)> = read(&empty).left_out.list().collect();
        assert!(left_out.is_empty(), "{left_out:?}");
    }

    #[test]
    fn a_field_the_reader_doesnt_know_is_counted_wherever_it_is() {
        let new = || field(99, b"from a later version");
        let picture = [item("Sky.png", PICTURE, &[]), new()].concat();
        for (place, holds) in [
            ("the document", whole(new())),
            ("a group", whole(field(12, &field(1, &new())))),
            ("a slide", slide(new())),
            ("an action", doing(action(99, b"from a later version"))),
            ("a box", element([empty_element(), new()].concat())),
            ("how a box is drawn", element(drawn(new()))),
            ("a box's words", element(worded(r"{\rtf1 Brilla}", &new()))),
            ("a media action", doing(action(20, &[field(5, &item("Sky.png", PICTURE, &[])), new()].concat()))),
            ("a media item", doing(typed_media_action(&picture))),
        ] {
            assert_eq!(read(&holds).left_out.list().collect::<Vec<_>>(), [(ProKind::Unknown, 1)], "{place}");
        }
        // A group naming a slide the document doesn't have.
        let holds = whole(field(12, &group("h", "Chorus", &["a", "gone"])));
        let document = read(&holds);
        assert_eq!(document.left_out.list().collect::<Vec<_>>(), [(ProKind::Unknown, 1)]);
        assert_eq!(document.song.groups[1].color, group_color("Chorus"));
    }

    #[test]
    fn every_kind_has_a_name_of_its_own() {
        let mut names: Vec<&str> = ProKind::ALL.into_iter().map(ProKind::name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), ProKind::ALL.len());
    }
}
