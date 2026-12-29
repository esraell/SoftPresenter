//! Videos inside a deck. One comes in as a video in a box of its own, where its still picture
//! stands in the file: copied straight from the zip to the Images folder, under a name of ours, and
//! taken only when this computer gives a picture of it. Otherwise the still picture comes in, and
//! the slide is marked.
//!
//! The zip is somebody else's. What an entry says of its size is a hint at the most, and what is
//! written is counted; what kind of video it is, its first bytes say, not its name. A video outside
//! the file is never looked for.

use std::io::{Read as _, Write as _};
use std::path::Path;

use sp_model::Uuid;

use super::*;

/// The largest video taken from a deck, and the largest all of a deck's are together.
const LARGEST: u64 = 1024 * 1024 * 1024;
const LARGEST_TOGETHER: u64 = 2 * LARGEST;
/// The most videos tried in one deck.
const MOST_TRIED: usize = 100;
/// What stays free on the disk beside them.
const LEFT_FREE: u64 = 512 * 1024 * 1024;
/// How much is written before it is asked again whether to stop, and whether the disk has room.
const PIECE: u64 = 1024 * 1024;

/// The videos of one deck, copied as its slides ask for them.
pub(crate) struct Videos<'a> {
    /// The deck, which was checked whole when its other parts were read.
    zip: &'a [u8],
    folder: &'a Path,
    /// Whether this computer plays a file.
    plays: &'a dyn Fn(&Path) -> bool,
    stop: &'a dyn Fn() -> bool,
    free: &'a dyn Fn(&Path) -> Option<u64>,
    /// The most bytes of one, and of all together.
    most: [u64; 2],
    written: Cell<u64>,
    /// The name each part was kept under; `None` for one that can't be.
    kept: RefCell<HashMap<String, Option<String>>>,
}

impl<'a> Videos<'a> {
    pub(crate) fn new(
        zip: &'a [u8],
        folder: &'a Path,
        plays: &'a dyn Fn(&Path) -> bool,
        stop: &'a dyn Fn() -> bool,
    ) -> Videos<'a> {
        Videos {
            zip,
            folder,
            plays,
            stop,
            free: &crate::pack::free_space,
            most: [LARGEST, LARGEST_TOGETHER],
            written: Cell::new(0),
            kept: RefCell::default(),
        }
    }

    /// Keeps the video of this part, once however many slides show it, and says its name.
    fn take(&self, part: &str) -> Option<String> {
        if let Some(known) = self.kept.borrow().get(part) {
            return known.clone();
        }
        if self.kept.borrow().len() >= MOST_TRIED {
            return None;
        }
        let kept = self.copy(part);
        self.kept.borrow_mut().insert(part.to_owned(), kept.clone());
        kept
    }

    fn copy(&self, part: &str) -> Option<String> {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(self.zip)).ok()?;
        let at = (0..zip.len()).find(|at| {
            zip.by_index_raw(*at).is_ok_and(|entry| {
                let plain = !entry.is_dir() && !entry.is_symlink() && !entry.encrypted();
                plain && sp_model::zip_entry_name(entry.name_raw()).to_ascii_lowercase() == part
            })
        })?;
        let mut entry = zip.by_index(at).ok()?;
        let mut piece = Vec::new();
        entry.by_ref().take(PIECE).read_to_end(&mut piece).ok()?;
        let name = format!("{}.{}", Uuid::new_v4(), ending_of(&piece)?);
        // (Under such a name the library's tidy clears it away, should the app end in the middle.)
        let half = self.folder.join(format!("{name}.part"));
        let whole = self.folder.join(&name);
        let came = self.write(&mut entry, piece, &half).is_some()
            && std::fs::rename(&half, &whole).is_ok()
            && (self.plays)(&whole)
            && !(self.stop)();
        if !came {
            for left in [&half, &whole] {
                let _ = std::fs::remove_file(left);
            }
        }
        came.then_some(name)
    }

    /// Writes an entry, of which `piece` was read, to a new file. `None` when it isn't all there.
    fn write(&self, entry: &mut impl std::io::Read, mut piece: Vec<u8>, into: &Path) -> Option<()> {
        let mut file = std::fs::File::create_new(into).ok()?;
        let mut size = 0_u64;
        while !piece.is_empty() {
            let more = piece.len() as u64;
            size += more;
            self.written.set(self.written.get() + more);
            let room = (self.free)(self.folder).is_none_or(|free| free >= more + LEFT_FREE);
            if (self.stop)() || !room || size > self.most[0] || self.written.get() > self.most[1] {
                return None;
            }
            file.write_all(&piece).ok()?;
            piece.clear();
            entry.by_ref().take(PIECE).read_to_end(&mut piece).ok()?;
        }
        file.sync_all().ok()
    }

    /// Deletes what was kept, for a deck that doesn't come in after all.
    pub(crate) fn delete(&self) {
        for name in self.kept.borrow_mut().drain().filter_map(|(_, name)| name) {
            let _ = std::fs::remove_file(self.folder.join(name));
        }
    }
}

/// The ending for a video that starts with these bytes; `None` for anything else.
fn ending_of(head: &[u8]) -> Option<&'static str> {
    let at = |from: usize| head.get(from..from + 4).unwrap_or_default();
    match (at(0), at(4), at(8)) {
        (_, b"ftyp", b"qt  ") => Some("mov"),
        // Sound alone, and pictures.
        (_, b"ftyp", b"M4A " | b"M4B " | b"M4P " | b"heic" | b"heix" | b"hevc" | b"mif1" | b"msf1" | b"avif") => None,
        (_, b"ftyp", _) => Some("mp4"),
        // QuickTime files of before there was such a mark.
        (_, b"moov" | b"mdat" | b"wide", _) => Some("mov"),
        (b"RIFF", _, b"AVI ") => Some("avi"),
        (b"\x30\x26\xb2\x75", b"\x8e\x66\xcf\x11", _) => Some("wmv"),
        (b"\x1a\x45\xdf\xa3", ..) => Some("mkv"),
        (b"\0\0\x01\xba" | b"\0\0\x01\xb3", ..) => Some("mpg"),
        _ => None,
    }
}

/// When a video starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Starts {
    /// As soon as its slide is up.
    WithSlide,
    /// At a click: on the slide, or on the video itself.
    AtClick,
    /// By itself, some time after the slide.
    Later,
}

/// What a video does at its end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Ends {
    /// It goes round until its slide goes.
    Round,
    /// It stays on its last picture.
    Stays,
    /// Anything else: a few rounds, back to its start, or gone.
    Otherwise,
}

/// What a deck says of how a video plays, against ours: it starts as soon as its slide is up,
/// goes round until the slide goes, and plays whole, in its box, as loud as every other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Plays {
    pub starts: Starts,
    pub ends: Ends,
    pub as_it_is: bool,
}

pub(super) fn is_video(media: Node) -> bool {
    matches!(media.tag_name().name(), "videoFile" | "quickTimeFile")
}

/// The sound or video a picture on a slide stands for.
pub(super) fn media_of<'a, 'b>(shape: Node<'a, 'b>) -> Option<Node<'a, 'b>> {
    let kinds = ["videoFile", "quickTimeFile", "audioFile", "wavAudioFile", "audioCd"];
    shape.descendants().find(|n| n.is_element() && kinds.contains(&n.tag_name().name()))
}

/// The part a video is in: the one newer programs name beside the older link to it, which can lead
/// out of the file (links that do aren't among a part's).
fn part_of(shape: Node, media: Node, rels: &Rels) -> Option<String> {
    let newer = shape.descendants().filter(|n| is(*n, "media")).find_map(|n| r_attr(n, "embed"));
    let part = |id: &str| rels.get(id).map(|(_, part)| part.clone());
    newer.and_then(part).or_else(|| part(r_attr(media, "link")?))
}

/// How the video of this shape plays, by the slide's timing.
pub(super) fn plays(shape: Node) -> Plays {
    let id = shape.descendants().find(|n| is(*n, "cNvPr")).and_then(|n| n.attribute("id"));
    let timing = shape.document().descendants().find(|n| is(*n, "timing"));
    let of_ours = |n: &Node| {
        n.descendants().find(|n| is(*n, "spTgt")).and_then(|target| target.attribute("spid")) == id && id.is_some()
    };
    let within = |name: &'static str| {
        timing.into_iter().flat_map(|t| t.descendants()).filter(move |n| is(*n, name)).filter(of_ours)
    };
    let video = within("video").next();
    let node = video.and_then(|video| child(video, "cMediaNode"));
    let time = node.and_then(|node| child(node, "cTn"));
    let ends = match time.and_then(|time| time.attribute("repeatCount")) {
        Some("indefinite") => Ends::Round,
        None | Some("1000") if node.is_none_or(|node| flag(node, "showWhenStopped") != Some(false)) => {
            // (Rewound: written as a hold that goes with the end.)
            if time.is_some_and(|time| time.attribute("fill") == Some("remove")) {
                Ends::Otherwise
            } else {
                Ends::Stays
            }
        }
        _ => Ends::Otherwise,
    };
    // (A step of the show that pauses or stops it, or starts it again.)
    let mut starts_it = 0;
    let halted = within("cmd").filter(|step| !by_the_video(*step)).any(|step| {
        starts_it += usize::from(starts_a_video(step));
        !starts_a_video(step) || starts_it > 1
    });
    let loud =
        node.and_then(|node| node.attribute("vol")).is_none_or(|vol| matches!(vol, "50000" | "80000" | "100000"));
    let quiet = node.is_some_and(|node| flag(node, "mute") == Some(true));
    let over_all = video.is_some_and(|video| flag(video, "fullScrn") == Some(true));
    let cut = shape
        .descendants()
        .filter(|n| is(*n, "trim") || is(*n, "fade"))
        .any(|n| n.attributes().any(|a| a.value().trim_start_matches(['0', '.']).chars().next().is_some()));
    Plays {
        starts: within("cmd").find_map(|step| start_of(step, waits_of)).unwrap_or(Starts::AtClick),
        ends: if halted { Ends::Otherwise } else { ends },
        as_it_is: loud && !quiet && !over_all && !cut,
    }
}

pub(super) fn starts_a_video(step: Node) -> bool {
    is(step, "cmd") && step.attribute("cmd").is_some_and(|cmd| cmd.starts_with("playFrom"))
}

/// What a part of the timing waits for before it begins.
#[derive(Clone, Copy)]
struct Waits {
    /// The slide's beginning.
    slide: bool,
    /// Some time.
    time: bool,
}

fn waits_of(time: Node) -> Waits {
    let conditions = || child(time, "stCondLst").into_iter().flat_map(|list| children(list, "cond"));
    let slide = conditions().any(|cond| cond.attribute("evt") == Some("onBegin"));
    // (The click a step waits for is written as a wait without an end.)
    let some_time = |cond: Node| !matches!(cond.attribute("delay"), None | Some("0" | "indefinite"));
    Waits { slide, time: !slide && conditions().any(some_time) }
}

/// When a step of the timing starts a video; `None` for a step that does something else. The first
/// of the slide's steps can begin with the slide; every other waits for a click.
fn start_of(step: Node, mut waits: impl FnMut(Node) -> Waits) -> Option<Starts> {
    if !starts_a_video(step) {
        return None;
    }
    let (mut with_slide, mut later) = (false, false);
    for time in step.ancestors().filter(|n| is(*n, "cTn")) {
        match time.attribute("nodeType") {
            Some("clickEffect" | "interactiveSeq") => return Some(Starts::AtClick),
            Some("mainSeq") => break,
            _ => {}
        }
        let waits = waits(time);
        with_slide |= waits.slide;
        later |= waits.time;
    }
    Some(match (with_slide, later) {
        (false, _) => Starts::AtClick,
        (true, true) => Starts::Later,
        (true, false) => Starts::WithSlide,
    })
}

/// Whether a step is done by a click on the video itself, not by one that goes on with the show.
fn by_the_video(step: Node) -> bool {
    step.ancestors().any(|n| is(n, "cTn") && n.attribute("nodeType") == Some("interactiveSeq"))
}

/// Whether the clicks this slide waits for are its videos' alone, one for each, and come in the order
/// the videos lie on it, which is the order ours come in.
///
/// Every step is held against the shapes and against what the steps around it wait for: both are looked
/// up, as a file may have as many of each as fit in a slide.
fn clicks_are_the_videos(slide: &Document) -> bool {
    let effects = slide.descendants().filter(|n| is(*n, "cTn") && n.attribute("nodeType") == Some("clickEffect"));
    let mut started = Vec::new();
    for effect in effects {
        let Some(step) = effect.descendants().find(|n| starts_a_video(*n)) else {
            // (Nearly every video in a file stands still and goes on at a click on it.)
            let pauses = |n: Node| is(n, "cmd") && n.attribute("cmd") == Some("togglePause");
            if by_the_video(effect) && effect.descendants().any(pauses) {
                continue;
            }
            return false;
        };
        started.push(step.descendants().find(|n| is(*n, "spTgt")).and_then(|target| target.attribute("spid")));
    }
    let mut on_slide: HashMap<Option<&str>, usize> = HashMap::new();
    for (place, shape) in slide.descendants().filter(|n| is(*n, "cNvPr")).enumerate() {
        on_slide.entry(shape.attribute("id")).or_insert(place);
    }
    let places: Option<Vec<usize>> = started.iter().map(|id| on_slide.get(id).copied()).collect();
    // (Every start that waits for a click has one of its own, and no video has two.)
    let mut known: HashMap<NodeId, Waits> = HashMap::new();
    let mut waits = |time: Node| *known.entry(time.id()).or_insert_with(|| waits_of(time));
    let waiting = slide.descendants().filter(|n| start_of(*n, &mut waits) == Some(Starts::AtClick)).count();
    waiting == started.len() && places.is_some_and(|places| places.is_sorted_by(|a, b| a < b))
}

impl SlideCx<'_, '_> {
    /// The box for a picture that stands for a video in the file, where that comes in, and when it
    /// starts. A slide it plays otherwise on than in the file is marked.
    pub(super) fn video_object(
        &mut self,
        shape: Node,
        parts: &Parts,
        name: &str,
        frame: SlideRect,
        how: Shown,
    ) -> Option<(Object, Starts)> {
        let media = media_of(shape).filter(|media| is_video(*media))?;
        // (A box shows the whole of a video, once.)
        if how.crop.and_then(only_cut).is_some() || how.repeated.is_some() || !self.reader.counts.goes_on() {
            return None;
        }
        let file = self.reader.videos?.take(&part_of(shape, media, parts.rels)?)?;
        let timing = shape.document().descendants().len();
        if !self.reader.counts.add(|now| &mut now.again, timing) {
            return None;
        }
        let plays = plays(shape);
        if plays.starts == Starts::Later || plays.ends == Ends::Otherwise {
            self.flag(t("notices.pptx.video_goes_round", "a video starts by itself and repeats"));
        }
        if !plays.as_it_is {
            self.flag(t("notices.pptx.video_whole", "a video plays whole, in its box and at the usual volume"));
        }
        let mut object = base_object(name, frame);
        object.kind = ObjectKind::image(file, None, ImageFit::Stretch);
        if let ObjectKind::Image { plays_once, .. } = &mut object.kind {
            *plays_once = plays.ends == Ends::Stays;
        }
        object.opacity = how.opacity;
        Some((object, plays.starts))
    }
}

impl SlideCx<'_, '_> {
    /// Whether the clicks of the slide this shape is on are its videos' alone ([`clicks_are_the_videos`]),
    /// worked out once for all of its videos.
    pub(super) fn clicks_are_videos(&mut self, shape: Node) -> bool {
        let slide = shape.document();
        let part = std::ptr::from_ref(slide).cast::<()>();
        if let Some(known) = self.video_clicks.get(&part) {
            return *known;
        }
        let alone =
            self.reader.counts.add(|now| &mut now.again, slide.descendants().len()) && clicks_are_the_videos(slide);
        // (A diagram's drawing is let go before the slide is, and another part may then lie in its place.)
        if !self.in_diagram {
            self.video_clicks.insert(part, alone);
        }
        alone
    }

    /// Whether a press of the slide's own order starts this shape's video, which then has its place in it
    /// ([`SlideCx::follow_clicks`]).
    pub(super) fn starts_in_order(&self, shape: Node) -> bool {
        let id = clicks::id_of(shape);
        let starts = |effect: &clicks::Effect| effect.does == clicks::Does::Starts && Some(effect.shape) == id;
        self.clicks.as_ref().is_some_and(|clicks| !clicks.cut_short && clicks.effects.iter().any(starts))
    }

    /// Lets a video wait for its click: its still picture lies in its place until then, and the
    /// video comes in over it. Without one it starts with the slide, which is marked.
    pub(super) fn start_at_a_click(
        &mut self,
        mut video: Object,
        still: Option<Kept>,
        still_shadow: bool,
        (alone, in_order): (bool, bool),
    ) -> Object {
        let Some((picture, _)) = still else {
            self.flag(t("notices.pptx.video_goes_round", "a video starts by itself and repeats"));
            return video;
        };
        if !alone && !in_order {
            self.flag(t("notices.pptx.animated", "what comes and goes by animation shows all at once"));
        }
        let mut under = video.clone();
        if let ObjectKind::Image { file, plays_once, .. } = &mut under.kind {
            (*file, *plays_once) = (picture, false);
        }
        self.put_shadowed(under, still_shadow);
        // (The shadow is the still's, which stays.)
        video.shadow = None;
        let at_click = sp_model::Build::of(sp_model::BuildEffect::Dissolve);
        video.build_in = Some(sp_model::Build { on_click: true, seconds: 0.0, ..at_click });
        video
    }
}

#[cfg(test)]
mod tests;
