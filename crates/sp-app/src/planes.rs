//! A copy that shows its screens through the display hardware's own planes: a box with no
//! window system (SoftPresenter Room on a Raspberry Pi, `softpresenter --screens-only` started
//! from the console or by systemd, with no compositor).
//!
//! The window library can't start there, so two things it does are done here:
//! - **The loop** ([`Loop`]): the app's passes (`host`) run from a channel that the other
//!   threads wake, sleeping until an event comes or the time the last pass set.
//! - **The displays** ([`Planes`]): the displays connected to the graphics card are the box's
//!   displays, and each screen placed on one is given it (`sp_kms`), which the screens' thread
//!   then shows on (`output/planes.rs`). A display plugged in or out is said by the kernel,
//!   which wakes the loop: nothing looks at the displays on a clock.
//!
//! A screen switched off stays on its display, black: letting the display go would take its
//! signal away, and the TV would say so.
//!
//! Chosen as the app starts ([`wanted`]): a screens-only copy that isn't quiet, with no
//! Wayland or X11 display to connect to. Any other copy is run by the window library, as
//! before, and so is this one when the card can't be taken (another program is drawing on it).

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, TryLockError};
use std::task::Poll;
use std::time::{Duration, Instant};

use sp_kms::plan::LOOK_SOON;
use sp_model::Uuid;
use winit::event::StartCause;
use winit::event_loop::{ActiveEventLoop, ControlFlow};

use crate::displays::{self, DisplayInfo};
use crate::host::{Host, LoopWaker};
use crate::output::{OutputHandle, OutputMsg};
use crate::{App, AppEvent, applog, media, testing_aids};

/// Whether this copy shows its screens on planes. `SOFTPRESENTER_PLANES=on` asks for them
/// under a window system too (a screens-only copy's, which then must not be drawing on the
/// card), and `=off` for windows whatever is found.
pub(crate) fn wanted(screens_only: bool, quiet: bool) -> bool {
    let set = |name: &str| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    match testing_aids::any_copy_var("SOFTPRESENTER_PLANES").as_deref().map(str::trim) {
        Some("off") => false,
        Some("on") => screens_only,
        _ => screens_only && !quiet && !set("WAYLAND_DISPLAY") && !set("DISPLAY"),
    }
}

/// The displays connected to the card, as last found, and whether the app has yet to hear.
type Found = Arc<Mutex<(Vec<sp_kms::Display>, bool)>>;

/// How many of the card's buffers videos' pictures are read into: one being read into, two
/// waiting for the display (`sp_kms::VideoTap`), the one on the display, the one that was
/// until the display says it has changed, the one the screens' thread took last, and one to
/// spare. And three for a second video that plays hidden meanwhile (the one behind the slide
/// while an announcement's video stands in for it, `Output::told_show`): the one it is read
/// into, its newest and the one before, which nothing takes.
const VIDEO_ROOMS: usize = 10;

/// The card's memory for videos' pictures: FFmpeg's bytes are read straight into a buffer a
/// display then shows as it is, on a plane below the slide's (`output/planes.rs`). Made once,
/// when the first screen is put on a display, and used for every video until the app ends.
pub(crate) struct VideoRooms {
    shelf: sp_kms::plan::Shelf<Box<dyn sp_video::LentRoom>>,
    buffers: Vec<sp_kms::VideoBuffer>,
    /// Which of them hold a picture in three planes, not two, as whoever last read one into
    /// each said (`sp_video::LentRoom::holds_three_planes`): the screen that shows a buffer
    /// reads its picture so.
    three: Arc<[AtomicBool]>,
    /// The card's planes show a picture in three planes too (`sp_kms::Card::shows_three_planes`).
    takes_three: bool,
    /// How many bytes each holds.
    len: usize,
    /// The card, for the pictures of its own H.264 decoder (rooms from [`DECODED`]).
    card: sp_kms::Card,
}

/// Rooms numbered from here are pictures of the computer's own H.264 decoder: its buffer
/// `number - DECODED` among the card's decoder buffers (see [`Decoders`]).
const DECODED: usize = 1 << 16;

static VIDEO: OnceLock<Option<VideoRooms>> = OnceLock::new();

/// The card's memory for videos' pictures, once a screen is on a display and it could be made.
pub(crate) fn video_rooms() -> Option<&'static VideoRooms> {
    VIDEO.get()?.as_ref()
}

/// Whether a video that starts now would be shown from the card's memory by a screen, as the
/// screens' thread last saw it (`Output::say_video_road`): one that fills the slide, and one
/// fitted inside it. Until that thread has said, it would.
static VIDEO_ROAD: [AtomicBool; 2] = [AtomicBool::new(true), AtomicBool::new(true)];

/// Says whether a video that starts now would be shown from the card's memory by any screen:
/// `filling` for one that fills the slide, `fitted` for one fitted inside it. True when
/// either is news.
pub(crate) fn say_video_road(filling: bool, fitted: bool) -> bool {
    let was_filling = VIDEO_ROAD[0].swap(filling, Ordering::Relaxed);
    let was_fitted = VIDEO_ROAD[1].swap(fitted, Ordering::Relaxed);
    (was_filling, was_fitted) != (filling, fitted)
}

/// Whether a video that starts alone on the Announcements layer now would be shown on the
/// displays' video planes, as the screens' thread last saw it (`Output::say_video_road`).
static ANNOUNCED_ROAD: AtomicBool = AtomicBool::new(false);

/// Says whether a video that starts alone on the Announcements layer now would be shown on the
/// displays' video planes. True when that is news.
pub(crate) fn say_announcement_road(onto_planes: bool) -> bool {
    ANNOUNCED_ROAD.swap(onto_planes, Ordering::Relaxed) != onto_planes
}

/// Whether a video that starts alone on the Announcements layer now is to be read into the
/// card's memory: the screens would show it on their displays' video planes.
pub(crate) fn announcement_onto_planes() -> bool {
    video_rooms().is_some() && ANNOUNCED_ROAD.load(Ordering::Relaxed)
}

/// Whether a screen or an output shows the Announcements layer at all, as the screens' thread
/// last saw it; and whether the app has the layer's video open a second time, to lend its
/// pictures the other way (`App::tick_announcement_relend`).
static ANNOUNCED_SEEN: AtomicBool = AtomicBool::new(true);
/// (Kept as the time until which it is so, in milliseconds since [`relend_clock`] began: the
/// app says it again at each look, so it ends by itself when the layer's item goes.)
static RELENDING: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn relend_clock() -> u64 {
    static BEGAN: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    BEGAN.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

pub(crate) fn say_announcement_seen(seen: bool) {
    ANNOUNCED_SEEN.store(seen, Ordering::Relaxed);
}

/// Whether a video on the Announcements layer is seen anywhere: one that is not is left to
/// lend its pictures as it does.
pub(crate) fn announcement_seen() -> bool {
    ANNOUNCED_SEEN.load(Ordering::Relaxed)
}

pub(crate) fn say_relending(relending: bool) {
    RELENDING.store(if relending { relend_clock() + 1000 } else { 0 }, Ordering::Relaxed);
}

pub(crate) fn relending() -> bool {
    relend_clock() < RELENDING.load(Ordering::Relaxed)
}

/// Whether a video fitted so, starting now, is to be read into the card's memory: there is
/// such memory, and a screen would show the video from it. A video no screen would show so
/// (it would lie over a picture or a colour, or the screens are sent straight or keyed from
/// their painted pictures) is
/// better asked of FFmpeg as ready pixels, which the painter draws from as they are.
pub(crate) fn video_onto_planes(fit: sp_model::ImageFit) -> bool {
    let fitted = usize::from(matches!(fit, sp_model::ImageFit::Fit));
    video_rooms().is_some() && VIDEO_ROAD[fitted].load(Ordering::Relaxed)
}

impl VideoRooms {
    /// What a screen is told of the room of a number to show its picture: which buffer it is,
    /// and where the screen says that it shows it.
    pub(crate) fn shown(&self, number: usize) -> Option<(sp_kms::VideoBuffer, &Arc<sp_kms::plan::Shown>)> {
        if let Some(slot) = number.checked_sub(DECODED) {
            return Some((self.card.chip_buffer(slot)?, self.card.chip_shown()));
        }
        let three = self.three.get(number)?.load(Ordering::Relaxed);
        Some((self.buffers.get(number)?.in_three_planes(three), self.shelf.shown()))
    }

    /// Lets the card's framebuffers of decoders' pictures go that nothing keeps any longer:
    /// for whoever stopped holding one.
    pub(crate) fn sweep(&self) {
        self.card.chip_sweep();
    }
}

/// Where videos' players put their pictures out for the screens on planes, each screen's own
/// ([`Planes::sync`] adds them; one whose screen is gone is dropped when next tried).
static TAPS: Mutex<Vec<sp_kms::VideoTap>> = Mutex::new(Vec::new());

/// Puts each picture a video's player reads or decodes into the display's memory out to the
/// screens' displays as it is due, on the player's own thread (`sp_video::PictureSink`): a
/// screen that shows the video on its plane shows the picture at its display's next refresh,
/// whatever the screens' thread is doing.
struct ToDisplays(&'static VideoRooms);

/// What the first of these screens that shows the video `feed` by itself says of it
/// (`sp_kms::VideoTap::shown`). For the sound card's thread, which plays all other sound too, so
/// it never waits: while another thread has the screens, or the one asked, the answer is "not
/// yet" (`None`), and it asks again with its next block. A player's thread has both while it
/// hands a picture to the graphics driver ([`ToDisplays::put_out`]).
pub(crate) fn shown_by(taps: &Mutex<Vec<sp_kms::VideoTap>>, feed: u64) -> Option<Option<(Instant, Duration)>> {
    let taps = match taps.try_lock() {
        Ok(taps) => taps,
        Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Err(TryLockError::WouldBlock) => return None,
    };
    for tap in taps.iter() {
        match tap.shown(feed) {
            Poll::Ready(None) => {}
            Poll::Ready(shown) => return shown,
            // (Not the next one's answer: which screen the sound goes by would then depend on
            // which was busy.)
            Poll::Pending => return None,
        }
    }
    None
}

impl sp_video::PictureSink for ToDisplays {
    fn put_out(&self, feed: u64, room: usize, size: (u32, u32), due: Instant) -> bool {
        let Some((buffer, shown)) = self.0.shown(room) else { return false };
        let mut taps = TAPS.lock().unwrap_or_else(PoisonError::into_inner);
        let mut taken = false;
        taps.retain(|tap| {
            let took = tap.picture(buffer, shown, size, feed, due);
            taken |= took == Some(true);
            took.is_some()
        });
        taken
    }

    fn shown(&self, feed: u64) -> Option<Option<sp_video::Refreshes>> {
        Some(shown_by(&TAPS, feed)?.map(|(last, period)| {
            let lead = std::time::Duration::from_secs_f64(sp_kms::plan::Lead::first(period.as_secs_f64()));
            sp_video::Refreshes { last, period, lead }
        }))
    }
}

/// The computer's own H.264 decoder (a Raspberry Pi 4's), for the videos whose pictures a
/// display shows from its own memory: each picture is decoded into a buffer the display shows
/// as it is (`sp_video::decode_on_chip_with`).
struct Decoders(sp_kms::Card);

impl sp_video::ChipDecoders for Decoders {
    fn open(&self) -> std::io::Result<Box<dyn sp_video::ChipDecoder>> {
        Ok(Box::new(Decoder(sp_kms::ChipDecoder::open(&self.0)?)))
    }
    fn stopped(&self) -> Option<String> {
        if sp_kms::chip_decoder_answers() {
            return None;
        }
        sp_kms::chip_decoder_state().3
    }
}

struct Decoder(sp_kms::ChipDecoder);

impl sp_video::ChipDecoder for Decoder {
    fn feed(&mut self, unit: &[u8], micros: i64) -> std::io::Result<bool> {
        self.0.feed(unit, micros)
    }
    fn finish(&mut self) -> std::io::Result<()> {
        self.0.finish()
    }
    fn wait(&mut self, most: std::time::Duration) -> std::io::Result<()> {
        self.0.wait(most)
    }
    fn picture(&mut self) -> std::io::Result<Option<sp_video::ChipPicture>> {
        let Some(picture) = self.0.picture()? else { return Ok(None) };
        let (micros, layout) = (picture.micros, picture.layout);
        Ok(Some(sp_video::ChipPicture {
            room: Box::new(DecodedRoom(picture)),
            micros,
            width: layout.size.0,
            height: layout.size.1,
            chroma_at: layout.chroma_at,
            packed: false,
        }))
    }
    fn ended(&self) -> bool {
        self.0.ended()
    }
    fn queued(&self) -> Option<(usize, usize)> {
        Some(self.0.queued())
    }
    fn again(&mut self) -> std::io::Result<()> {
        let took = self.0.again()?;
        if took >= std::time::Duration::from_millis(100) {
            let words = format!(
                "The computer's own H.264 decoder took {:.0} ms to be made ready for another place in its video",
                took.as_secs_f64() * 1000.0
            );
            crate::applog::event("video", &words);
        }
        Ok(())
    }
}

struct DecodedRoom(sp_kms::ChipPicture);

impl sp_video::LentRoom for DecodedRoom {
    fn bytes(&self) -> &[u8] {
        self.0.bytes()
    }
    fn bytes_mut(&mut self) -> &mut [u8] {
        self.0.bytes_mut()
    }
    fn number(&self) -> usize {
        DECODED + self.0.slot()
    }
    fn unpack(&self, into: &mut Vec<u8>) -> bool {
        self.0.unpack(into)
    }
    fn line(&self, y: u32, luma: &mut [u8], pairs: &mut [u8]) -> bool {
        self.0.line(y, luma, pairs)
    }
}

/// The computer's own HEVC decoder (a Raspberry Pi 5's and 4's), as [`Decoders`] is its H.264
/// one: each picture is decoded into a buffer the display shows as it is, packed the decoder's
/// way (`sp_video::decode_hevc_on_chip_with`).
struct HevcDecoders(sp_kms::Card);

impl sp_video::ChipDecoders for HevcDecoders {
    fn open(&self) -> std::io::Result<Box<dyn sp_video::ChipDecoder>> {
        Ok(Box::new(HevcDecoder(sp_kms::HevcDecoder::open(&self.0)?)))
    }
    fn stopped(&self) -> Option<String> {
        sp_kms::hevc_decoder_stopped()
    }
}

struct HevcDecoder(sp_kms::HevcDecoder);

impl sp_video::ChipDecoder for HevcDecoder {
    fn feed(&mut self, unit: &[u8], micros: i64) -> std::io::Result<bool> {
        self.0.feed(unit, micros)
    }
    fn finish(&mut self) -> std::io::Result<()> {
        self.0.finish()
    }
    fn wait(&mut self, most: std::time::Duration) -> std::io::Result<()> {
        self.0.wait(most)
    }
    fn picture(&mut self) -> std::io::Result<Option<sp_video::ChipPicture>> {
        let Some(picture) = self.0.picture()? else { return Ok(None) };
        let (micros, layout) = (picture.micros, picture.layout);
        Ok(Some(sp_video::ChipPicture {
            room: Box::new(DecodedRoom(picture)),
            micros,
            width: layout.size.0,
            height: layout.size.1,
            chroma_at: layout.chroma_at,
            packed: layout.columns.is_some(),
        }))
    }
    fn ended(&self) -> bool {
        self.0.ended()
    }
    fn queued(&self) -> Option<(usize, usize)> {
        Some(self.0.queued())
    }
    fn again(&mut self) -> std::io::Result<()> {
        self.0.again().map(|_| ())
    }
}

/// One of the card's buffers for a video's picture, and where it is said how the picture in
/// each is laid out (`VideoRooms::three`).
struct VideoRoom(sp_kms::Room, Arc<[AtomicBool]>);

impl sp_video::LentRoom for VideoRoom {
    fn bytes(&self) -> &[u8] {
        self.0.bytes()
    }
    fn bytes_mut(&mut self) -> &mut [u8] {
        self.0.bytes_mut()
    }
    fn number(&self) -> usize {
        self.0.buffer().index()
    }
    fn holds_three_planes(&mut self, three: bool) {
        if let Some(said) = self.1.get(self.0.buffer().index()) {
            said.store(three, Ordering::Relaxed);
        }
    }
}

impl sp_video::Lender for &'static VideoRooms {
    fn lend(&self, len: usize) -> Option<Box<dyn sp_video::LentRoom>> {
        if len > self.len { None } else { self.shelf.lend() }
    }
    fn take_back(&self, room: Box<dyn sp_video::LentRoom>) {
        self.shelf.give_back(room.number(), room);
    }
    fn takes_three_planes(&self) -> bool {
        self.takes_three
    }
}

/// What the screens' thread last found of each fill whose key leaves beside it (how far the
/// key's refreshes are from the fill's, and the commits the two took apart), for `sp screens`.
static PAIRS: Mutex<Vec<(Uuid, sp_kms::PairFacts)>> = Mutex::new(Vec::new());

/// Keeps what the screens' thread found of a fill and its key, for [`Planes::road`].
pub(crate) fn note_pair(fill: Uuid, facts: sp_kms::PairFacts) {
    let mut pairs = PAIRS.lock().unwrap_or_else(PoisonError::into_inner);
    pairs.retain(|(id, _)| *id != fill);
    pairs.push((fill, facts));
}

/// How a fill's and its key's outputs stand to each other, in words for `sp screens`.
fn pair_standing(fill: Uuid) -> String {
    let pairs = PAIRS.lock().unwrap_or_else(PoisonError::into_inner);
    let Some((_, facts)) = pairs.iter().find(|(id, _)| *id == fill) else { return String::new() };
    let phase = match facts.phase_us {
        Some(phase) => format!("the key's refreshes are {phase} µs after the fill's"),
        None => "how far the key's refreshes are from the fill's is not known".to_owned(),
    };
    let trouble = facts.trouble.as_ref().map(|trouble| format!("; {trouble}")).unwrap_or_default();
    format!("; {phase}; {} of {} commits were taken a refresh apart{trouble}", facts.apart, facts.commits)
}

/// A screen that fills a display: its place in the list of displays, the format its settings
/// choose for it, whose key it shows (an audience screen's `Look::key_of`), whether its
/// see-through pictures' colours are sent straight, and whether it is an audience screen.
pub(crate) struct Wanted<'a> {
    pub(crate) id: Uuid,
    pub(crate) name: &'a str,
    pub(crate) index: usize,
    pub(crate) format: sp_kms::plan::Format,
    pub(crate) key_of: Option<Uuid>,
    pub(crate) straight: bool,
    pub(crate) audience: bool,
}

/// Which of the screens that fill displays the sound goes out with (its place among them), each
/// given as whether it is a key and whether it is an audience screen: the first that is no key,
/// an audience screen before a stage screen. A key's display never carries the sound: with a
/// fill on one HDMI output and its key on the other, it goes with the fill.
fn sound_with(screens: &[(bool, bool)]) -> Option<usize> {
    let first = |audience: bool| screens.iter().position(|&(key, is_audience)| !key && is_audience == audience);
    first(true).or_else(|| first(false))
}

/// Where the sound goes, in words for the log and `sp status`, with the name of the `screen` it
/// goes with when it goes out of that screen's display.
pub(crate) fn sound_words(way: &sp_video::sound::SoundWay, screen: Option<&str>) -> String {
    let goes = sound_goes(way, screen);
    match (&way.open, &way.device) {
        (Some((device, rate, channels)), _) => format!("{goes}; open on {device} at {rate} Hz, {channels} channels"),
        (None, Some(device)) => format!("{goes}; {device} when something plays"),
        (None, None) => goes,
    }
}

/// Where the sound goes, without what is open: for the log as it changes (an output open then
/// is still on the card it moves from).
pub(crate) fn sound_goes(way: &sp_video::sound::SoundWay, screen: Option<&str>) -> String {
    match (&way.display, &way.card, &way.named_by) {
        (_, _, Some(named)) => format!("ALSA's default, which {named} names"),
        (Some(display), Some(card), None) => {
            let with = screen.map(|name| format!(" with {name}")).unwrap_or_default();
            format!("out of {display}{with}, through its own sound card ({card})")
        }
        (Some(display), None, None) => format!("ALSA's default ({display} has no sound card known here)"),
        (None, _, None) if way.device.is_none() => {
            "nowhere: only keys are on displays, and a key's display never carries the sound".to_owned()
        }
        (None, _, None) => "ALSA's default (no screen fills a display)".to_owned(),
    }
}

/// The fills and their keys among screens that fill displays (each: its id, whose key it
/// shows, and its display), as places in that list: a key and the screen it is the key of, on
/// two displays, the fill no key itself. One key for a fill: the first.
fn pairs(screens: &[(Uuid, Option<Uuid>, usize)]) -> Vec<(usize, usize)> {
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for (key, &(id, key_of, display)) in screens.iter().enumerate() {
        let Some(of) = key_of.filter(|of| *of != id) else { continue };
        let fill = screens.iter().position(|&(fill, is_key, on)| fill == of && is_key.is_none() && on != display);
        if let Some(fill) = fill.filter(|fill| !pairs.iter().any(|(has, _)| has == fill)) {
            pairs.push((fill, key));
        }
    }
    pairs
}

/// A screen shown on a display; with `key`, its key's screen on another, both set in the same
/// commits, each output with so many planes.
struct OnDisplay {
    id: Uuid,
    display: sp_kms::Display,
    key: Option<(Uuid, sp_kms::Display)>,
    planes: usize,
}

/// A fill and its key that could not be set in the same commits, on these two displays, and
/// why: each is shown by itself, the key made from the fill's painted picture.
struct Unpaired {
    fill: Uuid,
    key: Uuid,
    displays: (sp_kms::Display, sp_kms::Display),
    why: String,
}

/// The graphics card's displays, and the screens shown on them.
pub(crate) struct Planes {
    card: sp_kms::Card,
    found: Found,
    /// Says when a display is plugged in or out, for as long as it is kept.
    _watch: Option<sp_kms::Watch>,
    /// The screens shown now, each with the display it was given.
    shown: Vec<OnDisplay>,
    unpaired: Vec<Unpaired>,
    /// The format chosen for each output, as the card was last told.
    formats: Vec<(String, sp_kms::plan::Format)>,
    /// The displays whose formats the log has listed.
    listed: Vec<String>,
    /// A display that could not be taken for a screen: said once while it lasts, and tried
    /// again (`not_taken`) until it is.
    trouble: applog::Lasting,
    not_taken: sp_kms::plan::NotTaken,
    /// The screens set to a window of their own, as last said: none is opened here.
    windowed: String,
    /// The display the sound was last said to follow (none: ALSA's default), whether only keys
    /// were on displays then (no card at all), and the screen it goes with; `None` before the
    /// first look.
    sound: Option<(Option<String>, bool, Option<Uuid>)>,
    /// The keys among the screens on displays, as last looked: their displays never carry the
    /// sound.
    keys: Vec<Uuid>,
}

impl Planes {
    /// Takes the graphics card. An error when there is none to take.
    pub(crate) fn open(waker: LoopWaker) -> std::io::Result<Planes> {
        let card = sp_kms::Card::open()?;
        let found: Found = Arc::new(Mutex::new((card.displays(true), true)));
        let watch = card.watch({
            let found = found.clone();
            move |displays| {
                *found.lock().unwrap_or_else(PoisonError::into_inner) = (displays, true);
                let _ = waker.send_event(AppEvent::DisplaysChanged);
            }
        });
        if let Err(e) = &watch {
            applog::problem("screens", &format!("A display plugged in from now on will not be seen ({e})."));
        }
        Ok(Planes {
            card,
            found,
            _watch: watch.ok(),
            shown: Vec::new(),
            unpaired: Vec::new(),
            formats: Vec::new(),
            listed: Vec::new(),
            trouble: applog::Lasting::default(),
            not_taken: sp_kms::plan::NotTaken::default(),
            windowed: String::new(),
            sound: None,
            keys: Vec::new(),
        })
    }

    /// Has videos' pictures read into the card's own memory from now on (see [`VideoRooms`]):
    /// called when the first screen is put on a display. The memory is of the largest picture
    /// a video is played as, whatever the display's size (the display scales it); where the
    /// card can't give it, pictures are read into ordinary memory and painted, as before.
    fn lend_video_rooms(&self) {
        let (w, h) = sp_video::LARGEST_PICTURE;
        VIDEO.get_or_init(|| match self.card.video_rooms((w, h), VIDEO_ROOMS) {
            Ok(rooms) => {
                let len = rooms.first().map_or(0, |room| room.bytes().len());
                let buffers = rooms.iter().map(sp_kms::Room::buffer).collect();
                let three: Arc<[AtomicBool]> = rooms.iter().map(|_| AtomicBool::new(false)).collect();
                let takes_three = self.card.shows_three_planes();
                let boxed: Vec<Box<dyn sp_video::LentRoom>> = rooms
                    .into_iter()
                    .map(|room| Box::new(VideoRoom(room, three.clone())) as Box<dyn sp_video::LentRoom>)
                    .collect();
                applog::event(
                    "screens",
                    &format!(
                        "Videos' pictures are read into the display's own memory from now on: {VIDEO_ROOMS} buffers \
                             for pictures of up to {w} x {h}, {} MB in all; {}",
                        (len * VIDEO_ROOMS) >> 20,
                        if takes_three {
                            "the display shows FFmpeg's own decoders' pictures as they are decoded (three planes)"
                        } else {
                            "the display takes pictures in two planes only (NV12)"
                        }
                    ),
                );
                Some(VideoRooms {
                    shelf: sp_kms::plan::Shelf::new(boxed),
                    buffers,
                    three,
                    takes_three,
                    len,
                    card: self.card.clone(),
                })
            }
            Err(e) => {
                applog::event(
                    "screens",
                    &format!("Videos' pictures are painted, not shown from the display's own memory ({e})."),
                );
                None
            }
        });
        if let Some(rooms) = video_rooms() {
            sp_video::lend_planes_from(Arc::new(rooms));
            sp_video::put_pictures_out_through(Arc::new(ToDisplays(rooms)));
            if let Some(path) = sp_kms::chip_decoder_path() {
                static SAID: std::sync::Once = std::sync::Once::new();
                SAID.call_once(|| {
                    sp_video::decode_on_chip_with(Arc::new(Decoders(rooms.card.clone())));
                    applog::event(
                        "screens",
                        &format!(
                            "H.264 videos are decoded by the computer's own decoder ({}) straight into the \
                             display's memory where they can be",
                            path.display()
                        ),
                    );
                });
            }
            if let Some((path, _)) = sp_kms::hevc_decoder_path() {
                static SAID: std::sync::Once = std::sync::Once::new();
                SAID.call_once(|| {
                    sp_video::decode_hevc_on_chip_with(Arc::new(HevcDecoders(rooms.card.clone())));
                    applog::event(
                        "screens",
                        &format!(
                            "HEVC videos are decoded by the computer's own decoder ({}) straight into the \
                             display's memory where they can be",
                            path.display()
                        ),
                    );
                });
            }
        }
    }

    /// Whether the displays have changed since this was last asked.
    pub(crate) fn take_changed(&self) -> bool {
        std::mem::take(&mut self.found.lock().unwrap_or_else(PoisonError::into_inner).1)
    }

    /// The displays as the app lists them: each under its monitor's own name where it gives
    /// one, with its connector's ("HDMI-A-1") as the name screens were saved under before;
    /// side by side in the card's order. None is the main one: nobody works at the box.
    pub(crate) fn displays(&self) -> Vec<DisplayInfo> {
        let monitors = displays::connected_monitors();
        let found = self.found.lock().unwrap_or_else(PoisonError::into_inner);
        let mut list: Vec<DisplayInfo> = Vec::new();
        let mut x = 0;
        for (index, display) in found.0.iter().enumerate() {
            let own = displays::own_name(&monitors, &display.name);
            let name = displays::listed_name(own, &display.name, &list);
            let (w, h) = (display.w, display.h);
            list.push(DisplayInfo { index, name, old_name: display.name.clone(), main: false, x, y: 0, w, h });
            x += w as i32;
        }
        list
    }

    /// Says, once while it is so, which screens would be in a window of their own (`windowed`,
    /// their names: set to one, or with no display to fill): with no window system there is
    /// none to open, and they are not shown.
    pub(crate) fn say_windowed<'a>(&mut self, mut windowed: impl Iterator<Item = &'a str>) {
        let Some(first) = windowed.next() else {
            self.windowed.clear();
            return;
        };
        let names = windowed.fold(first.to_owned(), |names, name| names + ", " + name);
        if names != self.windowed {
            let said = format!(
                "{names}: not shown. There is no display for it to fill, and no window system to open a window in."
            );
            applog::problem("screens", &said);
            self.windowed = names;
        }
    }

    /// How a screen is shown through the planes, for `sp screens`: its display's mode, and
    /// for a fill or a key whether the two are set in the same commits, or why not. `None` for
    /// a screen that is on no display here.
    pub(crate) fn road(&self, id: Uuid) -> Option<String> {
        let mode = |display: &sp_kms::Display| {
            let asked = display.format.name().filter(|_| !display.as_asked);
            let not_offered = asked.map(|name| format!(" (it does not offer {name}, which was chosen)"));
            format!("{} at {}{}", display.name, display.mode_words(), not_offered.unwrap_or_default())
        };
        let apart = |why: &str| {
            format!("its key is made from the fill's painted picture and may leave a refresh apart, because {why}")
        };
        for on in &self.shown {
            let together = |planes: usize| match planes {
                3.. => "set in the same commit, three planes each".to_owned(),
                _ => format!(
                    "set in the same commit, {planes} plane each: this computer misses refreshes with more at this \
                     format, so a fade is painted"
                ),
            };
            if on.id == id {
                let unpaired = self.unpaired.iter().find(|pair| pair.fill == id || pair.key == id);
                return Some(match (&on.key, unpaired) {
                    (Some((_, key)), _) => {
                        format!(
                            "{}; its key leaves beside it on {}, {}{}",
                            mode(&on.display),
                            key.name,
                            together(on.planes),
                            pair_standing(on.id)
                        )
                    }
                    (None, Some(pair)) => format!("{}; {}", mode(&on.display), apart(&pair.why)),
                    (None, None) => mode(&on.display),
                });
            }
            if let Some((_, key)) = on.key.as_ref().filter(|(key, _)| *key == id) {
                return Some(format!(
                    "{}; beside its fill, {}{}",
                    mode(key),
                    together(on.planes),
                    pair_standing(on.id)
                ));
            }
        }
        None
    }

    /// Whether a screen's display carries the sound, for `sp screens`: for the screen the sound
    /// goes with, the ALSA device it opens and how it stands; for a key, that it never does.
    /// `None` for any other screen.
    pub(crate) fn sound_of(&self, id: Uuid) -> Option<(String, String)> {
        if self.keys.contains(&id) {
            return Some(("none".to_owned(), "no sound: a key's display never carries it".to_owned()));
        }
        let (_, _, with) = self.sound.as_ref()?;
        if *with != Some(id) {
            return None;
        }
        let way = sp_video::sound::sound_way();
        let words = match (&way.card, &way.named_by) {
            (_, Some(named)) => format!("its sound goes to ALSA's default, which {named} names"),
            (Some(card), None) => format!("the sound goes out with it, through its display's own sound card ({card})"),
            (None, None) => "its sound goes to ALSA's default: its display has no sound card known here".to_owned(),
        };
        Some((way.device.unwrap_or_else(|| "none".to_owned()), words))
    }

    /// The screen the sound goes with, as last looked.
    pub(crate) fn sound_screen(&self) -> Option<Uuid> {
        self.sound.as_ref().and_then(|(_, _, with)| *with)
    }

    /// Brings the displays in line with the screens that fill one (`wanted`): a screen whose
    /// display has gone or changed, or that fills none any more, is let go; one with none yet
    /// is given its display. Each display is driven at the format its screen chooses, a key's
    /// at its fill's. A fill and its key on two displays are opened as one
    /// (`sp_kms::Screen::open_pair`), so both change in the same commit; where that can't be,
    /// each is opened by itself and the reason kept for [`Planes::road`]. How soon the caller
    /// should look again, if it should: a screen was let go (its display is free once the
    /// screens' thread has let it go), a pair turned out to be two, or a display could not be
    /// taken, which nothing else would try again.
    pub(crate) fn sync(&mut self, wanted: &[Wanted<'_>], output: &OutputHandle) -> Option<Duration> {
        let mut found = self.found.lock().unwrap_or_else(PoisonError::into_inner);
        // The screens whose displays are there, and the fills and keys among them.
        let there: Vec<&Wanted<'_>> = wanted.iter().filter(|screen| found.0.get(screen.index).is_some()).collect();
        let listed: Vec<(Uuid, Option<Uuid>, usize)> =
            there.iter().map(|screen| (screen.id, screen.key_of, screen.index)).collect();
        let pairs = pairs(&listed);
        // Each display's format: its screen's, and a key's display its fill's.
        let formats: Vec<(String, sp_kms::plan::Format)> = there
            .iter()
            .enumerate()
            .map(|(at, screen)| {
                let of =
                    pairs.iter().find(|(_, key)| *key == at).map_or(screen.format, |(fill, _)| there[*fill].format);
                (found.0[screen.index].name.clone(), of)
            })
            .collect();
        if formats != self.formats {
            self.card.set_formats(formats.clone());
            self.formats = formats;
            found.0 = self.card.displays(false);
        }
        let display_of = |screen: &Wanted<'_>| found.0.get(screen.index);
        // A pair found to be two stays two while both are on the same displays at the same modes.
        self.unpaired.retain(|pair| {
            let on = |id: Uuid| there.iter().find(|screen| screen.id == id).and_then(|screen| display_of(screen));
            on(pair.fill) == Some(&pair.displays.0) && on(pair.key) == Some(&pair.displays.1)
        });
        let unpaired = |fill: Uuid, key: Uuid| self.unpaired.iter().any(|pair| pair.fill == fill && pair.key == key);
        let pairs: Vec<(usize, usize)> =
            pairs.into_iter().filter(|&(fill, key)| !unpaired(there[fill].id, there[key].id)).collect();
        // What should be shown: each screen with its key's, a paired key with its fill only.
        let should: Vec<(&Wanted<'_>, Option<&Wanted<'_>>)> = there
            .iter()
            .enumerate()
            .filter(|(at, _)| !pairs.iter().any(|(_, key)| key == at))
            .map(|(at, screen)| (*screen, pairs.iter().find(|(fill, _)| *fill == at).map(|&(_, key)| there[key])))
            .collect();
        // The sound goes out of the display of a fill (never its key's), or of the one screen.
        let roles: Vec<(bool, bool)> = there.iter().map(|screen| (screen.key_of.is_some(), screen.audience)).collect();
        let with = sound_with(&roles).map(|at| there[at]);
        // With only keys on displays, none: ALSA's default may be a key's card.
        let only_keys = with.is_none() && roles.iter().any(|&(key, _)| key);
        let sound =
            (with.and_then(display_of).map(|display| display.name.clone()), only_keys, with.map(|screen| screen.id));
        if self.sound.as_ref() != Some(&sound) {
            if self.sound.as_ref().map(|(display, only_keys, _)| (display, *only_keys)) != Some((&sound.0, sound.1))
                && let Some(way) = sp_video::sound::follow_display(sound.0.as_deref(), sound.1)
            {
                applog::event("audio", &format!("The sound goes {}", sound_goes(&way, with.map(|screen| screen.name))));
            }
            self.sound = Some(sound);
        }
        self.keys = there.iter().filter(|screen| screen.key_of.is_some()).map(|screen| screen.id).collect();
        let mut let_go = false;
        self.shown.retain(|on| {
            let keep = should.iter().any(|(screen, key)| {
                let same_key = match (key, &on.key) {
                    (Some(key), Some((id, display))) => key.id == *id && display_of(key) == Some(display),
                    (None, None) => true,
                    _ => false,
                };
                screen.id == on.id && display_of(screen) == Some(&on.display) && same_key
            });
            if !keep {
                output.send(OutputMsg::RemoveSurface(on.id));
                let with_key = on.key.as_ref().map(|(_, key)| format!(" and {}", key.name)).unwrap_or_default();
                applog::event("screens", &format!("{}{with_key} is let go", on.display.name));
                let_go = true;
            }
            keep
        });
        let connected: Vec<&str> = found.0.iter().map(|display| display.name.as_str()).collect();
        self.not_taken.only(&connected);
        let mut again = let_go.then_some(LOOK_SOON);
        let sooner =
            |again: &mut Option<Duration>, wait: Duration| *again = Some(again.map_or(wait, |set| set.min(wait)));
        for (screen, key) in should {
            let Some(display) = display_of(screen) else { continue };
            if self.shown.iter().any(|on| on.id == screen.id) {
                continue;
            }
            if !self.listed.contains(&display.name) {
                self.listed.push(display.name.clone());
                let offered = self.card.formats_of(display).join(", ");
                applog::event("screens", &format!("{} offers these formats: {offered}", display.name));
            }
            // With its key: both outputs in one, where they can be.
            let mut opened = None;
            if let Some((key, key_display)) = key.and_then(|key| Some((key, display_of(key)?))) {
                let together = if screen.straight {
                    Err("the fill's soft edges are sent straight, and the planes show a see-through picture \
                         premultiplied only (alpha=premultiplied)"
                        .to_owned())
                } else {
                    match sp_kms::Screen::open_pair(&self.card, display, key_display) {
                        Ok(pair) => Ok(pair),
                        // A display a screen was let go from a moment ago is free once the
                        // screens' thread has let it go: the two are tried again then.
                        Err(e) if e.kind() == std::io::ErrorKind::ResourceBusy => {
                            let (wait, say) = self.not_taken.again(&display.name, true);
                            sooner(&mut again, wait);
                            let message = format!(
                                "{} and its key {}: {} and {} could not be taken together: {e}",
                                screen.name, key.name, display.name, key_display.name
                            );
                            if say && self.trouble.is_news(&message) {
                                applog::problem("screens", &message);
                            }
                            continue;
                        }
                        Err(e) => Err(e.to_string()),
                    }
                };
                match together {
                    Ok(pair) => {
                        let planes = pair.pair().map_or(0, |facts| facts.planes);
                        applog::event(
                            "screens",
                            &format!(
                                "{} and its key {}: on {} and {} through their planes, set in the same commits, {} \
                                 plane(s) each, {}",
                                screen.name,
                                key.name,
                                display.name,
                                key_display.name,
                                planes,
                                display.mode_words()
                            ),
                        );
                        opened = Some((pair, Some((key.id, key_display.clone())), planes));
                    }
                    Err(why) => {
                        applog::event(
                            "screens",
                            &format!(
                                "{} and its key {} are shown by themselves, the key made from the fill's painted \
                                 picture: {why}",
                                screen.name, key.name
                            ),
                        );
                        let displays = (display.clone(), key_display.clone());
                        self.unpaired.push(Unpaired { fill: screen.id, key: key.id, displays, why });
                        // (The key is opened by itself at the next look.)
                        sooner(&mut again, LOOK_SOON);
                    }
                }
            }
            let opened = match opened {
                Some(opened) => Ok(opened),
                None => sp_kms::Screen::open(&self.card, display).map(|alone| (alone, None, 3)),
            };
            match opened {
                Ok((opened, key, planes)) => {
                    TAPS.lock().unwrap_or_else(PoisonError::into_inner).push(opened.tap());
                    self.lend_video_rooms();
                    media::note_screen(display.w, display.h);
                    let not_offered = display.format.name().filter(|_| !display.as_asked).map(|name| {
                        format!(" (it does not offer {name}, which was chosen: it is driven at its usual format)")
                    });
                    applog::event(
                        "screens",
                        &format!(
                            "{}: on {} through its planes, {}{}",
                            screen.name,
                            display.name,
                            display.mode_words(),
                            not_offered.unwrap_or_default()
                        ),
                    );
                    let name = screen.name.to_owned();
                    output.send(OutputMsg::AddPlanes { id: screen.id, name, screen: Box::new(opened) });
                    self.shown.push(OnDisplay { id: screen.id, display: display.clone(), key, planes });
                    let times = self.not_taken.taken(&display.name);
                    if self.trouble.over().is_some() {
                        applog::event("screens", &format!("{} was taken, after {times} tries", display.name));
                    }
                }
                Err(e) => {
                    let busy = e.kind() == std::io::ErrorKind::ResourceBusy;
                    let (wait, say) = self.not_taken.again(&display.name, busy);
                    sooner(&mut again, wait);
                    let message = format!("{}: {} could not be taken: {e}", screen.name, display.name);
                    if say && self.trouble.is_news(&message) {
                        applog::problem("screens", &message);
                    }
                }
            }
        }
        again
    }
}

/// The app's loop where the window library runs none.
pub(crate) struct Loop {
    events: Receiver<AppEvent>,
    exit: Cell<bool>,
    flow: Cell<ControlFlow>,
}

impl Host for Loop {
    fn exit(&self) {
        self.exit.set(true);
    }

    fn set_control_flow(&self, flow: ControlFlow) {
        self.flow.set(flow);
    }

    fn windows(&self) -> Option<&ActiveEventLoop> {
        None
    }
}

impl Loop {
    /// The loop, and what wakes it from other threads.
    pub(crate) fn new() -> (Loop, LoopWaker) {
        let (wake, events) = channel();
        (Loop { events, exit: Cell::new(false), flow: Cell::new(ControlFlow::Wait) }, LoopWaker::Channel(wake))
    }

    /// Runs the app until it asks to end, in the window library's order: what woke the loop,
    /// the events that came, then the pass that says how long to sleep.
    pub(crate) fn run(self, app: &mut App) {
        app.woke(StartCause::Init);
        app.started(&self);
        loop {
            app.pass(&self);
            if self.exit.get() {
                break;
            }
            let start = Instant::now();
            let (flow, until) = match self.flow.get() {
                ControlFlow::WaitUntil(at) => (ControlFlow::WaitUntil(at), Some(at)),
                flow => (flow, None),
            };
            // (Every other thread's waker gone is the app closing: looked at as a time come.)
            let event = match flow {
                ControlFlow::Poll => self.events.try_recv().ok(),
                ControlFlow::Wait => self.events.recv().ok(),
                ControlFlow::WaitUntil(at) => self.events.recv_timeout(at.saturating_duration_since(start)).ok(),
            };
            app.woke(match (&event, until) {
                (Some(_), requested_resume) => StartCause::WaitCancelled { start, requested_resume },
                (None, Some(requested_resume)) => StartCause::ResumeTimeReached { start, requested_resume },
                (None, None) => StartCause::Poll,
            });
            let mut next = event;
            while let Some(event) = next {
                app.event(&self, event);
                next = if self.exit.get() { None } else { self.events.try_recv().ok() };
            }
        }
        app.leaving();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_goes_with_its_fill_when_both_fill_displays() {
        let ids: Vec<Uuid> = (0..4).map(|_| Uuid::new_v4()).collect();
        let (stream, key, stage, other) = (ids[0], ids[1], ids[2], ids[3]);
        // A stream screen on the first display and its key on the second: one pair.
        assert_eq!(pairs(&[(stream, None, 0), (key, Some(stream), 1)]), [(0, 1)]);
        // In whichever order they are listed.
        assert_eq!(pairs(&[(key, Some(stream), 1), (stream, None, 0)]), [(1, 0)]);
        // A key whose fill fills no display, or is a key itself, or is itself: no pair.
        assert_eq!(pairs(&[(key, Some(stream), 1), (stage, None, 0)]), []);
        assert_eq!(pairs(&[(stream, Some(other), 0), (key, Some(stream), 1)]), []);
        assert_eq!(pairs(&[(key, Some(key), 1)]), []);
        // Both on one display is no pair of outputs; a fill has one key beside it, the first.
        assert_eq!(pairs(&[(stream, None, 0), (key, Some(stream), 0)]), []);
        assert_eq!(pairs(&[(stream, None, 0), (key, Some(stream), 1), (other, Some(stream), 2)]), [(0, 1)]);
    }

    /// The sound goes with the fill, never its key, in whichever order they are listed; with
    /// the one screen there is; with an audience screen before a stage screen.
    #[test]
    fn the_sound_goes_with_a_fill_never_its_key() {
        // (Each screen: whether it is a key, whether it is an audience screen.)
        let (fill, key, stage) = ((false, true), (true, true), (false, false));
        assert_eq!(sound_with(&[fill, key]), Some(0));
        assert_eq!(sound_with(&[key, fill]), Some(1));
        assert_eq!(sound_with(&[fill]), Some(0), "any single screen");
        assert_eq!(sound_with(&[stage]), Some(0), "a stage screen alone too");
        assert_eq!(sound_with(&[key]), None, "a key alone: none");
        assert_eq!(sound_with(&[stage, fill]), Some(1), "an audience screen first");
        assert_eq!(sound_with(&[stage, key, fill]), Some(2));
        assert_eq!(sound_with(&[fill, fill]), Some(0), "two audience screens: the first");
        assert_eq!(sound_with(&[]), None);
    }

    #[test]
    fn where_the_sound_goes_is_said_with_why_and_what_is_open() {
        let way = |display: Option<&str>, card: Option<&str>, named: Option<&str>, open: bool| {
            let device = card.map_or("default".to_owned(), |card| format!("sysdefault:CARD={card}"));
            sp_video::sound::SoundWay {
                display: display.map(str::to_owned),
                card: card.map(str::to_owned),
                named_by: named.map(str::to_owned),
                open: open.then(|| (device.clone(), 48_000, 2)),
                device: Some(device),
            }
        };
        assert_eq!(
            sound_words(&way(Some("HDMI-A-1"), Some("vc4hdmi0"), None, true), Some("Stream")),
            "out of HDMI-A-1 with Stream, through its own sound card (vc4hdmi0); open on sysdefault:CARD=vc4hdmi0 at \
             48000 Hz, 2 channels"
        );
        assert_eq!(
            sound_words(&way(Some("HDMI-A-2"), Some("vc4hdmi1"), None, false), None),
            "out of HDMI-A-2, through its own sound card (vc4hdmi1); sysdefault:CARD=vc4hdmi1 when something plays"
        );
        assert_eq!(
            sound_words(&way(Some("HDMI-A-2"), None, Some("ALSA_CARD=vc4hdmi0"), false), Some("Stream")),
            "ALSA's default, which ALSA_CARD=vc4hdmi0 names; default when something plays"
        );
        assert_eq!(
            sound_words(&way(Some("DSI-1"), None, None, false), Some("Stream")),
            "ALSA's default (DSI-1 has no sound card known here); default when something plays"
        );
        assert_eq!(
            sound_words(&way(None, None, None, false), Some("Stream")),
            "ALSA's default (no screen fills a display); default when something plays"
        );
        // As it changes, the log says where it goes, not the card an output is still open on.
        assert_eq!(
            sound_goes(&way(Some("HDMI-A-2"), Some("vc4hdmi1"), None, true), Some("Stream")),
            "out of HDMI-A-2 with Stream, through its own sound card (vc4hdmi1)"
        );
        let only_keys = sp_video::sound::SoundWay { device: None, ..way(None, None, None, false) };
        assert_eq!(
            sound_words(&only_keys, None),
            "nowhere: only keys are on displays, and a key's display never carries the sound"
        );
    }
}
