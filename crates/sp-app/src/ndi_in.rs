//! Discovers NDI sources and shares one receiver per source across slide boxes, the Media
//! layer and visible media tiles. Each receiver publishes the newest frame for the screens and
//! hands thumbnail samples to a worker.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sp_model::{ObjectKind, ndi_short_name};

use crate::i18n::{t, tf, tn};

/// How long a source is given, from when it is first wanted, to show it is there before it is
/// called not sending.
const GRACE: Duration = Duration::from_secs(3);
/// How long the finder goes on looking after nothing needs it.
const FINDER_LINGER: Duration = Duration::from_secs(10);
const FIRST_PICTURE_LIMIT: Duration = Duration::from_secs(2);
pub const THUMBNAIL_EVERY: Duration = Duration::from_millis(250);
/// How often the window looks at the finder while only the media strip or a Source menu could
/// want a source, and nothing is received.
const IDLE_LOOK: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Thumbnail {
    wanted: AtomicBool,
    /// Nothing but a tile or a card shows its source: a picture is taken from its stream
    /// only as often as their thumbnails are, not each one that comes.
    only: AtomicBool,
    newest: Mutex<Option<sp_render::Picture>>,
}

type ThumbnailJob = (Arc<Thumbnail>, sp_render::Picture);

/// A picture's size, and how many a second (as a fraction) its sender says it sends.
type Shape = ((u32, u32), Option<(u32, u32)>);

/// What a source's stream says of itself as it comes in, written by its receiver.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Signal {
    /// The newest picture's size, and how many a second its sender says it sends.
    picture: Option<Shape>,
    /// The newest block of sound's channels and rate.
    sound: Option<(usize, u32)>,
    /// The loudest sample of the left and the right channel since they were last taken.
    peaks: [f32; 2],
}

/// A source on the Media layer as the box under the preview says it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stream {
    /// The picture's width and height.
    pub size: Option<(u32, u32)>,
    /// Pictures a second, as a fraction.
    pub rate: Option<(u32, u32)>,
    /// Pictures received and dropped since it was connected.
    pub pictures: Option<(u64, u64)>,
    /// The sound's channels and rate.
    pub sound: Option<(usize, u32)>,
}

/// The loudest sample of each of a block's first two channels (one channel is both).
fn peaks_of<'a>(mut channels: impl Iterator<Item = &'a [f32]>) -> [f32; 2] {
    let peak = |samples: &[f32]| samples.iter().fold(0.0f32, |peak, sample| peak.max(sample.abs()));
    let left = channels.next().map_or(0.0, peak);
    [left, channels.next().map_or(left, peak)]
}

/// Where a level is along a meter's bar, 0 to 1: decibels below full scale, from 60 below
/// (the bar's left end) to full scale (its right end). So the bar's fixed colours change at
/// 6 below (90% along) and 1 below (59/60).
pub fn meter_place(level: f32) -> f32 {
    if level <= 0.0 {
        return 0.0;
    }
    ((20.0 * level.log10() + METER_FLOOR_DB) / METER_FLOOR_DB).clamp(0.0, 1.0)
}

/// How far below full scale the left end of a meter's bar is, in decibels.
const METER_FLOOR_DB: f32 = 60.0;
/// How fast a meter's bar falls back, in parts of its width a second.
const METER_FALL: f32 = 0.7;

/// A meter's two bars as drawn: each rises at once to a louder level and falls back slowly.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Meter {
    pub bars: [f32; 2],
}

impl Meter {
    /// The bars after `peaks` came (the loudest samples since the last look, `since` ago).
    pub fn after(self, peaks: [f32; 2], since: Duration) -> Meter {
        let fallen = METER_FALL * since.as_secs_f32();
        Meter { bars: [0, 1].map(|at| meter_place(peaks[at]).max(self.bars[at] - fallen).max(0.0)) }
    }
}

/// What the inspector shows of NDI.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NdiView {
    /// The sources found, as NDI names them, without this app's own outputs.
    pub sources: Vec<String>,
    /// No NDI runtime was found on this computer.
    pub(crate) not_installed: bool,
    /// Why the finder could not run with the installed runtime.
    pub finder_failure: Option<String>,
    /// Discovery has had time to find sources after starting or looking again.
    pub looked: bool,
    /// The sources that are wanted and not sending.
    pub stopped: Vec<String>,
    /// Asked for by the Look again button; the app takes it.
    pub look_again: bool,
}

impl NdiView {
    /// No NDI runtime was found on this computer.
    pub fn not_installed(&self) -> bool {
        self.not_installed
    }

    pub fn unavailable(&self) -> bool {
        self.not_installed || self.finder_failure.is_some()
    }

    pub fn media_reason(&self, item: &sp_model::MediaItem) -> Option<&'static str> {
        item.ndi.as_ref()?;
        match item.ndi_source() {
            _ if self.not_installed => Some(t("media.ndi.not_installed", "NDI isn’t installed on this computer")),
            _ if self.finder_failure.is_some() => {
                Some(t("media.ndi.unavailable", "NDI can’t be used on this computer"))
            }
            None => Some(crate::video_inputs::none_chosen()),
            Some(source) if self.looked && !self.sources.iter().any(|name| name == source) => {
                Some(t("media.ndi.missing", "Not found on the network"))
            }
            Some(_) => None,
        }
    }

    pub fn is_stopped(&self, source: &str) -> bool {
        self.stopped.iter().any(|name| name == source)
    }
}

/// Keeps the previous Media layer until a newly chosen source has a picture or time is up.
#[derive(Default)]
pub struct MediaWait(Option<(String, crate::video_wait::FirstPicture)>);

impl MediaWait {
    pub fn select(&mut self, source: Option<&str>, now: Instant, notices: &mut crate::notices::Notices) {
        if self.0.as_ref().map(|(name, _)| name.as_str()) != source {
            if let Some((_, wait)) = self.0.take()
                && let Some(text) = wait.notice
            {
                notices.withdraw(&text);
            }
            self.0 =
                source.map(|name| (name.to_owned(), crate::video_wait::FirstPicture::new(now, FIRST_PICTURE_LIMIT)));
        }
    }

    pub fn keeps(&self) -> bool {
        self.0.as_ref().is_some_and(|(_, wait)| wait.keeps())
    }

    pub fn check(
        &mut self,
        now: Instant,
        ready: impl FnOnce(&str) -> bool,
        notices: &mut crate::notices::Notices,
    ) -> bool {
        use crate::video_wait::Change;

        let Some((source, wait)) = self.0.as_mut() else { return false };
        if !wait.keeps() && !wait.overdue() {
            return false;
        }
        match wait.look(ready(source), now) {
            Change::Nothing => return false,
            Change::GaveUp => {
                let text = tf(
                    "notices.ndi.no_picture",
                    "NDI {source} hasn’t sent a picture within two seconds, so the screens went on without it. It will show as soon as a picture arrives.",
                    &[("source", &crate::i18n::quoted(ndi_short_name(source)))],
                );
                notices.trouble(text.clone());
                wait.notice = Some(text);
            }
            Change::CameLate => {
                if let Some(text) = wait.notice.take() {
                    notices.withdraw(&text);
                }
            }
            Change::Came => {}
        }
        true
    }

    pub fn due(&self, now: Instant) -> Option<Instant> {
        // After the deadline, the usual receiver ticks check for a late picture.
        self.0.as_ref().filter(|(_, wait)| wait.keeps()).and_then(|(_, wait)| wait.due(now))
    }
}

/// The receiver only tries the lock, so a mute or source change never stalls capture.
type AudioSlot = Arc<Mutex<Option<crate::audio::live::Writer>>>;

/// One connection, which can be replaced without losing the source's picture or status.
struct Connection {
    incoming: sp_ndi::Incoming,
    active: Arc<Mutex<bool>>,
    audio: Option<AudioSlot>,
    /// Its pictures go to the source's [`LiveSource`], as a video's planes (`Way::planes`).
    planes: bool,
}

impl Drop for Connection {
    fn drop(&mut self) {
        if let Ok(mut active) = self.active.lock() {
            *active = false;
        }
    }
}

/// How a source is received: the light stream or the full one, and with its sound or not; and
/// whether its pictures go to the screens as a video's do (`planes`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Way {
    light: bool,
    sound: bool,
    /// The screens are on a display's planes (a box with no window system) and the source is
    /// the Media layer's alone, in no box: it is asked of NDI as it is sent (4:2:2), each picture
    /// turned into a video's two planes straight into the display's own memory
    /// ([`LiveSource`]), and the screens show it as a playing video, on a plane of its own
    /// under the slide. Everywhere else (a window, a box on a slide, a tile), pictures are RGBA
    /// as before.
    planes: bool,
}

impl Way {
    /// Every full stream comes with its sound, whatever shows it: a source going on or off the
    /// Media layer (live, held, next in a playlist) while a box shows it is then never connected
    /// again, which would freeze its picture in the box and on the screens. Only the Media
    /// layer's, live and unmuted, is heard (`Inputs::sync_sound`). The light stream a tile (and
    /// boxes that all ask for it) takes has no sound.
    fn of(light: bool) -> Way {
        Way { light, sound: !light, planes: false }
    }

    /// As [`Way::of`], with its pictures as a video's planes where `planes` (`Way::planes`):
    /// only ever a full stream.
    fn on_planes(light: bool, planes: bool) -> Way {
        Way { planes: planes && !light, ..Way::of(light) }
    }
}

/// A source's pictures as a video's two planes, for the screens to take as a playing video's
/// (`Way::planes`): kept for the source whatever it is connected as, so connecting again is the
/// same video to the screens.
#[derive(Default)]
struct LiveSource {
    frames: sp_video::LiveFrames,
    /// The newest picture came as planes (a source with alpha comes as RGBA, painted as before).
    now: AtomicBool,
}

/// The Media layer's NDI sources: live, held while the next one's first picture comes, and next
/// in a playing media playlist.
type MediaSources<'a> = (Option<&'a str>, Option<&'a str>, Option<&'a str>);

/// One source being received.
struct Receiving {
    source: String,
    light: bool,
    connection: Option<Connection>,
    thumbnail: Arc<Thumbnail>,
    signal: Arc<Mutex<Signal>>,
    since: Instant,
    /// A picture has come since it started.
    had_picture: bool,
    /// A picture has come over the full stream as it is connected now: the screens can show it
    /// (not a tile's light picture, kept from before it was connected again at full quality).
    full_picture: bool,
    /// The operator has been told it stopped, and it hasn't come back.
    told: bool,
    /// Its pictures as a video's planes, while it is received so (`Way::planes`).
    live: Arc<LiveSource>,
}

impl Receiving {
    /// Connects it again `way`, by `connect`. The old connection goes first: a picture its
    /// receiver is publishing now is in before a tile's light picture is let go
    /// (`lets_light_picture_go`), so it can't come back. No picture has come over the new one.
    fn connect_again(&mut self, way: Way, in_a_box: bool, now: Instant, connect: impl FnOnce() -> Connection) {
        let let_go = lets_light_picture_go(self.light, way.light, in_a_box);
        drop(self.connection.take());
        if let_go {
            sp_render::forget_ndi(&self.source);
        }
        self.connection = Some(connect());
        self.full_picture = false;
        self.light = way.light;
        self.since = now;
    }

    /// How it is connected now, if it is.
    fn way(&self) -> Option<Way> {
        let connection = self.connection.as_ref()?;
        Some(Way { light: self.light, sound: connection.audio.is_some(), planes: connection.planes })
    }

    fn stopped_now(&mut self, shown: bool) -> bool {
        let tell = shown && self.had_picture && !self.told;
        self.told |= tell;
        tell
    }
}

/// The app’s shared NDI finder and receivers.
#[derive(Default)]
pub struct Inputs {
    finder: Option<sp_ndi::Finder>,
    finder_since: Option<Instant>,
    finder_wanted_until: Option<Instant>,
    receiving: Vec<Receiving>,
    thumbnails: Option<SyncSender<ThumbnailJob>>,
    sound: crate::audio::live::Live,
    sounding: Option<(sp_model::Uuid, AudioSlot)>,
}

/// What a look at the sources found, then at what is wanted, brought.
#[derive(Default)]
pub struct Report {
    /// A source shown in a box or on the Media layer, including while it connects.
    pub showing_video: bool,
    /// Sources that have just stopped sending.
    pub stopped_now: Vec<String>,
    /// Sources whose first picture has just come.
    pub first: Vec<String>,
    /// Sources no longer wanted or received.
    pub dropped: Vec<String>,
    /// When to look again for discovered sources, or let the finder rest.
    pub discover_at: Option<Instant>,
}

/// An NDI source as the menu says it: `Camera 1 · STREAM-PC`.
pub fn menu_name(source: &str) -> String {
    match sp_model::ndi_computer(source) {
        Some(computer) => format!("{} \u{b7} {computer}", ndi_short_name(source)),
        None => source.to_owned(),
    }
}

/// Keep the chosen source in the list while it is away.
pub fn source_choices<'a>(view: &'a NdiView, chosen: Option<&'a str>) -> impl Iterator<Item = &'a str> {
    chosen
        .filter(|source| !view.sources.iter().any(|name| name.as_str() == *source))
        .into_iter()
        .chain(view.sources.iter().map(String::as_str))
}

/// The sources of the objects that are NDI boxes and shown, each once, with whether every box that
/// shows it wants the lighter stream.
pub fn wanted_in(objects: &[sp_model::Object], into: &mut Vec<(String, bool)>) {
    for object in objects.iter().filter(|object| !object.hidden) {
        let ObjectKind::Ndi { source, quality, .. } = &object.kind else { continue };
        if source.is_empty() {
            continue;
        }
        want(source, *quality == sp_model::NdiQuality::Light, into);
    }
}

fn want(source: &str, light: bool, into: &mut Vec<(String, bool)>) {
    match into.iter_mut().find(|(have, _)| have == source) {
        Some(found) => found.1 &= light,
        None => into.push((source.to_owned(), light)),
    }
}

/// Sound follows the item actually on the Media layer, including during a first-picture wait.
/// A quiet run (a test) makes none, as its videos make none: someone may be working at this
/// computer.
pub fn audible_media<'a>(
    show: &sp_engine::Show,
    on_screen: Option<sp_model::Uuid>,
    source: Option<&'a str>,
    quiet: bool,
) -> Option<(sp_model::Uuid, &'a str)> {
    let id = on_screen.filter(|_| show.output_enabled() && !quiet)?;
    let item = show.media().iter().find(|item| item.id == id)?;
    let settings = item.ndi.as_ref()?;
    (!settings.muted).then_some((id, source?))
}

/// Media on the screens, or coming next in a playlist, takes the full stream.
pub fn want_media(source: Option<&str>, into: &mut Vec<(String, bool)>) {
    if let Some(source) = source {
        want(source, false, into);
    }
}

/// The sources whose light picture is wanted: those of the input tiles in sight (`tiles`),
/// and, while the window that chooses a video input is open, every source found (`cards`),
/// each for its card. Closed, the cards' sources are wanted no longer, and their streams go.
pub fn previews(mut tiles: Vec<String>, cards: Option<&[String]>) -> Vec<String> {
    for source in cards.into_iter().flatten() {
        if !tiles.contains(source) {
            tiles.push(source.clone());
        }
    }
    tiles
}

/// The sources found, less the ones this app sends itself (a source shown in a slide would show
/// itself): a found name `COMPUTER (Name)` is one of ours when `Name` is the name of one of our
/// outputs.
pub fn offered(found: &[String], own: &[String]) -> Vec<String> {
    found.iter().filter(|source| !own.iter().any(|name| source.ends_with(&format!("({name})")))).cloned().collect()
}

/// What the line under the Source menu says without NDI; the key under it opens the Install
/// NDI window.
fn not_installed() -> &'static str {
    t(
        "inspector.ndi.nothing_to_show",
        "NDI isn\u{2019}t installed on this computer, so this box has nothing to show yet.",
    )
}

/// The line under the Source menu, and whether it is amber.
pub fn line(installed: bool, found: usize, source: &str, stopped: bool) -> (String, bool) {
    if !installed {
        return (not_installed().to_owned(), false);
    }
    if !source.is_empty() && stopped {
        return (
            tf(
                "inspector.ndi.not_sending",
                "{source} isn't sending now. On screen the slide shows without it until it is back.",
                &[("source", &crate::i18n::quoted(ndi_short_name(source)))],
            ),
            true,
        );
    }
    if !source.is_empty() {
        return (t("inspector.ndi.live", "The picture shows, live, while the slide is on screen.").to_owned(), false);
    }
    if found == 0 {
        let looking = t(
            "inspector.ndi.looking",
            "Looking for NDI on this network. A source shows here as soon as it starts sending.",
        );
        return (looking.to_owned(), false);
    }
    let said = tn(
        "inspector.ndi.found",
        found as u64,
        "{n} found on this network. The picture shows, live, while the slide is on screen.",
        "{n} found on this network. The picture shows, live, while the slide is on screen.",
        &[],
    );
    (said, false)
}

/// The tag at the foot of an NDI box on a slide in the operator's window, in the language set
/// (handed to `sp_render::set_ndi_tag_words`): the source's own name, or `None` while none is
/// chosen, and whether it has stopped sending. The screens never show it.
pub fn tag_words(source: Option<&str>, stopped: bool) -> String {
    match source {
        None => t("editor.ndi.tag.choose", "NDI \u{b7} choose a source").to_owned(),
        Some(name) if stopped => {
            tf("editor.ndi.tag.not_sending", "NDI \u{b7} {name} \u{b7} not sending", &[("name", name)])
        }
        Some(name) => format!("NDI \u{b7} {name}"),
    }
}

/// What the operator is told when a source stops.
pub fn stopped_notice(source: &str) -> String {
    tf(
        "notices.ndi.stopped",
        "NDI {source} stopped sending. Its slides show without it until it is back.",
        &[("source", &crate::i18n::quoted(ndi_short_name(source)))],
    )
}

impl Report {
    pub fn notices_for<'a>(&'a self, shown: &'a [(String, bool)]) -> impl Iterator<Item = &'a str> {
        self.stopped_now.iter().filter(|source| shown.iter().any(|(name, _)| name == *source)).map(String::as_str)
    }
}

/// The sources in use, each with whether the light stream will do: in a box (`boxes`), or the
/// Media layer's live or held; and those wanted, which are those and the one next in a playing
/// media playlist. The Media layer's take the full stream.
fn in_use(boxes: &[(String, bool)], (live, held, next): MediaSources<'_>) -> InUse {
    let mut shown = boxes.to_vec();
    want_media(live, &mut shown);
    want_media(held, &mut shown);
    let mut wanted = shown.clone();
    want_media(next, &mut wanted);
    (shown, wanted)
}

/// Sources in use and sources wanted, each with whether the light stream will do (`in_use`).
type InUse = (Vec<(String, bool)>, Vec<(String, bool)>);

/// Whether a source connected again (`was_light`, now `light`; only the stream's quality makes
/// a connection again) lets its picture go. A tile's light picture is let go when the source
/// goes full, so the screens never show it frozen, even past the wait for the first full
/// picture; unless a box shows it (`in_a_box`), which would blink.
fn lets_light_picture_go(was_light: bool, light: bool, in_a_box: bool) -> bool {
    was_light && !light && !in_a_box
}

/// When the window looks at the finder again, while it runs and works (`looking`): often while a
/// source is received (live, held, next, in a box, or in a tile shown), so a picture or a source
/// coming is seen soon; once a second while one is only wanted (the media strip open with an NDI
/// item in it, a Source menu); and once more when the finder may rest.
fn next_look(
    looking: bool,
    (receiving, wanted): (bool, bool),
    until: Option<Instant>,
    now: Instant,
) -> Option<Instant> {
    if !looking {
        None
    } else if receiving {
        Some(now + THUMBNAIL_EVERY)
    } else if wanted {
        Some(now + IDLE_LOOK)
    } else {
        until
    }
}

fn thumbnail_worker() -> SyncSender<ThumbnailJob> {
    // A busy worker can skip samples. The receiver always returns immediately.
    let (send, receive) = sync_channel::<ThumbnailJob>(4);
    let _ = std::thread::Builder::new().name("ndi-thumbnails".to_owned()).spawn(move || {
        for (thumbnail, picture) in receive {
            let picture = picture.shrunk(320);
            if let Ok(mut newest) = thumbnail.newest.lock() {
                *newest = Some(picture);
            }
        }
    });
    send
}

/// What a receiver writes as its source comes in: its thumbnails, what its stream says, and its
/// pictures as a video's planes when it is received so.
type Kept = (Arc<Thumbnail>, Arc<Mutex<Signal>>, Arc<LiveSource>);

fn connect(source: &str, way: Way, (thumbnail, signal, live): &Kept, worker: SyncSender<ThumbnailJob>) -> Connection {
    let active = Arc::new(Mutex::new(true));
    let enabled = Arc::clone(&active);
    let thumbnail = Arc::clone(thumbnail);
    let live = Arc::clone(live);
    let (seen, heard) = (Arc::clone(signal), Arc::clone(signal));
    let name = source.to_owned();
    let mut sampled: Option<Instant> = None;
    let mut rows = Vec::new();
    let trace = Arc::new(Mutex::new(SyncTrace::default()));
    let traced = Arc::clone(&trace);
    let on_video = move |video: &sp_ndi::Video<'_>| {
        // Only tried: the window reading it never holds a picture up.
        if let Ok(mut signal) = seen.try_lock() {
            signal.picture = Some(((video.width, video.height), video.rate));
        }
        // For a tile or a card alone, the pictures between two thumbnails are let pass uncopied.
        let now = Instant::now();
        let due = sampled.is_none_or(|at| now.duration_since(at) >= THUMBNAIL_EVERY);
        if thumbnail.only.load(Ordering::Relaxed) && !due {
            return;
        }
        if video.layout == sp_ndi::Layout::Uyvy {
            // (Asked so only on planes, `Way::planes`.) The picture as a video's two planes,
            // written straight into the display's memory; and four times a second a small one
            // in colours, which says to the rest of the app that the source sends (the wait for
            // its first picture, a stop) and is its thumbnail.
            let (w, h) = (video.width, video.height);
            let colours = sp_video::Colours {
                matrix: if h >= 720 { sp_video::Matrix::Bt709 } else { sp_video::Matrix::Bt601 },
                full_range: false,
            };
            live.frames.put_planes(w, h, colours, |luma, chroma| {
                uyvy_into_nv12(video.rows, video.bytes_per_row, (w as usize, h as usize), luma, chroma, &mut rows);
            });
            live.now.store(true, Ordering::Relaxed);
            if let Ok(mut trace) = trace.try_lock() {
                trace.picture(video.timestamp, now);
            }
            if !due {
                return;
            }
            let Some(small) = uyvy_small(video, colours.matrix) else { return };
            if let Ok(enabled) = enabled.lock()
                && *enabled
            {
                sampled = Some(now);
                if thumbnail.wanted.load(Ordering::Relaxed) {
                    let _ = worker.try_send((Arc::clone(&thumbnail), small.clone()));
                }
                sp_render::show_ndi(&name, small);
            }
            return;
        }
        live.now.store(false, Ordering::Relaxed);
        let Some(picture) = sp_render::Picture::from_rows(
            video.width,
            video.height,
            video.rows,
            video.bytes_per_row,
            sp_render::PixelOrder::Rgba,
            !video.alpha,
        ) else {
            return;
        };
        // A callback already in flight from a replaced receiver cannot publish over its successor.
        if let Ok(enabled) = enabled.lock()
            && *enabled
        {
            if due {
                sampled = Some(now);
                if thumbnail.wanted.load(Ordering::Relaxed) {
                    let _ = worker.try_send((Arc::clone(&thumbnail), picture.clone()));
                }
            }
            sp_render::show_ndi(&name, picture);
        }
    };
    let asked = if way.planes { sp_ndi::Asked::Yuv } else { sp_ndi::Asked::Rgba };
    connection(way, active, |audio| match audio {
        Some(slot) => {
            let slot = slot.clone();
            sp_ndi::Incoming::start_with_audio_as(source, asked, on_video, move |frame| {
                if let Ok(mut trace) = traced.try_lock() {
                    let block = frame.channels().next().map_or(0, <[f32]>::len) as f64 / f64::from(frame.rate.max(1));
                    trace.sound(frame.timestamp(), block * 1000.0);
                }
                if let Ok(mut signal) = heard.try_lock() {
                    let peaks = peaks_of(frame.channels());
                    signal.sound = Some((frame.channels().count(), frame.rate));
                    signal.peaks = [signal.peaks[0].max(peaks[0]), signal.peaks[1].max(peaks[1])];
                }
                if let Ok(mut slot) = slot.try_lock()
                    && let Some(writer) = slot.as_mut()
                {
                    writer.frame(frame);
                }
            })
        }
        None => sp_ndi::Incoming::start(source, way.light, on_video),
    })
}

/// A connection received `way`, started by `start`: only one received with its sound has a slot
/// for the speakers' writer (`Inputs::sync_sound`), given to `start` to write through, so
/// nothing a tile or a box receives can be heard.
fn connection(
    way: Way,
    active: Arc<Mutex<bool>>,
    start: impl FnOnce(Option<&AudioSlot>) -> sp_ndi::Incoming,
) -> Connection {
    let audio: Option<AudioSlot> = way.sound.then(|| Arc::new(Mutex::new(None)));
    let incoming = start(audio.as_ref());
    Connection { incoming, active, audio, planes: way.planes }
}

/// Whether the screens are on a display's planes, with the display's memory to write a video's
/// pictures into (a box with no window system): the only place an NDI source's pictures go as a
/// video's planes (`Way::planes`).
fn planes_route() -> bool {
    #[cfg(target_os = "linux")]
    return crate::planes::video_rooms().is_some();
    #[cfg(not(target_os = "linux"))]
    false
}

/// A 4:2:2 picture as NDI sends it (`rows`, `stride` bytes apart; each two pixels side by side as
/// their blue difference, the first's brightness, their red difference, the second's brightness)
/// as a video's two planes (`sp_video::Planes`): `luma`, a byte a pixel, and `chroma`, the blue
/// and red difference of each square of four pixels side by side, the mean of the square's two
/// rows. Each row is made in `scratch` and copied whole into the planes, which may be a
/// display's memory: written a byte at a time, or read, that memory is slow.
pub(crate) fn uyvy_into_nv12(
    rows: &[u8],
    stride: usize,
    (w, h): (usize, usize),
    luma: &mut [u8],
    chroma: &mut [u8],
    scratch: &mut Vec<u8>,
) {
    let pairs = w.div_ceil(2);
    let chroma_row = pairs * 2;
    if w == 0
        || h == 0
        || stride < pairs * 4
        || rows.len() < stride * (h - 1) + pairs * 4
        || luma.len() < w * h
        || chroma.len() < chroma_row * h.div_ceil(2)
    {
        return;
    }
    scratch.resize(pairs * 2 + chroma_row, 0);
    let (bright, colour) = scratch.split_at_mut(pairs * 2);
    let line = |row: usize| &rows[row * stride..][..pairs * 4];
    for row in 0..h {
        let this = line(row).as_chunks::<4>().0;
        for (two, pixels) in bright.as_chunks_mut::<2>().0.iter_mut().zip(this) {
            *two = [pixels[1], pixels[3]];
        }
        luma[row * w..][..w].copy_from_slice(&bright[..w]);
        if row % 2 == 0 {
            // (The last row of an odd height has no row under it: its own colour.)
            let under = line((row + 1).min(h - 1)).as_chunks::<4>().0;
            for ((pair, upper), lower) in colour.as_chunks_mut::<2>().0.iter_mut().zip(this).zip(under) {
                let mean = |a: u8, b: u8| ((u16::from(a) + u16::from(b) + 1) >> 1) as u8;
                *pair = [mean(upper[0], lower[0]), mean(upper[2], lower[2])];
            }
            chroma[row / 2 * chroma_row..][..chroma_row].copy_from_slice(colour);
        }
    }
}

/// A 4:2:2 picture made small in colours (a quarter of its width and height, each pixel the
/// one nearest its middle), as the stand-in [`sp_render::show_ndi`] is given while the screens
/// show the source's pictures as a video's (`Way::planes`): it says the source sends, and is
/// its thumbnail.
fn uyvy_small(video: &sp_ndi::Video<'_>, matrix: sp_video::Matrix) -> Option<sp_render::Picture> {
    let (w, h) = (video.width as usize, video.height as usize);
    let (small_w, small_h) = (w.div_ceil(4), h.div_ceil(4));
    let matrix = match matrix {
        sp_video::Matrix::Bt709 => sp_render::YuvMatrix::Bt709,
        _ => sp_render::YuvMatrix::Bt601,
    };
    let whole = sp_render::YuvColours { matrix, full_range: false }.whole();
    let mut pixels = vec![0u8; small_w * small_h * 4];
    for (row, out) in pixels.chunks_exact_mut(small_w * 4).enumerate() {
        let line = video.rows.get(row * 4 * video.bytes_per_row..)?;
        for (column, pixel) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let at = column * 4 / 2 * 4;
            let pair = line.get(at..at + 4)?;
            let (cb, y, cr) = (pair[0], pair[1], pair[2]);
            let [red, green, blue] = whole.rgb(y, whole.of_colour(cb, cr));
            *pixel = [red, green, blue, 255];
        }
    }
    sp_render::Picture::from_rows(
        small_w as u32,
        small_h as u32,
        &pixels,
        small_w * 4,
        sp_render::PixelOrder::Rgba,
        true,
    )
}

/// Testing aid (`SOFTPRESENTER_TRACE_SYNC`, read by sp-video): once a second, how long after
/// the sender's own stamp the newest picture and the newest block of sound reached this
/// computer. Both stamps are the sender's clock, so the difference between the two says
/// whether they arrive in step; where each then waits is said by the screens (`sync live
/// picture taken …`) and the sound's writer (`sync live sound …`).
#[derive(Default)]
struct SyncTrace {
    /// The newest picture: this computer's time less its stamp, in milliseconds.
    picture: Option<f64>,
    said: Option<Instant>,
}

impl SyncTrace {
    /// This computer's time now less a stamp (100 ns since 1970), in milliseconds.
    fn late(stamp: Option<i64>) -> Option<f64> {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?;
        Some((now.as_nanos() as f64 / 100.0 - stamp? as f64) / 10_000.0)
    }

    fn picture(&mut self, stamp: Option<i64>, _now: Instant) {
        if sp_video::sync_tracing() {
            self.picture = Self::late(stamp);
        }
    }

    fn sound(&mut self, stamp: Option<i64>, block: f64) {
        if !sp_video::sync_tracing() || self.said.is_some_and(|at| at.elapsed() < Duration::from_secs(1)) {
            return;
        }
        let (Some(sound), Some(picture)) = (Self::late(stamp), self.picture) else { return };
        self.said = Some(Instant::now());
        sp_video::trace_sync(format!(
            "sync live arrived: sound {sound:.1} ms after its stamp (a block of {block:.1} ms), the newest picture \
             {picture:.1} ms after its; sound {:+.1} ms on the picture",
            sound - picture
        ));
    }
}

impl Inputs {
    pub fn sync_sound(&mut self, live: Option<(sp_model::Uuid, &str)>) {
        self.sound.reap();
        let target = live.and_then(|(id, name)| {
            let connection = self.receiving.iter().find(|have| have.source == name)?.connection.as_ref()?;
            Some((id, connection.audio.as_ref()?.clone()))
        });
        if matches!((&self.sounding, &target), (None, None))
            || matches!((&self.sounding, &target), (Some((old, slot)), Some((new, next)))
                if old == new && Arc::ptr_eq(slot, next))
        {
            return;
        }
        if let Some((_, old)) = self.sounding.take()
            && let Ok(mut slot) = old.lock()
        {
            *slot = None;
        }
        if let Some((_, slot)) = &target {
            match self.sound.start() {
                Ok(Some(writer)) => {
                    if let Ok(mut slot) = slot.lock() {
                        *slot = Some(writer);
                    }
                }
                // The sound output is still opening: asked again at the next look.
                Ok(None) => return,
                Err(problem) => crate::applog::event("ndi", &format!("could not play NDI sound: {problem}")),
            }
        } else {
            self.sound.stop();
        }
        self.sounding = target;
    }

    /// Looks at the finder and at what is wanted: starts and stops receivers and the finder, and
    /// says what the inspector shows. `shown` is each source in a box (on the screens or in the
    /// editor), `media` the Media layer's, and `choosing` keeps the finder running while a source
    /// is being picked.
    pub fn sync(
        &mut self,
        shown: &[(String, bool)],
        media: MediaSources<'_>,
        choosing: bool,
        installed: bool,
        previews: &[String],
        own: &[String],
    ) -> (NdiView, Report) {
        let mut report = Report::default();
        // Testing aid: SOFTPRESENTER_NDI_FOUND supplies discovered names in a test copy
        // without opening a finder or receivers (set and empty: none are found).
        if let Some(names) = crate::testing_aids::var("SOFTPRESENTER_NDI_FOUND") {
            let found: Vec<String> = names.split('|').filter(|name| !name.is_empty()).map(str::to_owned).collect();
            return (NdiView { sources: offered(&found, own), looked: true, ..NdiView::default() }, report);
        }
        let now = Instant::now();
        let boxes = shown;
        let (shown, mut wanted) = in_use(boxes, media);
        report.showing_video = installed && !shown.is_empty();
        // Discover while needed. During the linger the finder can keep its results, but
        // the window need only wake once to stop it.
        let discovering = choosing || !wanted.is_empty() || !previews.is_empty();
        if discovering {
            self.finder_wanted_until = Some(now + FINDER_LINGER);
        }
        let finder_wanted = installed && self.finder_wanted_until.is_some_and(|until| until > now);
        if finder_wanted && self.finder.is_none() {
            self.finder = Some(sp_ndi::Finder::start());
        } else if !finder_wanted {
            self.finder = None;
            self.finder_since = None;
        }
        let state = self.finder.as_ref().map(sp_ndi::Finder::state);
        if matches!(state, Some(sp_ndi::FinderState::Looking)) {
            self.finder_since.get_or_insert(now);
        }
        let found = self.finder.as_ref().map(sp_ndi::Finder::sources).unwrap_or_default();
        let sources = offered(&found, own);
        let looked = self.finder_since.is_some_and(|since| now.duration_since(since) >= GRACE);
        let finder_failure = match state {
            Some(sp_ndi::FinderState::Failed(reason)) => Some(reason),
            _ => None,
        };
        // What a box or the Media layer shows takes every picture; a tile's or a card's alone
        // takes only its thumbnails'.
        let used: Vec<String> = wanted.iter().map(|(source, _)| source.clone()).collect();
        for source in previews {
            if sources.contains(source) || (!looked && self.receiving.iter().any(|have| have.source == *source)) {
                want(source, true, &mut wanted);
            }
        }
        if !installed {
            wanted.clear();
        }
        report.discover_at = next_look(
            finder_wanted && finder_failure.is_none(),
            (!wanted.is_empty(), discovering),
            self.finder_wanted_until,
            now,
        );

        self.let_go_unwanted(&wanted, &mut report);
        // Pictures as a video's planes, for the Media layer's source alone, on planes only.
        let on_planes = planes_route();
        let (on_media, held_media, next_media) = media;
        for (source, light) in wanted {
            let preview = previews.contains(&source);
            let media_only = [on_media, held_media, next_media].contains(&Some(source.as_str()))
                && !boxes.iter().any(|(name, _)| *name == source);
            let way = Way::on_planes(light, on_planes && media_only);
            if let Some(have) = self.receiving.iter_mut().find(|have| have.source == source) {
                have.thumbnail.wanted.store(preview, Ordering::Relaxed);
                have.thumbnail.only.store(!used.contains(&source), Ordering::Relaxed);
                if have.way() != Some(way) {
                    let in_a_box = boxes.iter().any(|(name, _)| *name == source);
                    let worker = self.thumbnails.get_or_insert_with(thumbnail_worker).clone();
                    let kept = (Arc::clone(&have.thumbnail), Arc::clone(&have.signal), Arc::clone(&have.live));
                    if let Ok(mut signal) = have.signal.lock() {
                        *signal = Signal::default();
                    }
                    have.connect_again(way, in_a_box, now, || connect(&source, way, &kept, worker));
                }
                continue;
            }
            let kept: Kept = Default::default();
            kept.0.wanted.store(preview, Ordering::Relaxed);
            kept.0.only.store(!used.contains(&source), Ordering::Relaxed);
            sp_render::set_ndi_receiving(&source, true, false);
            let connection = connect(&source, way, &kept, self.thumbnails.get_or_insert_with(thumbnail_worker).clone());
            let (thumbnail, signal, live) = kept;
            self.receiving.push(Receiving {
                source,
                light,
                connection: Some(connection),
                thumbnail,
                signal,
                since: now,
                had_picture: false,
                full_picture: false,
                told: false,
                live,
            });
        }

        let mut stopped = Vec::new();
        for receiving in &mut self.receiving {
            let state = receiving.connection.as_ref().expect("connected source").incoming.state();
            let sending = state == sp_ndi::IncomingState::Receiving;
            let in_grace = now.duration_since(receiving.since) < GRACE;
            // Not in the list of sources found (once the finder has had its time) counts the
            // same as one that has gone quiet.
            let missing = !in_grace
                && (matches!(state, sp_ndi::IncomingState::Waiting | sp_ndi::IncomingState::Failed(_))
                    || (looked && !found.contains(&receiving.source) && !sending));
            sp_render::set_ndi_receiving(&receiving.source, true, missing);
            if sending && !receiving.had_picture {
                receiving.had_picture = true;
                report.first.push(receiving.source.clone());
            }
            receiving.full_picture |= sending && !receiving.light;
            let quiet = sp_render::ndi_quiet(&receiving.source).is_some_and(|quiet| quiet >= sp_render::NDI_HOLD);
            let is_stopped = missing || (!in_grace && quiet);
            if is_stopped {
                stopped.push(receiving.source.clone());
                let is_shown = shown.iter().any(|(name, _)| *name == receiving.source);
                if receiving.stopped_now(is_shown) {
                    report.stopped_now.push(receiving.source.clone());
                }
            } else if sending && !quiet {
                receiving.told = false;
            }
        }
        let view = NdiView { sources, not_installed: !installed, finder_failure, looked, stopped, look_again: false };
        (view, report)
    }

    /// Lets every source go that nothing wants now (a tile scrolled away, the window that
    /// chooses an input closed): its receiver is dropped, and with it its stream.
    fn let_go_unwanted(&mut self, wanted: &[(String, bool)], report: &mut Report) {
        self.receiving.retain_mut(|have| {
            let keep = wanted.iter().any(|(source, _)| *source == have.source);
            if !keep {
                drop(have.connection.take());
                sp_render::set_ndi_receiving(&have.source, false, false);
                report.dropped.push(have.source.clone());
            }
            keep
        });
    }

    /// What the stream of a source being received says of itself now.
    pub fn stream(&self, source: &str) -> Option<Stream> {
        let have = self.receiving.iter().find(|have| have.source == source)?;
        let signal = *have.signal.lock().ok()?;
        Some(Stream {
            size: signal.picture.map(|(size, _)| size),
            rate: signal.picture.and_then(|(_, rate)| rate),
            pictures: have.connection.as_ref().and_then(|connection| connection.incoming.pictures()),
            sound: signal.sound,
        })
    }

    /// The loudest sample of a source's left and right channels since this was last asked.
    pub fn take_peaks(&self, source: &str) -> [f32; 2] {
        let have = self.receiving.iter().find(|have| have.source == source);
        have.and_then(|have| have.signal.lock().ok().map(|mut signal| std::mem::take(&mut signal.peaks)))
            .unwrap_or_default()
    }

    /// Whether the screens can show the source now: a picture has come over its full stream as
    /// it is connected now, and it is still sending. A tile clicked is connected again at full
    /// quality, and its light picture, kept meanwhile, would show frozen until then; so the
    /// screens keep what they showed (`MediaWait`) until the full picture comes.
    /// The source's pictures as a playing video's, for the screens to show as one (on a plane of
    /// its own under the slide): while it is received so (`Way::planes`) and its newest picture
    /// came that way. `None` everywhere else: the screens then show it as an NDI picture.
    pub fn live_frames(&self, source: &str) -> Option<sp_video::Frames> {
        let have = self.receiving.iter().find(|have| have.source == source)?;
        let planes = have.connection.as_ref().is_some_and(|connection| connection.planes);
        (planes && have.live.now.load(Ordering::Relaxed) && have.live.frames.has_picture())
            .then(|| sp_video::Frames::Live(have.live.frames.clone()))
    }

    pub fn ready_for_screens(&self, source: &str) -> bool {
        self.receiving.iter().any(|have| have.source == source && have.full_picture) && sp_render::ndi_ready(source)
    }

    pub fn thumbnail(&self, source: &str) -> Option<sp_render::Picture> {
        let receiving = self.receiving.iter().find(|have| have.source == source)?;
        receiving.thumbnail.newest.lock().ok()?.clone()
    }

    /// Starts looking afresh, as the Look again button asks.
    pub fn look_again(&mut self) {
        self.finder = None;
        self.finder_since = None;
    }

    /// True while anything is being received.
    pub fn receiving_any(&self) -> bool {
        !self.receiving.is_empty()
    }

    /// The sources being received now, for the log and the tests.
    pub fn receiving_sources(&self) -> Vec<String> {
        self.receiving.iter().map(|r| r.source.clone()).collect()
    }

    /// Assistants see only sources being received for more than tiles or chooser cards.
    pub(crate) fn status_sources(&self, assistant: bool) -> impl Iterator<Item = &str> {
        self.receiving
            .iter()
            .filter(move |r| !assistant || !r.thumbnail.only.load(Ordering::Relaxed))
            .map(|r| r.source.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_4_2_2_picture_becomes_a_videos_two_planes() {
        // 4 x 3, rows of 10 bytes (two of padding): each two pixels are U Y0 V Y1.
        let rows: Vec<u8> = [
            [10, 1, 20, 2, 30, 3, 40, 4, 99, 99],
            [12, 5, 22, 6, 32, 7, 42, 8, 99, 99],
            [50, 9, 60, 10, 70, 11, 80, 12, 99, 99],
        ]
        .concat();
        let (mut luma, mut chroma, mut scratch) = (vec![0u8; 12], vec![0u8; 8], Vec::new());
        uyvy_into_nv12(&rows, 10, (4, 3), &mut luma, &mut chroma, &mut scratch);
        assert_eq!(luma, (1..=12).collect::<Vec<u8>>(), "each pixel's brightness, in order");
        // Each square's blue then red difference, the mean of its two rows (rounded half up);
        // the last row, with none under it, its own.
        assert_eq!(chroma, [11, 21, 31, 41, 50, 60, 70, 80]);
        // An odd width: the last pixel has a pair of its own.
        let odd: Vec<u8> = [10, 1, 20, 2, 30, 3, 40, 0].to_vec();
        let (mut luma, mut chroma) = (vec![0u8; 3], vec![0u8; 4]);
        uyvy_into_nv12(&odd, 8, (3, 1), &mut luma, &mut chroma, &mut scratch);
        assert_eq!((luma, chroma), (vec![1, 2, 3], vec![10, 20, 30, 40]));
        // Too short to hold what it says: nothing is written.
        let mut luma = vec![7u8; 12];
        uyvy_into_nv12(&rows[..20], 10, (4, 3), &mut luma, &mut [0u8; 8], &mut scratch);
        assert_eq!(luma, [7; 12]);
    }

    #[test]
    fn only_a_full_stream_goes_to_the_screens_as_a_videos_planes() {
        assert_eq!(Way::on_planes(false, true), Way { light: false, sound: true, planes: true });
        assert_eq!(Way::on_planes(true, true), Way::of(true), "a tile's light stream never");
        assert_eq!(Way::on_planes(false, false), Way::of(false));
    }

    #[test]
    fn only_the_unmuted_item_on_the_media_layer_can_sound() {
        use sp_engine::Command;

        let mut show = sp_engine::Show::new(Vec::new());
        let id = sp_model::Uuid::new_v4();
        let source = "PC (Lectern)";
        let index = show.add_media(sp_model::MediaItem::ndi(
            id,
            "Lectern".into(),
            sp_model::NdiMedia { source: Some(source.into()), ..Default::default() },
        ));
        let audible = |show: &sp_engine::Show, on_screen| audible_media(show, on_screen, Some(source), false);
        assert_eq!(audible(&show, None), None, "tile or preview only");
        show.apply(Command::ShowMedia(index));
        assert_eq!(audible(&show, None), None, "waiting for the first picture");
        assert_eq!(audible(&show, Some(id)), Some((id, source)));
        // A quiet run (a test) makes no sound, as its videos make none.
        assert_eq!(audible_media(&show, Some(id), Some(source), true), None);
        assert!(show.set_media_ndi_muted(id, true));
        assert_eq!(audible(&show, Some(id)), None);
        assert!(show.set_media_ndi_muted(id, false));
        assert_eq!(audible(&show, Some(id)), Some((id, source)));
        show.apply(Command::SetOutputEnabled(false));
        assert_eq!(audible(&show, Some(id)), None);

        // The receivers. A tile's alone gets the light stream without sound: it has no slot for
        // the speakers (`connect`), so nothing it receives can be heard, whatever the item says.
        assert_eq!(Way::of(true), Way { light: true, sound: false, planes: false });
        // The same source on the Media layer (live, held, or next in a playlist) takes the full
        // stream, with its sound, even while its tile is shown (`want` makes it full).
        let mut wanted = Vec::new();
        want(source, true, &mut wanted);
        want_media(Some(source), &mut wanted);
        assert_eq!(wanted, [(source.to_owned(), false)]);
        assert_eq!(Way::of(false), Way { light: false, sound: true, planes: false });
    }

    /// A source shown in a box, going on the Media layer (live, held, or next in a playing
    /// playlist) and off it again, is received as it was: nothing is connected again, so neither
    /// the box nor the screens show its picture frozen meanwhile.
    #[test]
    fn a_source_in_a_box_going_on_and_off_the_media_layer_connects_nothing_again() {
        let source = "PC (Camera)";
        let ways = |boxes: &[(String, bool)], media| {
            in_use(boxes, media).1.into_iter().map(|(source, light)| (source, Way::of(light))).collect::<Vec<_>>()
        };
        let boxed = [(source.to_owned(), false)];
        let in_the_box = ways(&boxed, (None, None, None));
        // Connected as the box asks.
        let have = Receiving {
            source: source.into(),
            light: false,
            connection: Some(connection(in_the_box[0].1, Arc::default(), |_| sp_ndi::Incoming::idle())),
            thumbnail: Arc::default(),
            signal: Arc::default(),
            since: Instant::now(),
            had_picture: true,
            full_picture: true,
            told: false,
            live: Arc::default(),
        };
        for media in [(Some(source), None, None), (None, Some(source), None), (None, None, Some(source))] {
            let now = ways(&boxed, media);
            assert_eq!(now, in_the_box, "{media:?}");
            assert_eq!(have.way(), Some(now[0].1), "{media:?}: not connected again (`sync`)");
        }
        // A box that asks for the light stream goes full with the Media layer: that is connected
        // again, as it must be, for the screens' full picture.
        let small = [(source.to_owned(), true)];
        assert_ne!(ways(&small, (Some(source), None, None)), ways(&small, (None, None, None)));
    }

    /// A tile's receiver has no way to the speakers: asked to sound (as the live, unmuted item
    /// would be), it gives nothing. Clicked, its source is connected again with its sound, and
    /// that is heard; muted, the speakers' writer is taken back.
    #[test]
    fn a_tiles_receiver_is_never_heard() {
        let (source, id) = ("PC (Lectern)", sp_model::Uuid::new_v4());
        let (sound, _deck) = crate::audio::live::Live::without_a_card(48_000);
        let mut inputs = Inputs { sound, ..Inputs::default() };
        let receiving = |way: Way| Receiving {
            source: source.into(),
            light: way.light,
            // As `connect` makes it, with a receiver that starts nothing.
            connection: Some(connection(way, Arc::default(), |_| sp_ndi::Incoming::idle())),
            thumbnail: Arc::default(),
            signal: Arc::default(),
            since: Instant::now(),
            had_picture: true,
            full_picture: !way.light,
            told: false,
            live: Arc::default(),
        };
        let slot = |inputs: &Inputs| inputs.receiving[0].connection.as_ref().and_then(|c| c.audio.clone());
        inputs.receiving.push(receiving(Way::of(true)));
        assert!(slot(&inputs).is_none(), "the tile's receiver has no slot for the sound");
        inputs.sync_sound(Some((id, source)));
        assert!(inputs.sounding.is_none(), "nothing sounds from it");

        inputs.receiving[0] = receiving(Way::of(false));
        inputs.sync_sound(Some((id, source)));
        let slot = slot(&inputs).expect("the Media layer's receiver has a slot");
        assert!(matches!(&inputs.sounding, Some((sounding, _)) if *sounding == id));
        assert!(slot.lock().unwrap().is_some(), "and the speakers' writer is in it");

        inputs.sync_sound(None);
        assert!(inputs.sounding.is_none() && slot.lock().unwrap().is_none(), "muted: taken back");
    }

    /// The computer's sound output opens on a thread of its own the first time an NDI item is
    /// heard, never on the window's: while it opens nothing sounds, and the next look after it
    /// is open gives the item its sound.
    #[test]
    fn ndi_sound_waits_for_the_output_opening_on_its_own_thread() {
        let (source, id) = ("PC (Opening)", sp_model::Uuid::new_v4());
        let (sound, open) = crate::audio::live::Live::opening();
        let mut inputs = Inputs { sound, ..Inputs::default() };
        inputs.receiving.push(Receiving {
            source: source.into(),
            light: false,
            connection: Some(connection(Way::of(false), Arc::default(), |_| sp_ndi::Incoming::idle())),
            thumbnail: Arc::default(),
            signal: Arc::default(),
            since: Instant::now(),
            had_picture: true,
            full_picture: true,
            told: false,
            live: Arc::default(),
        });
        let slot = inputs.receiving[0].connection.as_ref().and_then(|c| c.audio.clone()).expect("a slot");
        inputs.sync_sound(Some((id, source)));
        assert!(inputs.sounding.is_none() && slot.lock().unwrap().is_none(), "still opening");
        let _deck = open(48_000);
        inputs.sync_sound(Some((id, source)));
        assert!(matches!(&inputs.sounding, Some((sounding, _)) if *sounding == id), "open: heard");
        assert!(slot.lock().unwrap().is_some());
    }

    /// The source a playing media playlist goes on to next is received as the live one is, so it
    /// goes live without being connected again: no frozen picture, no late sound.
    #[test]
    fn going_live_from_next_in_a_playlist_connects_nothing_again() {
        let (next, after) = ("PC (Next)", "PC (After)");
        let way = |media| {
            let wanted = in_use(&[], media).1;
            wanted.iter().find(|(source, _)| source == next).map(|(_, light)| Way::of(*light))
        };
        let ahead = way((Some("PC (Now)"), None, Some(next)));
        let live = way((Some(next), None, Some(after)));
        let held = way((Some(after), Some(next), None));
        assert_eq!(ahead, Some(Way::of(false)));
        assert_eq!(ahead, live, "next, then live");
        assert_eq!(live, held, "live, then held while the one after it comes");
    }

    /// A tile's light picture let go as its source goes full stays gone, though its receiver
    /// was publishing one just then: the old connection goes first, its picture in, and only
    /// then is the picture let go.
    #[test]
    fn a_tiles_light_picture_let_go_stays_gone_though_its_receiver_was_publishing() {
        let source = "Tile publishing as it goes full";
        sp_render::set_ndi_receiving(source, true, false);
        let active = Arc::new(Mutex::new(true));
        let mut tile = Receiving {
            source: source.into(),
            light: true,
            connection: Some(connection(Way::of(true), active.clone(), |_| sp_ndi::Incoming::idle())),
            thumbnail: Arc::default(),
            signal: Arc::default(),
            since: Instant::now(),
            had_picture: true,
            full_picture: false,
            told: false,
            live: Arc::default(),
        };
        // Its receiver's thread has a picture on its way, as `connect`'s callback publishes one:
        // while it holds the connection's switch.
        let (holding, held) = std::sync::mpsc::channel();
        let publishing = std::thread::spawn(move || {
            let enabled = active.lock().unwrap();
            holding.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(100));
            if *enabled {
                sp_render::show_ndi(source, sp_render::Picture::from_rgba(1, 1, vec![9, 9, 9, 255]).unwrap());
            }
        });
        held.recv().unwrap();
        tile.connect_again(Way::of(false), false, Instant::now(), || {
            connection(Way::of(false), Arc::default(), |_| sp_ndi::Incoming::idle())
        });
        publishing.join().unwrap();
        assert!(!sp_render::ndi_ready(source), "the light picture stays gone");
        assert!(!tile.light && !tile.full_picture && tile.way() == Some(Way::of(false)));
        sp_render::forget_ndi(source);
    }

    /// A tile clicked goes on the screens at full quality: its light picture, kept while it is
    /// connected again, isn't shown frozen. The screens keep what they showed until the full
    /// stream's first picture; a source received full already goes on at once.
    #[test]
    fn a_tile_going_live_keeps_the_screens_as_they_were_until_its_full_picture() {
        let source = "Tile going live";
        let start = Instant::now();
        let mut inputs = Inputs::default();
        inputs.receiving.push(Receiving {
            source: source.into(),
            light: true,
            connection: None,
            thumbnail: Arc::default(),
            signal: Arc::default(),
            since: start,
            had_picture: true,
            full_picture: false,
            told: false,
            live: Arc::default(),
        });
        sp_render::set_ndi_receiving(source, true, false);
        sp_render::show_ndi(source, sp_render::Picture::from_rgba(1, 1, vec![9, 9, 9, 255]).unwrap());
        assert!(sp_render::ndi_ready(source), "the tile's light picture is there");
        let mut wait = MediaWait::default();
        let mut notices = crate::notices::Notices::default();
        wait.select(Some(source), start, &mut notices);
        assert!(!wait.check(start, |source| inputs.ready_for_screens(source), &mut notices));
        assert!(wait.keeps(), "the light picture doesn't end the wait");
        // Connected again at full quality (`sync`), with no picture yet: still waiting.
        inputs.receiving[0].light = false;
        let later = start + Duration::from_millis(300);
        assert!(!wait.check(later, |source| inputs.ready_for_screens(source), &mut notices));
        assert!(wait.keeps());
        // Its first full picture comes.
        inputs.receiving[0].full_picture = true;
        sp_render::show_ndi(source, sp_render::Picture::from_rgba(1, 1, vec![200, 0, 0, 255]).unwrap());
        assert!(wait.check(later, |source| inputs.ready_for_screens(source), &mut notices));
        assert!(!wait.keeps());
        // Once received full, going on screen again waits for nothing.
        wait.select(None, later, &mut notices);
        wait.select(Some(source), later, &mut notices);
        assert!(wait.check(later, |source| inputs.ready_for_screens(source), &mut notices));
        assert!(!wait.keeps());
        sp_render::forget_ndi(source);
    }

    #[test]
    fn a_source_going_full_lets_a_tiles_light_picture_go_unless_a_box_shows_it() {
        // (was light, light, in a box)
        // A tile clicked: its light picture goes, and the screens wait for the full one.
        assert!(lets_light_picture_go(true, false, false));
        // Unless a box shows it, kept there until the full one takes its place.
        assert!(!lets_light_picture_go(true, false, true));
        // Full, then light (only the tile wants it now): the full picture shows in the tile.
        assert!(!lets_light_picture_go(false, true, false));
    }

    /// The window looks at the finder four times a second only while a source is received; with
    /// the media strip open on an NDI item and nothing received, once a second.
    #[test]
    fn the_cards_streams_are_dropped_when_the_window_that_chooses_an_input_closes() {
        let (tile, card) = ("PC (Camera 1)".to_owned(), "PC (Pulpit)".to_owned());
        let found = [tile.clone(), card.clone()];
        // Open, every source found is wanted for its card, each once; closed, only the tiles'.
        assert_eq!(previews(vec![tile.clone()], Some(&found)), [tile.clone(), card.clone()]);
        assert_eq!(previews(vec![tile.clone()], None), std::slice::from_ref(&tile));
        assert!(previews(Vec::new(), None).is_empty());
        // What is no longer wanted is let go: its receiver is dropped, and it is said.
        let receiving = |source: &str| Receiving {
            source: source.to_owned(),
            light: true,
            connection: Some(connection(Way::of(true), Arc::default(), |_| sp_ndi::Incoming::idle())),
            thumbnail: Arc::default(),
            signal: Arc::default(),
            since: Instant::now(),
            had_picture: true,
            full_picture: false,
            told: false,
            live: Arc::default(),
        };
        let mut inputs = Inputs::default();
        inputs.receiving.extend([receiving(&tile), receiving(&card)]);
        let wanted: Vec<(String, bool)> = previews(vec![tile.clone()], None).into_iter().map(|s| (s, true)).collect();
        let mut report = Report::default();
        inputs.let_go_unwanted(&wanted, &mut report);
        assert_eq!(inputs.receiving_sources(), [tile]);
        assert_eq!(report.dropped, [card]);
    }

    #[test]
    fn assistant_status_lists_only_used_ndi_sources_when_the_chooser_is_open() {
        let live = "PC (Live\u{0007}Camera)";
        let card = "PC (Other Camera)";
        let found = [live.to_owned(), card.to_owned()];
        let mut inputs = Inputs::default();
        for source in previews(Vec::new(), Some(&found)) {
            let thumbnail = Arc::new(Thumbnail {
                wanted: AtomicBool::new(true),
                only: AtomicBool::new(source != live),
                ..Default::default()
            });
            inputs.receiving.push(Receiving {
                source,
                light: true,
                connection: None,
                thumbnail,
                signal: Arc::new(Mutex::new(Signal {
                    picture: Some(((1280, 720), Some((50, 1)))),
                    ..Default::default()
                })),
                since: Instant::now(),
                had_picture: false,
                full_picture: false,
                told: false,
                live: Arc::default(),
            });
        }
        let mut reply = crate::control::Reply::with("Status", serde_json::json!({"media_ndi_source": live}));
        crate::control::append_ndi_input_status(&mut reply, &inputs, true);
        assert!(reply.text.contains("NDI input PC (Live Camera):"), "{}", reply.text);
        assert!(!reply.text.contains('\u{0007}') && !reply.text.contains(card), "{}", reply.text);
        let sources = reply.data["ndi_inputs"].as_array().unwrap();
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0]["name"], "PC (Live Camera)");
        assert_eq!(sources[0]["width"], 1280);
        assert_eq!(reply.data["media_ndi_source"], "PC (Live Camera)");

        let mut cli = crate::control::Reply::with("Status", serde_json::json!({"media_ndi_source": live}));
        crate::control::append_ndi_input_status(&mut cli, &inputs, false);
        assert_eq!(cli.data["ndi_inputs"][0]["name"], live);
        assert_eq!(cli.data["ndi_inputs"][1]["name"], card);
        assert_eq!(cli.data["media_ndi_source"], live);
    }

    #[test]
    fn the_loudest_sample_of_each_channel_is_its_peak_and_one_channel_is_both() {
        let (left, right) = ([0.1f32, -0.5, 0.2], [0.05f32, 0.0, -0.25]);
        assert_eq!(peaks_of([&left[..], &right[..]].into_iter()), [0.5, 0.25]);
        assert_eq!(peaks_of([&left[..]].into_iter()), [0.5, 0.5]);
        assert_eq!(peaks_of(std::iter::empty()), [0.0, 0.0]);
    }

    #[test]
    fn the_finder_is_looked_at_often_only_while_a_source_is_received() {
        let now = Instant::now();
        let until = Some(now + FINDER_LINGER);
        assert_eq!(next_look(true, (true, true), until, now), Some(now + THUMBNAIL_EVERY));
        assert_eq!(next_look(true, (false, true), until, now), Some(now + Duration::from_secs(1)));
        assert_eq!(next_look(true, (false, false), until, now), until, "once more, to let it rest");
        assert_eq!(next_look(false, (true, true), until, now), None, "a finder that can't run");
    }

    fn ndi_object(source: &str, quality: sp_model::NdiQuality) -> sp_model::Object {
        let mut object = sp_model::Object::ndi(source.to_owned());
        if let ObjectKind::Ndi { quality: q, .. } = &mut object.kind {
            *q = quality;
        }
        object
    }

    #[test]
    fn one_source_in_two_boxes_is_wanted_once_and_light_only_if_both_are() {
        let mut wanted = Vec::new();
        let objects = [
            ndi_object("PC (Camera 1)", sp_model::NdiQuality::Light),
            ndi_object("PC (Camera 1)", sp_model::NdiQuality::Full),
            ndi_object("", sp_model::NdiQuality::Full),
            ndi_object("PC (Camera 2)", sp_model::NdiQuality::Light),
        ];
        wanted_in(&objects, &mut wanted);
        assert_eq!(wanted, [("PC (Camera 1)".to_owned(), false), ("PC (Camera 2)".to_owned(), true)]);
        // A hidden box wants nothing.
        let mut hidden = ndi_object("PC (Camera 3)", sp_model::NdiQuality::Full);
        hidden.hidden = true;
        let mut again = Vec::new();
        wanted_in(&[hidden], &mut again);
        assert!(again.is_empty());
    }

    #[test]
    fn a_stopped_live_media_source_is_reported_but_a_tile_or_ahead_source_is_quiet() {
        let mut shown = Vec::new();
        wanted_in(&[ndi_object("Shared", sp_model::NdiQuality::Light)], &mut shown);
        want_media(Some("Shared"), &mut shown);
        want_media(Some("Media"), &mut shown);
        assert_eq!(shown, [("Shared".to_owned(), false), ("Media".to_owned(), false)]);
        let report = Report {
            stopped_now: ["Shared", "Media", "Tile", "Next"].map(str::to_owned).to_vec(),
            ..Report::default()
        };
        assert_eq!(report.notices_for(&shown).collect::<Vec<_>>(), ["Shared", "Media"]);
    }

    #[test]
    fn a_source_that_stopped_as_a_tile_is_reported_once_when_shown() {
        let mut receiving = Receiving {
            source: "PC (Lectern)".into(),
            light: true,
            connection: None,
            thumbnail: Arc::default(),
            signal: Arc::default(),
            since: Instant::now(),
            had_picture: true,
            full_picture: false,
            told: false,
            live: Arc::default(),
        };
        assert!(!receiving.stopped_now(false), "the tile alone raises no notice");
        assert!(!receiving.told, "the tile did not spend the live notice");
        assert!(receiving.stopped_now(true), "taking it live raises the notice");
        assert!(!receiving.stopped_now(true), "it is said once");
    }

    #[test]
    fn cold_ndi_media_holds_the_layer_until_its_picture_or_two_seconds() {
        let start = Instant::now();
        let mut wait = MediaWait::default();
        let mut notices = crate::notices::Notices::default();
        let source = "Cold media input";
        sp_render::set_ndi_receiving(source, true, false);
        wait.select(Some(source), start, &mut notices);
        assert!(!wait.check(start, sp_render::ndi_ready, &mut notices));
        assert!(wait.keeps());
        let later = start + Duration::from_secs(1);
        // A slide change sends another frame for the same media without restarting its wait.
        wait.select(Some(source), later, &mut notices);
        assert_eq!(wait.due(later), Some(start + Duration::from_secs(2)));
        sp_render::show_ndi(source, sp_render::Picture::from_rgba(1, 1, vec![255, 0, 0, 255]).unwrap());
        assert!(wait.check(later, sp_render::ndi_ready, &mut notices));
        assert!(!wait.keeps());

        wait.select(Some("No signal"), later, &mut notices);
        assert!(wait.keeps());
        assert!(!wait.check(later + Duration::from_millis(1999), |_| false, &mut notices));
        assert!(wait.check(later + Duration::from_secs(2), |_| false, &mut notices));
        assert!(!wait.keeps());
        wait.select(None, later, &mut notices);
        assert!(!wait.keeps());
        sp_render::forget_ndi(source);
    }

    #[test]
    fn ndi_media_without_a_first_picture_raises_a_notice_at_the_limit() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let mut wait = MediaWait::default();
            let mut notices = crate::notices::Notices::default();
            let now = Instant::now();
            let limit = now + Duration::from_secs(2);
            wait.select(Some("PC (Lectern)"), now, &mut notices);
            assert!(!wait.check(now, |_| false, &mut notices));
            assert_eq!(notices.entries().count(), 0);
            assert!(wait.check(limit, |_| false, &mut notices));
            assert!(!wait.keeps());
            let late = limit + Duration::from_secs(1);
            assert!(!wait.check(late, |_| false, &mut notices));
            let entries: Vec<_> = notices.entries().collect();
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].kind, crate::notices::Kind::Trouble);
            assert_eq!(
                entries[0].text,
                "NDI “Lectern” hasn’t sent a picture within two seconds, so the screens went on without it. It will show as soon as a picture arrives."
            );
            assert!(wait.check(late, |_| true, &mut notices));
            assert_eq!(notices.entries().count(), 0);
        });
    }

    /// What a tile's badge says of `item`, and whether its lamp is lit.
    fn badge(view: &NdiView, item: &sp_model::MediaItem) -> (&'static str, bool) {
        let (words, lit) = crate::video_inputs::badge(view, item).expect("an input's tile has a badge");
        (Box::leak(words.into_boxed_str()), lit)
    }

    #[test]
    fn a_stopped_tile_displays_its_status_in_place_of_its_picture() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let item = sp_model::MediaItem::ndi(
                sp_model::Uuid::new_v4(),
                "Lectern".into(),
                sp_model::NdiMedia { source: Some("PC (Lectern)".into()), ..Default::default() },
            );
            let mut view = NdiView { sources: vec!["PC (Lectern)".into()], looked: true, ..NdiView::default() };
            assert_eq!(badge(&view, &item), ("NDI", true));
            view.stopped.push("PC (Lectern)".into());
            assert_eq!(badge(&view, &item), ("Not sending", false));
            assert_eq!(view.media_reason(&item), None, "the stopped source can still be taken live");
        });
    }

    #[test]
    fn discovery_grace_allows_a_source_to_go_live() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let item = sp_model::MediaItem::ndi(
                sp_model::Uuid::new_v4(),
                "Lectern".into(),
                sp_model::NdiMedia { source: Some("PC (Lectern)".into()), ..Default::default() },
            );
            let mut view = NdiView::default();
            assert_eq!(badge(&view, &item), ("Looking…", false));
            assert_eq!(view.media_reason(&item), None);
            view.looked = true;
            assert_eq!(view.media_reason(&item), Some("Not found on the network"));
            view.sources.push("PC (Lectern)".into());
            assert_eq!(badge(&view, &item), ("NDI", true));
            view.sources.clear();
            view.looked = false;
            assert_eq!(badge(&view, &item), ("Looking…", false));
            assert_eq!(view.media_reason(&item), None);
            view.not_installed = true;
            assert_eq!(badge(&view, &item), ("NDI not installed", false));
            view.not_installed = false;
            view.finder_failure = Some("The NDI runtime is too old to receive from other sources.".into());
            assert_eq!(badge(&view, &item), ("NDI can’t be used", false));
        });
    }

    #[test]
    fn this_apps_own_outputs_are_never_offered() {
        let found = [
            "STAGE-PC (Camera 1)".to_owned(),
            "MAC (SoftPresenter)".to_owned(),
            "MacBook Pro (2) (Key)".to_owned(),
            "MAC (Not Key)".to_owned(),
        ];
        let own = ["SoftPresenter".to_owned(), "Key".to_owned()];
        assert_eq!(offered(&found, &own), ["STAGE-PC (Camera 1)", "MAC (Not Key)"]);
        assert_eq!(offered(&found, &[]).len(), 4);
    }

    #[test]
    fn the_line_under_the_menu_says_what_is_so_in_each_of_its_four_states() {
        // The words are checked in English, whatever another test sets.
        crate::i18n::with_language(crate::i18n::Language::English, the_line_in_english);
        // And in Spanish, from its table.
        crate::i18n::with_language(crate::i18n::Language::Spanish, || {
            let (words, _) = line(true, 2, "STREAM-PC (Camera 1)", true);
            assert!(words.starts_with("\u{201c}Camera 1\u{201d} "), "{words}");
            assert_ne!(
                line(true, 3, "", false).0,
                "3 found on this network. The picture shows, live, while the slide is on screen."
            );
        });
    }

    fn the_line_in_english() {
        let (words, amber) = line(true, 3, "", false);
        assert_eq!(words, "3 found on this network. The picture shows, live, while the slide is on screen.");
        assert!(!amber);
        let (words, amber) = line(true, 0, "", false);
        assert_eq!(words, "Looking for NDI on this network. A source shows here as soon as it starts sending.");
        assert!(!amber);
        let (words, amber) = line(false, 0, "", false);
        assert_eq!(words, "NDI isn\u{2019}t installed on this computer, so this box has nothing to show yet.");
        assert!(!amber);
        let (words, amber) = line(true, 2, "STREAM-PC (Camera 1)", true);
        assert_eq!(
            words,
            "\u{201c}Camera 1\u{201d} isn't sending now. On screen the slide shows without it until it is back."
        );
        assert!(amber);
        // A source chosen and sending: just what the picture does.
        assert_eq!(
            line(true, 2, "STREAM-PC (Camera 1)", false).0,
            "The picture shows, live, while the slide is on screen."
        );
        // Without the runtime, a chosen source's trouble is still said first by the runtime's line.
        assert!(!line(false, 0, "STREAM-PC (Camera 1)", true).1);
    }

    #[test]
    fn the_menu_names_a_source_by_its_own_name_then_its_computer() {
        assert_eq!(menu_name("STREAM-PC (Camera 1)"), "Camera 1 \u{b7} STREAM-PC");
        assert_eq!(menu_name("odd"), "odd");
    }
}
