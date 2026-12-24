//! Discovers NDI sources and shares one receiver per source across slide boxes, the Media
//! layer and visible media tiles. Each receiver publishes the newest frame for the screens and
//! hands thumbnail samples to a worker.
//!
//! A camera or a capture card on this computer is a video input too, and goes the same way: its
//! source is a string of its own kind (`sp_model::capture_source`), found by `sp_capture`'s
//! finder beside NDI's and received by `sp_capture`'s receiver in a connection here, so a tile,
//! the Media layer, the wait for a first picture and the screens treat it as they do an NDI
//! source. It has one stream and no runtime to install. Its tile samples that stream while
//! it is running.
//!
//! So is the screen an iPhone, iPad or Mac shows by AirPlay (`sp_model::AIRPLAY_SOURCE`). Its
//! pictures are received by `mirror`, for the slides' AirPlay boxes too; the connection here
//! only looks at what came ([`crate::mirror::Shared`]). It is there while a device shows its
//! screen, and only what someone clicked while that device did is shown: another device's
//! screen never comes on in its place (`mirror`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sp_model::{InputKind, ObjectKind, input_kind, ndi_short_name};

use crate::capture_frames;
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

enum ThumbnailJob {
    Ndi(Arc<Thumbnail>, sp_render::Picture),
    Capture { source: Arc<str>, thumbnail: Arc<Thumbnail>, frame: Arc<capture_frames::Frame>, active: Arc<Mutex<bool>> },
}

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
    /// A capture device's own name for the pixels it sends (`YUY2`).
    format: Option<&'static str>,
    /// A capture device's delays, since they were last taken.
    delay: Delay,
}

/// How long a capture device's pictures took on their way in, since last asked: from the
/// moment its driver says each was taken to this program having it, and from there to the
/// picture being ready for the screens (the planes copied or IOSurface retained).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Delay {
    pub pictures: u32,
    /// Those the driver stamped, and the sum and the most of their ages on arrival.
    pub stamped: u32,
    pub age_sum: Duration,
    pub age_most: Duration,
    pub ready_sum: Duration,
    pub ready_most: Duration,
}

impl Delay {
    fn add(&mut self, age: Option<Duration>, ready: Duration) {
        self.pictures += 1;
        if let Some(age) = age {
            self.stamped += 1;
            self.age_sum += age;
            self.age_most = self.age_most.max(age);
        }
        self.ready_sum += ready;
        self.ready_most = self.ready_most.max(ready);
    }

    /// What the log says of it: "driver to app 4.1 ms (most 9.0), made ready in 2.3 ms (most
    /// 5.1), 300 pictures"; the first part only for a driver that stamps its pictures.
    pub fn words(&self) -> Option<String> {
        if self.pictures == 0 {
            return None;
        }
        let ms = |time: Duration| time.as_secs_f64() * 1000.0;
        let mut words = String::new();
        if self.stamped > 0 {
            words.push_str(&format!(
                "driver to app {:.1} ms (most {:.1}), ",
                ms(self.age_sum) / f64::from(self.stamped),
                ms(self.age_most)
            ));
        }
        words.push_str(&format!(
            "made ready in {:.1} ms (most {:.1}), {} pictures",
            ms(self.ready_sum) / f64::from(self.pictures),
            ms(self.ready_most),
            self.pictures
        ));
        Some(words)
    }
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
    /// A capture device's own name for the pixels it sends.
    pub format: Option<&'static str>,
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
    /// The app is making NDI ready by itself (a Mac before macOS 13: fetched, installed, or
    /// just installed and being checked), so a source not found yet will be soon. The app sets
    /// it ([`crate::ndi_download::NdiDownload::getting_ready`]); it counts only without NDI.
    pub(crate) getting_ready: bool,
    /// Why the finder could not run with the installed runtime.
    pub finder_failure: Option<String>,
    /// Discovery has had time to find sources after starting or looking again.
    pub looked: bool,
    /// The sources that are wanted and not sending.
    pub stopped: Vec<String>,
    /// Asked for by the Look again button; the app takes it.
    pub look_again: bool,
    /// The cameras and capture cards on this computer now, each as its source.
    pub devices: Vec<String>,
    /// This computer's devices have been looked for.
    pub devices_looked: bool,
    /// The capture inputs wanted that give no picture, each with why.
    pub troubled: Vec<(String, Why)>,
    /// The AirPlay input, where this copy has the part that receives it. The app sets it.
    pub airplay: Option<AirPlay>,
}

/// The AirPlay input, as its tile and the window that chooses an input say it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AirPlay {
    /// Its source: always `sp_model::AIRPLAY_SOURCE`.
    pub source: String,
    /// AirPlay is switched on: devices find this computer.
    pub on: bool,
    /// The name they find it under.
    pub name: String,
    /// The device showing its screen now.
    pub device: Option<String>,
}

impl AirPlay {
    /// How to show a screen here, for whoever holds the phone.
    pub fn how(&self) -> String {
        tf("inputs.airplay.how", "On the iPhone: Control Center, Screen Mirroring, {name}", &[("name", &self.name)])
    }
}

/// Why a capture device that is wanted gives no picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// It isn't on this computer now: unplugged, or not plugged in yet.
    NotConnected,
    /// It is open, and nothing comes from it.
    NoSignal,
    /// Another program holds it.
    InUse,
    /// The person, or the computer's settings, doesn't let this app use cameras.
    Refused,
    /// Whoever manages the computer doesn't.
    Restricted,
    /// The system is asking the person now.
    Asking,
    /// It can't be opened, for a reason the log has.
    Failed,
}

impl Why {
    /// Whether it is that this app may not use cameras, which one notice says for them all.
    pub(crate) fn is_permission(self) -> bool {
        matches!(self, Why::Refused | Why::Restricted | Why::Asking)
    }
}

/// Whether a source is a camera or a capture card on this computer. (Where what follows
/// differs by kind, `sp_model::input_kind` is matched whole instead.)
pub fn is_device(source: &str) -> bool {
    match input_kind(source) {
        InputKind::Device(_) => true,
        InputKind::Network | InputKind::AirPlay => false,
    }
}

/// Whether a source comes over NDI, so nothing of it can be had without NDI here.
pub fn needs_ndi(source: &str) -> bool {
    match input_kind(source) {
        InputKind::Network => true,
        InputKind::Device(_) | InputKind::AirPlay => false,
    }
}

/// Whether a source is the AirPlay input.
pub fn is_airplay(source: &str) -> bool {
    match input_kind(source) {
        InputKind::AirPlay => true,
        InputKind::Network | InputKind::Device(_) => false,
    }
}

/// How long the finder looks for sources after `inputs` asks (a page asks again
/// every few seconds while its chooser is open).
pub const ASKED_LOOKS: Duration = Duration::from_secs(15);

/// What a page calls a source: a short word of letters and digits made from its name, which a
/// page can put in an action and send back whatever the name holds (commas, colons, slashes).
pub fn page_id(source: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    ("video input", source).hash(&mut hasher);
    format!("in{:016x}", hasher.finish())
}

/// A device found, as its source.
fn device_source(device: &sp_capture::Device) -> String {
    let how = match device.how {
        sp_capture::How::Usb => "usb",
        sp_capture::How::Card => "card",
        sp_capture::How::BuiltIn => "builtin",
        sp_capture::How::Other => "other",
    };
    sp_model::capture_source(how, &device.name, &device.id)
}

/// The device among `devices` (sources) that a capture input means: the one with its id; or,
/// when none has (a USB device plugged into another socket has another id), the only one with
/// its name, as `sp_capture::resolve` finds it.
fn device_of<'a>(source: &str, devices: &'a [String]) -> Option<&'a str> {
    let input = sp_model::capture_input(source)?;
    let of = |device: &'a String| sp_model::capture_input(device).map(|its| (device.as_str(), its));
    if let Some((device, _)) = devices.iter().filter_map(of).find(|(_, its)| its.id == input.id) {
        return Some(device);
    }
    let mut named = devices.iter().filter_map(of).filter(|(_, its)| its.name == input.name);
    let (first, _) = named.next()?;
    named.next().is_none().then_some(first)
}

impl NdiView {
    /// No NDI runtime was found on this computer.
    pub fn not_installed(&self) -> bool {
        self.not_installed
    }

    /// No NDI here yet, and the app is making it ready by itself: an NDI source asked for now
    /// is shown once it is ready (the app keeps the request), and nothing is refused for it.
    pub fn getting_ready(&self) -> bool {
        self.not_installed && self.getting_ready
    }

    /// Whether a Show of this media item is kept until NDI is ready, rather than refused: a
    /// source on the network, while [`NdiView::getting_ready`].
    pub fn keeps_show_of(&self, item: &sp_model::MediaItem) -> bool {
        self.getting_ready() && item.ndi_source().is_some_and(needs_ndi)
    }

    pub fn unavailable(&self) -> bool {
        self.not_installed || self.finder_failure.is_some()
    }

    /// Whether a source can't be had at all here: an NDI source without NDI, or AirPlay
    /// without the part that receives it. A capture input needs nothing installed.
    pub fn unavailable_for(&self, source: &str) -> bool {
        match input_kind(source) {
            InputKind::Network => self.unavailable(),
            InputKind::Device(_) => false,
            InputKind::AirPlay => self.airplay.is_none(),
        }
    }

    /// Every input the window that chooses one offers: the network's first, then this
    /// computer's, then AirPlay.
    pub fn inputs(&self) -> impl Iterator<Item = &String> {
        self.sources.iter().chain(self.devices.iter()).chain(self.airplay.iter().map(|airplay| &airplay.source))
    }

    /// Lists each device under the source a tile already keeps for it (`kept`: the media
    /// bin's inputs), where that differs: a device plugged into another socket has another
    /// id, and its tile still means it by its name. Its card in the window that chooses an
    /// input is then the tile's own input (ticked, and one receiver), not a second way into
    /// the same device, which would take the device from the first.
    pub fn list_devices_as_kept<'a>(&mut self, kept: impl Iterator<Item = &'a str>) {
        let kept: Vec<&str> = kept.filter(|source| is_device(source)).collect();
        for source in &kept {
            let Some(device) = device_of(source, &self.devices) else { continue };
            // A device listed under a tile's source already stays that tile's.
            if device != *source
                && !kept.contains(&device)
                && let Some(at) = self.devices.iter().position(|listed| listed == device)
            {
                self.devices[at] = (*source).to_owned();
            }
        }
    }

    /// Whether a source is there now: an NDI source found on the network, or a capture input
    /// whose device is on this computer. AirPlay is, whether or not anyone shows a screen.
    pub fn found(&self, source: &str) -> bool {
        match input_kind(source) {
            InputKind::Network => self.sources.iter().any(|name| name == source),
            InputKind::Device(_) => device_of(source, &self.devices).is_some(),
            InputKind::AirPlay => self.airplay.is_some(),
        }
    }

    /// Whether a source's kind has been looked for long enough to say one isn't there.
    pub fn looked_for(&self, source: &str) -> bool {
        match input_kind(source) {
            InputKind::Network => self.looked,
            InputKind::Device(_) => self.devices_looked,
            InputKind::AirPlay => true,
        }
    }

    /// Why a capture input gives no picture now, if it gives none: what its receiver says, or,
    /// with no receiver, that its device isn't connected.
    pub fn why(&self, source: &str) -> Option<Why> {
        if !is_device(source) {
            return None;
        }
        let said = self.troubled.iter().find(|(name, _)| name == source).map(|(_, why)| *why);
        said.or_else(|| (self.devices_looked && !self.found(source)).then_some(Why::NotConnected))
    }

    /// Whether a source wanted has no picture now and won't until something changes: it
    /// stopped sending, or isn't there.
    pub fn gone(&self, source: &str) -> bool {
        self.is_stopped(source) || (self.looked_for(source) && !self.found(source))
    }

    /// Why a video input can't be shown now, in words. AirPlay only while a device shows its
    /// screen: shown with none, the next device's would come on the screens by itself.
    pub fn media_reason(&self, item: &sp_model::MediaItem) -> Option<std::borrow::Cow<'static, str>> {
        item.ndi.as_ref()?;
        if let Some(source) = item.ndi_source() {
            match input_kind(source) {
                InputKind::Network => {}
                InputKind::Device(_) => {
                    return (self.devices_looked && !self.found(source))
                        .then(|| t("media.capture.missing", "Not connected to this computer").into());
                }
                InputKind::AirPlay => {
                    return match &self.airplay {
                        None => Some(crate::mirror::no_program_words().into()),
                        Some(airplay) if !airplay.on => Some(t("inputs.airplay.off", "AirPlay is switched off").into()),
                        Some(airplay) if airplay.device.is_none() => Some(airplay.how().into()),
                        Some(_) => None,
                    };
                }
            }
        }
        self.ndi_reason(item).map(std::borrow::Cow::Borrowed)
    }

    /// The same, for an item over NDI, or with no input chosen.
    fn ndi_reason(&self, item: &sp_model::MediaItem) -> Option<&'static str> {
        match item.ndi_source() {
            Some(_) if self.getting_ready() => Some(getting_ready_words()),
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

    /// Takes back that no picture came in time, where another notice says why.
    pub(crate) fn hush(&mut self, notices: &mut crate::notices::Notices) {
        if let Some((_, wait)) = self.0.as_mut().filter(|(source, _)| is_device(source))
            && let Some(text) = wait.notice.take()
        {
            notices.withdraw(&text);
        }
    }

    pub fn keeps(&self) -> bool {
        self.0.as_ref().is_some_and(|(_, wait)| wait.keeps())
    }

    /// Whether `source`, on the Media layer, may still give its picture in time: the limit
    /// hasn't passed, its wait hasn't begun (it was put there a moment ago), or it had a picture
    /// and is being `connected_again` ([`Inputs::connecting`]).
    pub(crate) fn waits_for(&self, source: &str, connected_again: bool) -> bool {
        self.0
            .as_ref()
            .is_none_or(|(name, wait)| name != source || wait.keeps() || (connected_again && !wait.overdue()))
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
                let name = crate::i18n::quoted(ndi_short_name(source));
                let text = match input_kind(source) {
                    InputKind::AirPlay => t(
                        "notices.airplay.no_picture",
                        "The device showing its screen hasn\u{2019}t sent a picture within two seconds, so the screens went on without it. It will show as soon as a picture arrives.",
                    )
                    .to_owned(),
                    InputKind::Device(_) => tf(
                        "notices.capture.no_picture",
                        "{source} hasn’t given a picture within two seconds, so the screens went on without it. It will show as soon as a picture arrives.",
                        &[("source", &name)],
                    ),
                    InputKind::Network => tf(
                        "notices.ndi.no_picture",
                        "NDI {source} hasn’t sent a picture within two seconds, so the screens went on without it. It will show as soon as a picture arrives.",
                        &[("source", &name)],
                    ),
                };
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

/// What kind of input `source` is, as pages are told it.
pub(crate) fn page_kind(source: &str) -> &'static str {
    match input_kind(source) {
        InputKind::Network => "network",
        InputKind::Device(_) => "device",
        InputKind::AirPlay => "airplay",
    }
}

/// The receiver only tries the lock, so a mute or source change never stalls capture.
type AudioSlot = Arc<Mutex<Option<crate::audio::live::Writer>>>;

/// What receives a source: NDI's receiver, or a capture device's.
enum Incoming {
    Ndi(sp_ndi::Incoming),
    Capture(sp_capture::Incoming),
    /// What `mirror` receives, looked at: letting go of it ends nothing.
    AirPlay(Arc<crate::mirror::Shared>),
}

impl From<sp_ndi::Incoming> for Incoming {
    fn from(incoming: sp_ndi::Incoming) -> Incoming {
        Incoming::Ndi(incoming)
    }
}

impl From<sp_capture::Incoming> for Incoming {
    fn from(incoming: sp_capture::Incoming) -> Incoming {
        Incoming::Capture(incoming)
    }
}

/// What a receiver says of its source.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Heard {
    /// Still connecting, or open with nothing come yet.
    Starting,
    /// Pictures are coming.
    Receiving,
    /// Not there, or not usable: a capture device says why at once; an NDI source that
    /// doesn't answer says nothing more.
    Away(Option<Why>),
}

impl Incoming {
    fn heard(&self) -> Heard {
        match self {
            Incoming::Ndi(incoming) => match incoming.state() {
                sp_ndi::IncomingState::Starting => Heard::Starting,
                sp_ndi::IncomingState::Receiving => Heard::Receiving,
                sp_ndi::IncomingState::Waiting | sp_ndi::IncomingState::Failed(_) => Heard::Away(None),
            },
            Incoming::Capture(incoming) => Self::heard_of(&incoming.state()),
            Incoming::AirPlay(shared) => {
                if shared.has_picture() {
                    Heard::Receiving
                } else {
                    Heard::Starting
                }
            }
        }
    }

    /// What a capture device's receiver says, as the app takes it.
    fn heard_of(state: &sp_capture::State) -> Heard {
        match state {
            sp_capture::State::Starting | sp_capture::State::Open => Heard::Starting,
            sp_capture::State::Receiving => Heard::Receiving,
            sp_capture::State::NotConnected => Heard::Away(Some(Why::NotConnected)),
            sp_capture::State::Failed(sp_capture::Problem::InUse) => Heard::Away(Some(Why::InUse)),
            sp_capture::State::Failed(sp_capture::Problem::Refused) => Heard::Away(Some(Why::Refused)),
            sp_capture::State::Failed(sp_capture::Problem::Restricted) => Heard::Away(Some(Why::Restricted)),
            sp_capture::State::Failed(sp_capture::Problem::NotAnswered) => Heard::Away(Some(Why::Asking)),
            sp_capture::State::Failed(_) => Heard::Away(Some(Why::Failed)),
        }
    }

    fn capture_state(&self) -> Option<sp_capture::State> {
        match self {
            Incoming::Capture(incoming) => Some(incoming.state()),
            Incoming::Ndi(_) | Incoming::AirPlay(_) => None,
        }
    }

    /// The pictures received and dropped, where the receiver counts both.
    fn pictures(&self) -> Option<(u64, u64)> {
        match self {
            Incoming::Ndi(incoming) => incoming.pictures(),
            Incoming::Capture(_) => None,
            Incoming::AirPlay(shared) => shared.frames().map(|frames| frames.counts()),
        }
    }
}

/// One connection, which can be replaced without losing the source's picture or status.
struct Connection {
    incoming: Incoming,
    active: Arc<Mutex<bool>>,
    audio: Option<AudioSlot>,
    capture_source: Option<Arc<str>>,
    /// Its pictures go to the source's [`LiveSource`], as a video's planes (`Way::planes`).
    planes: bool,
}

impl Drop for Connection {
    fn drop(&mut self) {
        if let Ok(mut active) = self.active.lock() {
            *active = false;
        }
        if let Some(source) = &self.capture_source {
            capture_frames::forget(source);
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

    /// How `source` is received when the light stream would do (`light`), its pictures as a
    /// video's planes where `planes` ([`Way::on_planes`]). A capture device has one stream,
    /// whatever shows it, so it is never connected again for another; and its picture comes
    /// without sound, never as planes. So with AirPlay, whose pictures come the one way
    /// `mirror` receives them.
    fn for_source(source: &str, light: bool, planes: bool) -> Way {
        match input_kind(source) {
            InputKind::Network => Way::on_planes(light, planes),
            InputKind::Device(_) | InputKind::AirPlay => Way { light: false, sound: false, planes: false },
        }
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
    /// The lasting notice raised for this receiver's current capture failure.
    logged: Option<String>,
    /// Its pictures as a video's planes, while it is received so (`Way::planes`).
    live: Arc<LiveSource>,
    /// AirPlay's picture the thumbnail was last made of, by its number, and when.
    sampled: Option<(u64, Instant)>,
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

    /// Takes in what `mirror` has of the device showing its screen. A device that has gone is
    /// no source that stopped: `mirror` says so, and takes its screen off.
    fn look_at_airplay(&mut self, shared: &crate::mirror::Shared, worker: impl FnOnce() -> SyncSender<ThumbnailJob>) {
        let newest = shared.newest();
        self.had_picture = newest.is_some();
        self.full_picture = self.had_picture;
        if let Ok(mut signal) = self.signal.lock() {
            signal.picture = shared.size().map(|size| (size, None));
        }
        let now = Instant::now();
        let Some((number, picture)) = newest else {
            self.sampled = None;
            if let Ok(mut thumbnail) = self.thumbnail.newest.lock() {
                *thumbnail = None;
            }
            return;
        };
        let due = self.sampled.is_none_or(|(last, at)| last != number && now.duration_since(at) >= THUMBNAIL_EVERY);
        if due
            && self.thumbnail.wanted.load(Ordering::Relaxed)
            && worker().try_send(ThumbnailJob::Ndi(Arc::clone(&self.thumbnail), picture)).is_ok()
        {
            self.sampled = Some((number, now));
        }
    }

    fn stopped_now(&mut self, shown: bool) -> bool {
        let tell = shown && self.had_picture && !self.told;
        self.told |= tell;
        tell
    }

    fn report_capture_failure(&mut self, state: &sp_capture::State, report: &mut Report) {
        use sp_capture::State;
        let only = self.thumbnail.only.load(Ordering::Relaxed);
        // Said by one notice for all the cameras, with a key (`camera_access`).
        let access = crate::camera_access::heard_from(state);
        report.camera = crate::camera_access::worse(report.camera, access);
        report.camera_used |= !only && access.blocked();
        if only
            || access.problem().is_some()
            || *state == State::Receiving
            || (*state == State::NotConnected && self.had_picture)
        {
            report.withdrawn.extend(self.logged.take());
        } else if let Some(reason) = capture_open_reason(state) {
            let notice = capture_retry_notice(&self.source, &reason, crate::CaptureVisibility::Screens);
            if self.logged.as_ref() != Some(&notice) {
                if let State::Failed(sp_capture::Problem::Other(detail)) = state {
                    crate::applog::event("capture", detail);
                }
                report.withdrawn.extend(self.logged.replace(notice.clone()));
                report.failed.push(notice);
            }
        }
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
    /// Looks for this computer's cameras and capture cards, while an input is wanted or chosen.
    devices: Option<sp_capture::Finder>,
    /// What `mirror` receives of a screen shown by AirPlay.
    airplay: Arc<crate::mirror::Shared>,
    #[cfg(test)]
    connect_fake_capture: Option<fn(&str) -> Connection>,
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
    /// Notices for capture devices that couldn't be opened, once for each reason.
    pub failed: Vec<String>,
    /// Lasting capture notices to take back.
    pub withdrawn: Vec<String>,
    /// What the cameras' receivers say of the permission to use them, and whether one the
    /// screens want is refused.
    pub camera: sp_capture::Access,
    pub camera_used: bool,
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

pub(crate) fn want(source: &str, light: bool, into: &mut Vec<(String, bool)>) {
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

/// The sources wanted by visible NDI tiles and by the Add Video Input cards. Camera tiles
/// can sample an existing connection, but only the cards request one on their own.
pub fn previews(mut tiles: Vec<String>, cards: Option<&[String]>) -> Vec<String> {
    tiles.retain(|source| !is_device(source));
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

/// What is said of an NDI source asked for while the app makes NDI ready by itself
/// ([`NdiView::getting_ready`]): in the reply to `sp` and a page, and as the reason it isn't
/// shown yet.
pub fn getting_ready_words() -> &'static str {
    t("media.ndi.getting_ready", "Getting NDI ready\u{2026}")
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
    let name = ndi_short_name(source);
    match input_kind(source) {
        InputKind::Device(_) => tf(
            "notices.capture.stopped",
            "{source} stopped giving a picture. The screens show without it until it is back.",
            &[("source", &crate::i18n::quoted(name))],
        ),
        InputKind::Network => tf(
            "notices.ndi.stopped",
            "NDI {source} stopped sending. Its slides show without it until it is back.",
            &[("source", &crate::i18n::quoted(name))],
        ),
        // (`mirror` says it, with the device's own name; this source never counts as stopped.)
        InputKind::AirPlay => tf("mirror.stopped", "{name} stopped showing its screen.", &[("name", name)]),
    }
}

pub(crate) fn capture_open_notice(source: &str, reason: &str) -> String {
    tf(
        "notices.capture.open_failed",
        "SoftPresenter couldn't open the camera {name}: {reason}",
        &[("name", ndi_short_name(source)), ("reason", reason)],
    )
}

pub(crate) fn capture_retry_notice(source: &str, reason: &str, visibility: crate::CaptureVisibility) -> String {
    use crate::CaptureVisibility::{Hidden, Preview, Screens};

    let failure = capture_open_notice(source, reason);
    let retry = match visibility {
        Screens => t("notices.capture.keep_trying", "It stays on the screens and SoftPresenter keeps trying."),
        Preview => t(
            "notices.capture.keep_trying_preview",
            "It stays selected for the Program preview only and SoftPresenter keeps trying.",
        ),
        Hidden => return format!("{}.", failure.trim_end_matches('.')),
    };
    format!("{}. {retry}", failure.trim_end_matches('.'))
}

pub(crate) fn capture_open_reason(state: &sp_capture::State) -> Option<std::borrow::Cow<'static, str>> {
    use sp_capture::{Problem, State};
    let reason = match state {
        State::NotConnected | State::Failed(Problem::MissingDevice) => {
            t("media.capture.missing", "Not connected to this computer")
        }
        State::Failed(Problem::InUse) => {
            t("notices.capture.in_use", "Another app is using it. Close that app and try again.")
        }
        State::Failed(problem @ (Problem::Refused | Problem::Restricted | Problem::NotAnswered)) => {
            crate::camera_access::reason(problem)?
        }
        State::Failed(Problem::DetailsNotFound) => t(
            "notices.capture.details_missing",
            "Windows couldn't find the camera's details. Close other apps using the camera, then unplug it and plug it back in.",
        ),
        State::Failed(Problem::UnsupportedFormat) => {
            t("notices.capture.unsupported_format", "The camera doesn't offer pictures SoftPresenter can read.")
        }
        State::Failed(Problem::Unavailable) => {
            t("notices.capture.unavailable", "Camera support isn't available on this computer.")
        }
        State::Failed(Problem::NoMediaFoundation) => t(
            "notices.capture.no_media_pack",
            "This Windows came without its media features, which cameras need. Add the Media Feature Pack in Windows' Settings, under Optional features, then restart the computer.",
        ),
        State::Failed(Problem::Windows(reason)) => return Some(crate::i18n::quoted(reason).into()),
        State::Failed(Problem::Other(_)) => {
            t("notices.capture.other_error", "The system reported an error. The log says what went wrong.")
        }
        _ => return None,
    };
    Some(reason.into())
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
    want_media(next.filter(|source| !is_device(source)), &mut wanted);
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

/// Whether a source being received counts as not there: a capture device that says why it is
/// away, at once; an NDI source that doesn't answer, or isn't among those found (`listed`: it
/// is, or the finder hasn't had its time, or it is a capture device) and isn't sending, once
/// its grace is over. It counts the same as one that has gone quiet.
fn is_missing(heard: &Heard, in_grace: bool, listed: bool) -> bool {
    match heard {
        Heard::Away(Some(_)) => true,
        Heard::Away(None) => !in_grace,
        Heard::Starting => !in_grace && !listed,
        Heard::Receiving => false,
    }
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
        for job in receive {
            crate::main_pool::pass(|| match job {
                ThumbnailJob::Ndi(thumbnail, picture) => {
                    let picture = picture.shrunk(320);
                    if let Ok(mut newest) = thumbnail.newest.lock() {
                        *newest = Some(picture);
                    }
                }
                ThumbnailJob::Capture { source, thumbnail, frame, active } => {
                    let Some(picture) = frame.thumbnail() else { return };
                    if let Ok(active) = active.lock()
                        && *active
                    {
                        sp_render::show_input_thumbnail(&source, picture.clone());
                        if thumbnail.wanted.load(Ordering::Relaxed)
                            && let Ok(mut newest) = thumbnail.newest.lock()
                        {
                            *newest = Some(picture);
                        }
                    }
                }
            });
        }
    });
    send
}

/// What a receiver writes as its source comes in: its thumbnails, what its stream says, and its
/// pictures as a video's planes when it is received so.
type Kept = (Arc<Thumbnail>, Arc<Mutex<Signal>>, Arc<LiveSource>);

/// Keeps wanted capture frames in the format the screens upload, with a separate sample
/// for the media tiles and editor.
fn connect_capture(
    source: &str,
    input: sp_model::CaptureInput<'_>,
    (thumbnail, signal, _): &Kept,
    worker: SyncSender<ThumbnailJob>,
) -> Connection {
    let active = Arc::new(Mutex::new(true));
    let enabled = Arc::clone(&active);
    let thumbnail = Arc::clone(thumbnail);
    let seen = Arc::clone(signal);
    let name: Arc<str> = Arc::from(source);
    let source_name = Arc::clone(&name);
    let mut sampled: Option<Instant> = None;
    let on_video = move |video: &sp_capture::Picture<'_>| {
        let due = sampled.is_none_or(|at| video.arrived.duration_since(at) >= THUMBNAIL_EVERY);
        let only = thumbnail.only.load(Ordering::Relaxed);
        let made = if only && !due { None } else { capture_frames::Frame::new(video).map(Arc::new) };
        let ready = video.arrived.elapsed();
        // Only tried: the window reading it never holds a picture up.
        if let Ok(mut signal) = seen.try_lock() {
            signal.picture = Some(((video.width, video.height), video.rate));
            signal.format = Some(video.format);
            if made.is_some() && !only {
                signal.delay.add(video.age, ready);
            }
        }
        let Some(frame) = made else { return };
        // A callback already in flight from a replaced receiver cannot publish over its successor.
        if let Ok(allowed) = enabled.lock()
            && *allowed
        {
            if !only {
                capture_frames::publish(Arc::clone(&name), Arc::clone(&frame));
            }
            let taken = video.arrived.checked_sub(video.age.unwrap_or_default()).unwrap_or(video.arrived);
            // Only frames for the screens wake their thread or carry a timestamp for its log.
            sp_render::note_input_picture(&name, (!only).then_some(taken));
            if due {
                sampled = Some(video.arrived);
                let _ = worker.try_send(ThumbnailJob::Capture {
                    source: Arc::clone(&name),
                    thumbnail: Arc::clone(&thumbnail),
                    frame,
                    active: Arc::clone(&enabled),
                });
            }
        }
    };
    let mut connected = connection(Way::for_source(source, false, false), active, |_| {
        sp_capture::Incoming::start(input.id, input.name, on_video)
    });
    connected.capture_source = Some(source_name);
    connected
}

fn connect(
    source: &str,
    way: Way,
    kept: &Kept,
    airplay: &Arc<crate::mirror::Shared>,
    worker: SyncSender<ThumbnailJob>,
) -> Connection {
    match input_kind(source) {
        InputKind::Network => {}
        InputKind::Device(input) => return connect_capture(source, input, kept, worker),
        InputKind::AirPlay => {
            return connection(way, Arc::new(Mutex::new(true)), |_| Incoming::AirPlay(Arc::clone(airplay)));
        }
    }
    let (thumbnail, signal, live) = kept;
    let active = Arc::new(Mutex::new(true));
    let enabled = Arc::clone(&active);
    let thumbnail = Arc::clone(thumbnail);
    let live = Arc::clone(live);
    live.frames.set_source(source);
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
            let colours = sp_video::Colours { matrix: sp_video::Matrix::unnamed(h), full_range: false };
            let stamped =
                video.timestamp.and_then(|stamp| sp_video::stamp_instant(stamp, now, std::time::SystemTime::now()));
            live.frames.put_planes(w, h, colours, stamped, |luma, chroma| {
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
                    let _ = worker.try_send(ThumbnailJob::Ndi(Arc::clone(&thumbnail), small.clone()));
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
                    let _ = worker.try_send(ThumbnailJob::Ndi(Arc::clone(&thumbnail), picture.clone()));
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
fn connection<I: Into<Incoming>>(
    way: Way,
    active: Arc<Mutex<bool>>,
    start: impl FnOnce(Option<&AudioSlot>) -> I,
) -> Connection {
    let audio: Option<AudioSlot> = way.sound.then(|| Arc::new(Mutex::new(None)));
    let incoming = start(audio.as_ref()).into();
    Connection { incoming, active, audio, capture_source: None, planes: way.planes }
}

/// Whether the screens are on a display's planes, with the display's memory to write a video's
/// pictures into (a box with no window system): the only place an NDI source's pictures go as a
/// video's planes (`Way::planes`).
pub(crate) fn planes_route() -> bool {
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
    /// Nothing received yet; `airplay` is what `mirror` will receive.
    pub(crate) fn with_airplay(airplay: Arc<crate::mirror::Shared>) -> Inputs {
        Inputs { airplay, ..Inputs::default() }
    }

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
        report.showing_video = installed && shown.iter().any(|(source, _)| needs_ndi(source));
        // Discover while needed. During the linger the finder can keep its results, but
        // the window need only wake once to stop it.
        // (AirPlay is not looked for: who shows a screen finds this computer.)
        let sought = wanted.iter().map(|(source, _)| source).chain(previews).any(|source| !is_airplay(source));
        let discovering = choosing || sought;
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
        // This computer's cameras and capture cards are looked for as long as the network's
        // sources are, with or without NDI installed.
        if sp_capture::possible() && self.finder_wanted_until.is_some_and(|until| until > now) {
            self.devices.get_or_insert_with(sp_capture::Finder::start);
        } else {
            self.devices = None;
        }
        let listed = self.devices.as_ref().and_then(sp_capture::Finder::devices);
        // Where there can be none (Linux), that is known without looking.
        let devices_looked = listed.is_some() || !sp_capture::possible();
        let devices: Vec<String> = listed.unwrap_or_default().iter().map(device_source).collect();
        // What a box or the Media layer shows takes every picture; a tile's or a card's alone
        // takes only its thumbnails'.
        let used: Vec<String> = wanted.iter().map(|(source, _)| source.clone()).collect();
        for source in previews {
            // A chooser card's device is received while it is on this computer; one taken
            // out is found, and received again, by the finder.
            let there = match input_kind(source) {
                InputKind::Network => {
                    sources.contains(source) || (!looked && self.receiving.iter().any(|have| have.source == *source))
                }
                InputKind::Device(_) => device_of(source, &devices).is_some(),
                InputKind::AirPlay => true,
            };
            if there {
                want(source, true, &mut wanted);
            }
        }
        if !installed {
            wanted.retain(|(source, _)| !needs_ndi(source));
        }
        report.discover_at = next_look(
            (finder_wanted && finder_failure.is_none()) || self.devices.is_some(),
            (!wanted.is_empty(), discovering),
            self.finder_wanted_until,
            now,
        );

        self.let_go_unwanted(&wanted, &mut report);
        // Pictures as a video's planes, for the Media layer's source alone, on planes only.
        let on_planes = planes_route();
        let (on_media, held_media, next_media) = media;
        for (source, light) in wanted {
            let preview = is_device(&source) || previews.contains(&source);
            let media_only = [on_media, held_media, next_media].contains(&Some(source.as_str()))
                && !boxes.iter().any(|(name, _)| *name == source);
            let way = Way::for_source(&source, light, on_planes && media_only);
            let light = way.light;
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
                    let airplay = Arc::clone(&self.airplay);
                    have.connect_again(way, in_a_box, now, || connect(&source, way, &kept, &airplay, worker));
                }
                continue;
            }
            let kept: Kept = Default::default();
            kept.0.wanted.store(preview, Ordering::Relaxed);
            kept.0.only.store(!used.contains(&source), Ordering::Relaxed);
            // (`mirror` tells the renderer of its own.)
            if !is_airplay(&source) {
                sp_render::set_ndi_receiving(&source, true, false);
            }
            let connection = self.connect_new(&source, way, &kept);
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
                logged: None,
                live,
                sampled: None,
            });
        }

        let mut stopped = Vec::new();
        let mut troubled = Vec::new();
        for receiving in &mut self.receiving {
            if is_airplay(&receiving.source) {
                let had = receiving.had_picture;
                let thumbnails = &mut self.thumbnails;
                receiving.look_at_airplay(&self.airplay, || thumbnails.get_or_insert_with(thumbnail_worker).clone());
                if receiving.had_picture && !had {
                    report.first.push(receiving.source.clone());
                }
                continue;
            }
            let incoming = &receiving.connection.as_ref().expect("connected source").incoming;
            let capture_state = incoming.capture_state();
            let heard = capture_state.as_ref().map_or_else(|| incoming.heard(), Incoming::heard_of);
            let sending = heard == Heard::Receiving;
            let in_grace = now.duration_since(receiving.since) < GRACE;
            let capture = is_device(&receiving.source);
            let missing = is_missing(&heard, in_grace, capture || !looked || found.contains(&receiving.source));
            if let Some(state) = capture_state {
                receiving.report_capture_failure(&state, &mut report);
            }
            sp_render::set_ndi_receiving(&receiving.source, true, missing);
            if sending && !receiving.had_picture {
                receiving.had_picture = true;
                report.first.push(receiving.source.clone());
            }
            receiving.full_picture |= sending && !receiving.light;
            let quiet = sp_render::ndi_quiet(&receiving.source).is_some_and(|quiet| quiet >= sp_render::NDI_HOLD);
            let is_stopped = missing || (!in_grace && quiet);
            if is_stopped && capture {
                let why = match heard {
                    Heard::Away(Some(why)) => why,
                    _ => Why::NoSignal,
                };
                troubled.push((receiving.source.clone(), why));
            }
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
        let view = NdiView {
            sources,
            not_installed: !installed,
            getting_ready: false,
            finder_failure,
            looked,
            stopped,
            look_again: false,
            devices,
            devices_looked,
            troubled,
            airplay: None,
        };
        (view, report)
    }

    fn connect_new(&mut self, source: &str, way: Way, kept: &Kept) -> Connection {
        #[cfg(test)]
        if is_device(source)
            && let Some(connect_fake) = self.connect_fake_capture
        {
            return connect_fake(source);
        }
        connect(source, way, kept, &self.airplay, self.thumbnails.get_or_insert_with(thumbnail_worker).clone())
    }

    pub(crate) fn capture_state(&self, source: &str) -> Option<sp_capture::State> {
        let have = self.receiving.iter().find(|have| have.source == source)?;
        have.connection.as_ref()?.incoming.capture_state()
    }

    /// Lets every source go that nothing wants now (a tile scrolled away, the window that
    /// chooses an input closed): its receiver is dropped, and with it its stream.
    fn let_go_unwanted(&mut self, wanted: &[(String, bool)], report: &mut Report) {
        self.receiving.retain_mut(|have| {
            let keep = wanted.iter().any(|(source, _)| *source == have.source);
            if !keep {
                report.withdrawn.extend(have.logged.take());
                drop(have.connection.take());
                match input_kind(&have.source) {
                    InputKind::Network => sp_render::set_ndi_receiving(&have.source, false, false),
                    InputKind::Device(_) => sp_render::forget_ndi(&have.source),
                    // A box may show it still: `mirror` tells the renderer.
                    InputKind::AirPlay => {}
                }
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
            format: signal.format,
        })
    }

    /// How long a capture device's pictures took on their way in, since this was last asked.
    pub fn take_delay(&self, source: &str) -> Delay {
        let have = self.receiving.iter().find(|have| have.source == source);
        have.and_then(|have| have.signal.lock().ok().map(|mut signal| std::mem::take(&mut signal.delay)))
            .unwrap_or_default()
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
        if is_airplay(source) {
            return self.airplay.frames().map(sp_video::Frames::Live);
        }
        let planes = have.connection.as_ref().is_some_and(|connection| connection.planes);
        (planes && have.live.now.load(Ordering::Relaxed) && have.live.frames.has_picture())
            .then(|| sp_video::Frames::Live(have.live.frames.clone()))
    }

    /// Whether `source` was connected, or connected again, so short a while ago that a picture not
    /// yet there says nothing.
    pub(crate) fn connecting(&self, source: &str, now: Instant) -> bool {
        self.receiving
            .iter()
            .any(|have| have.source == source && !have.full_picture && now.duration_since(have.since) < GRACE)
    }

    pub fn ready_for_screens(&self, source: &str) -> bool {
        self.receiving.iter().any(|have| have.source == source && have.full_picture)
            && match input_kind(source) {
                InputKind::Device(_) => {
                    capture_frames::newest(source).is_some_and(|frame| frame.arrived.elapsed() < sp_render::NDI_HOLD)
                }
                InputKind::Network | InputKind::AirPlay => sp_render::ndi_ready(source),
            }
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

    /// Whether a source is being received (for AirPlay: looked at).
    pub fn receives(&self, source: &str) -> bool {
        self.receiving.iter().any(|have| have.source == source)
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

    fn airplay(on: bool, device: Option<&str>) -> NdiView {
        let airplay = AirPlay {
            source: sp_model::AIRPLAY_SOURCE.to_owned(),
            on,
            name: "Youth Hall 4F".to_owned(),
            device: device.map(str::to_owned),
        };
        NdiView { not_installed: true, airplay: Some(airplay), ..NdiView::default() }
    }

    fn airplay_tile() -> sp_model::MediaItem {
        let settings =
            sp_model::NdiMedia { source: Some(sp_model::AIRPLAY_SOURCE.to_owned()), ..sp_model::NdiMedia::default() };
        sp_model::MediaItem::ndi(sp_model::Uuid::new_v4(), "AirPlay".to_owned(), settings)
    }

    /// AirPlay is offered once, with or without NDI, and its tile can be shown only while a
    /// device shows its screen: until then it says how to, by the name devices see.
    #[test]
    fn airplays_tile_is_shown_only_while_a_device_shows_its_screen() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let item = airplay_tile();
            let source = item.ndi_source().unwrap();
            let waiting = airplay(true, None);
            assert_eq!(waiting.inputs().filter(|input| *input == source).count(), 1);
            assert!(waiting.found(source) && !waiting.gone(source) && !waiting.unavailable_for(source));
            assert_eq!(
                waiting.media_reason(&item).as_deref(),
                Some("On the iPhone: Control Center, Screen Mirroring, Youth Hall 4F")
            );
            assert_eq!(badge(&waiting, &item), ("Waiting for a device", false));
            let off = airplay(false, None);
            assert_eq!(off.media_reason(&item).as_deref(), Some("AirPlay is switched off"));
            assert_eq!(badge(&off, &item), ("AirPlay is off", false));
            let shown = airplay(true, Some("Anna\u{2019}s iPhone"));
            assert_eq!(shown.media_reason(&item), None);
            assert_eq!(badge(&shown, &item), ("Anna\u{2019}s iPhone", true));
            // A copy without the part that receives it offers nothing, and a tile says so.
            let none = NdiView::default();
            assert!(none.inputs().next().is_none() && none.unavailable_for(source));
            assert!(none.media_reason(&item).is_some());
        });
    }

    /// A tile of AirPlay looks for no NDI source, and asks for none to be installed.
    #[test]
    fn airplay_is_received_without_a_finder() {
        let mut inputs = Inputs::default();
        let source = sp_model::AIRPLAY_SOURCE.to_owned();
        let (_, report) = inputs.sync(&[], (None, None, None), false, true, std::slice::from_ref(&source), &[]);
        assert!(inputs.receives(&source));
        assert!(inputs.finder.is_none() && inputs.devices.is_none() && !report.showing_video);
        assert!(!inputs.ready_for_screens(&source), "nobody shows a screen");
        inputs.sync(&[], (None, None, None), false, true, &[], &[]);
        assert!(!inputs.receives(&source));
    }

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
            logged: None,
            sampled: None,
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
            logged: None,
            sampled: None,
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
            logged: None,
            sampled: None,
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
            logged: None,
            sampled: None,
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
            logged: None,
            sampled: None,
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

    /// What a page is told of the input on the Media layer, from its Show to its return after a
    /// stop: waiting, no picture in time, a late picture, no picture once it stopped, and showing.
    #[test]
    fn a_page_is_told_whether_the_input_on_the_media_layer_has_a_picture() {
        use crate::video_inputs::{PageSignal, Signal};

        let (source, start) = ("PC (Page)", Instant::now());
        let mut notices = crate::notices::Notices::default();
        let mut wait = MediaWait::default();
        let told_when = |wait: &MediaWait, stopped: bool, picture: bool, again: bool| {
            let stopped = if stopped { vec![source.to_owned()] } else { Vec::new() };
            let view = NdiView { sources: vec![source.to_owned()], stopped, looked: true, ..NdiView::default() };
            PageSignal::of(Signal::of(&view, source, picture), wait.waits_for(source, again)).word()
        };
        let told = |wait: &MediaWait, stopped, picture| told_when(wait, stopped, picture, false);
        assert_eq!(told(&wait, false, false), "waiting", "just put there");
        wait.select(Some("PC (Before)"), start, &mut notices);
        assert_eq!(told(&wait, false, false), "waiting", "another's wait says nothing of it");
        wait.select(Some(source), start, &mut notices);
        assert_eq!(told(&wait, false, false), "waiting");
        assert!(wait.check(start + FIRST_PICTURE_LIMIT, |_| false, &mut notices));
        assert_eq!(told(&wait, false, false), "none", "no picture came in time");
        assert_eq!(told_when(&wait, false, false, true), "none", "however lately it was connected");
        assert_eq!(told(&wait, true, false), "none");
        assert!(wait.check(start + FIRST_PICTURE_LIMIT * 2, |_| true, &mut notices));
        assert_eq!(told(&wait, false, true), "showing", "a late picture");
        assert_eq!(told(&wait, true, true), "none", "it stopped, its last picture kept or not");
        assert_eq!(told(&wait, true, false), "none");
        assert_eq!(told(&wait, false, true), "showing", "and came back");
        assert_eq!(told_when(&wait, false, false, true), "waiting", "connected again while it shows");
        assert_eq!(told_when(&wait, true, false, true), "none");
        // NDI gone from the computer while it waits: no picture will come.
        let view = NdiView { not_installed: true, ..NdiView::default() };
        assert_eq!(PageSignal::of(Signal::of(&view, source, false), true).word(), "none");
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
            logged: None,
            sampled: None,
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
                logged: None,
                sampled: None,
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
            logged: None,
            sampled: None,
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

    fn camera(name: &str, id: &str) -> String {
        sp_model::capture_source("usb", name, id)
    }

    /// A camera or a capture card taken out is missing as an NDI source that left is, and back
    /// by itself: its tile says Not connected once this computer's devices have been looked
    /// for, the item can't be taken live meanwhile, and both pass when the device is listed
    /// again, at another socket too (the same name, another id).
    #[test]
    fn an_unplugged_capture_device_is_missing_and_back_when_it_is_listed_again() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let source = camera("USB Capture HDMI", "socket 1");
            let item = sp_model::MediaItem::ndi(
                sp_model::Uuid::new_v4(),
                "USB Capture HDMI".into(),
                sp_model::NdiMedia { source: Some(source.clone()), ..Default::default() },
            );
            // Not looked yet: nothing is said against it.
            let mut view = NdiView::default();
            assert_eq!(badge(&view, &item), ("Looking\u{2026}", false));
            assert_eq!((view.why(&source), view.gone(&source), view.media_reason(&item)), (None, false, None));
            // Looked, and it isn't there.
            view.devices_looked = true;
            assert_eq!(badge(&view, &item), ("Not connected", false));
            assert_eq!(view.why(&source), Some(Why::NotConnected));
            assert!(view.gone(&source));
            assert_eq!(view.media_reason(&item).as_deref(), Some("Not connected to this computer"));
            // Plugged in: there, lit, and it can be taken live. NDI not being installed, or
            // its finder not having looked, says nothing about a device of this computer.
            view.devices = vec![source.clone()];
            view.not_installed = true;
            assert_eq!(badge(&view, &item), ("USB", true));
            assert_eq!((view.why(&source), view.gone(&source), view.media_reason(&item)), (None, false, None));
            assert!(!view.unavailable_for(&source) && view.unavailable_for("PC (Lectern)"));
            // Into another socket: another id, the same name, and it is still this tile's.
            view.devices = vec![camera("USB Capture HDMI", "socket 2")];
            assert_eq!(badge(&view, &item), ("USB", true));
            assert_eq!(device_of(&source, &view.devices), Some(view.devices[0].as_str()));
            // Two alike, neither at its socket: they can't be told apart, so neither is it.
            view.devices.push(camera("USB Capture HDMI", "socket 3"));
            assert_eq!(device_of(&source, &view.devices), None);
            assert_eq!(badge(&view, &item), ("Not connected", false));
            view.devices.push(source.clone());
            assert_eq!(device_of(&source, &view.devices), Some(source.as_str()));
        });
    }

    /// A device plugged into another socket is listed under its tile's own source, so its
    /// card in the window is the tile's input and the device is received once: a second
    /// receiver would take the device from the first.
    #[test]
    fn a_replugged_devices_card_is_its_tiles_own_input_and_it_is_received_once() {
        let tile = camera("USB Capture HDMI", "socket 1");
        let now = camera("USB Capture HDMI", "socket 2");
        let other = camera("Camera", "built in");
        let mut view =
            NdiView { devices: vec![now.clone(), other.clone()], devices_looked: true, ..NdiView::default() };
        let network = "PC (Lectern)";
        view.list_devices_as_kept([network, tile.as_str(), other.as_str()].into_iter());
        assert_eq!(view.devices, [tile.clone(), other.clone()]);
        assert!(view.found(&tile) && view.found(&now), "either way of meaning it finds it");
        // The tile in sight and the window's cards together want its device once.
        let offered: Vec<String> = view.inputs().cloned().collect();
        assert_eq!(previews(vec![tile.clone()], Some(&offered)), [tile.clone(), other.clone()]);
        // Done again (each time the devices are looked at), nothing changes; and a second
        // tile that means the same device another way doesn't take the card from the first.
        let third = camera("USB Capture HDMI", "socket 3");
        view.list_devices_as_kept([tile.as_str(), third.as_str()].into_iter());
        assert_eq!(view.devices, [tile, other]);
    }

    #[test]
    fn a_camera_tile_opens_only_while_its_camera_is_shown() {
        let source = camera("Test camera for receiver lifetime", "fake");
        let mut inputs = Inputs {
            connect_fake_capture: Some(|source| {
                connection(Way::for_source(source, false, false), Arc::new(Mutex::new(true)), |_| {
                    sp_capture::Incoming::idle()
                })
            }),
            ..Inputs::default()
        };
        let empty = (None, None, None);
        inputs.sync(&[], empty, false, false, &[], &[]);
        assert!(!inputs.receiving_any(), "startup opens nothing");

        let tiles = previews(vec![source.clone()], None);
        assert!(tiles.is_empty(), "a camera tile never requests a receiver on its own");
        let ndi = "PC (Network Camera)".to_owned();
        assert_eq!(previews(vec![source.clone(), ndi.clone()], None), [ndi]);
        inputs.sync(&[], empty, true, false, &tiles, &[]);
        assert!(!inputs.receiving_any(), "a visible camera tile opens nothing");

        inputs.sync(&[], (None, None, Some(&source)), true, false, &tiles, &[]);
        assert!(!inputs.receiving_any(), "a playlist does not open the next camera ahead of time");

        inputs.sync(&[], (Some(&source), None, None), true, false, &tiles, &[]);
        assert_eq!(inputs.receiving_sources(), std::slice::from_ref(&source));
        let open = Arc::clone(&inputs.receiving[0].connection.as_ref().expect("open camera").active);
        assert!(*open.lock().unwrap());

        let (_, report) = inputs.sync(&[], empty, true, false, &tiles, &[]);
        assert_eq!(report.dropped, [source]);
        assert!(!inputs.receiving_any());
        assert!(!*open.lock().unwrap(), "taking the camera off drops its connection");
    }

    #[test]
    fn capture_failure_notice_follows_the_live_receiver() {
        use sp_capture::{Problem, State};

        crate::i18n::with_language(crate::i18n::Language::English, || {
            let source = camera("Camera for a notice", "fake");
            let mut inputs = Inputs {
                connect_fake_capture: Some(|source| {
                    connection(Way::for_source(source, false, false), Arc::default(), |_| sp_capture::Incoming::idle())
                }),
                ..Inputs::default()
            };
            inputs.sync(&[], (Some(&source), None, None), false, false, &[], &[]);
            let receiver = &mut inputs.receiving[0];
            let failed = State::Failed(Problem::InUse);
            let mut report = Report::default();
            receiver.thumbnail.only.store(true, Ordering::Relaxed);
            receiver.report_capture_failure(&failed, &mut report);
            assert!(report.failed.is_empty(), "a failure on a chooser card raises no notice");

            receiver.thumbnail.only.store(false, Ordering::Relaxed);
            receiver.report_capture_failure(&failed, &mut report);
            receiver.report_capture_failure(&failed, &mut report);
            let [notice] = report.failed.as_slice() else { panic!("there should be one failure notice") };
            let notice = notice.clone();
            assert!(notice.ends_with("It stays on the screens and SoftPresenter keeps trying."));
            receiver.report_capture_failure(&State::Open, &mut report);
            assert!(report.withdrawn.is_empty(), "opening again still leaves the notice up");
            receiver.report_capture_failure(&State::Receiving, &mut report);
            assert_eq!(report.withdrawn, std::slice::from_ref(&notice));

            let mut report = Report::default();
            receiver.report_capture_failure(&failed, &mut report);
            assert_eq!(report.failed, std::slice::from_ref(&notice));
            receiver.thumbnail.only.store(true, Ordering::Relaxed);
            receiver.report_capture_failure(&failed, &mut report);
            assert_eq!(report.withdrawn, std::slice::from_ref(&notice), "the chooser no longer needs the notice");

            let mut report = Report::default();
            receiver.thumbnail.only.store(false, Ordering::Relaxed);
            receiver.report_capture_failure(&failed, &mut report);
            assert_eq!(report.failed, std::slice::from_ref(&notice));
            inputs.let_go_unwanted(&[], &mut report);
            assert_eq!(report.withdrawn, std::slice::from_ref(&notice));
            assert_eq!(report.dropped, [source]);
        });
    }

    #[test]
    fn camera_failure_notices_use_the_locales_voice() {
        use crate::i18n::{Language, with_language};
        use sp_capture::{Problem, State};

        let source = camera("USB Camera", "fake");
        let reason = |problem| capture_open_reason(&State::Failed(problem)).unwrap();
        with_language(Language::German, || {
            assert!(reason(Problem::InUse).contains("Schließ diese App"));
            assert!(reason(Problem::Refused).contains("Erlaube SoftPresenter"));
            let details = reason(Problem::DetailsNotFound);
            assert!(details.contains("Schließ andere Apps") && details.contains("schließ sie wieder an"));
        });
        with_language(Language::Russian, || {
            let details = reason(Problem::DetailsNotFound);
            assert!(details.starts_with("Windows не смогла"));
            assert!(capture_open_notice(&source, &details).starts_with("SoftPresenter не смог открыть"));
        });
        with_language(Language::Ukrainian, || {
            let details = reason(Problem::DetailsNotFound);
            assert!(details.starts_with("Windows не змогла"));
            assert!(capture_open_notice(&source, &details).starts_with("SoftPresenter не зміг відкрити"));
        });
    }

    /// A Windows without Media Foundation says what to add, in each language, by the name
    /// Microsoft gives it everywhere; its tile says the camera can't be used, not that it isn't
    /// connected.
    #[test]
    fn a_windows_without_its_media_features_says_what_cameras_need() {
        use crate::i18n::{Language, with_language};
        use sp_capture::{Problem, State};

        let state = State::Failed(Problem::NoMediaFoundation);
        let mut said = Vec::new();
        for language in [Language::English, Language::Spanish, Language::Russian, Language::Ukrainian, Language::German]
        {
            let words = with_language(language, || capture_open_reason(&state).expect("a reason").into_owned());
            assert!(words.contains("Media Feature Pack"), "{words}");
            assert!(!said.contains(&words), "in a language of its own: {words}");
            said.push(words);
        }
        assert_eq!(Incoming::heard_of(&state), Heard::Away(Some(Why::Failed)));
    }

    /// What a device's receiver says reaches the tile as a plain reason: held by another
    /// program, not allowed (the tile's hover says where to allow it), or nothing coming.
    #[test]
    fn a_device_in_use_refused_or_silent_says_why_on_its_tile() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            use sp_capture::{Problem, State};
            let heard = Incoming::heard_of;
            assert_eq!(heard(&State::NotConnected), Heard::Away(Some(Why::NotConnected)));
            assert_eq!(heard(&State::Failed(Problem::InUse)), Heard::Away(Some(Why::InUse)));
            assert_eq!(heard(&State::Failed(Problem::Refused)), Heard::Away(Some(Why::Refused)));
            assert_eq!(heard(&State::Failed(Problem::Other("0x80070005".into()))), Heard::Away(Some(Why::Failed)));
            assert_eq!(heard(&State::Open), Heard::Starting);
            assert_eq!(heard(&State::Receiving), Heard::Receiving);
            // A device that says why is missing at once, with no time of grace; one open with
            // nothing come yet isn't (a capture card with no signal can be added and waits).
            assert!(is_missing(&Heard::Away(Some(Why::InUse)), true, true));
            assert!(!is_missing(&Heard::Starting, false, true));
            assert!(!is_missing(&Heard::Receiving, false, true));

            let source = camera("Camera", "one");
            let item = sp_model::MediaItem::ndi(
                sp_model::Uuid::new_v4(),
                "Camera".into(),
                sp_model::NdiMedia { source: Some(source.clone()), ..Default::default() },
            );
            let mut view = NdiView { devices: vec![source.clone()], devices_looked: true, ..NdiView::default() };
            let hint = |view: &NdiView| crate::video_inputs::dark_hint(view, &item).unwrap_or_default();
            assert_eq!((badge(&view, &item), hint(&view)), (("USB", true), "".into()));
            for (why, says, tells) in [
                (Why::InUse, "In use elsewhere", "Another program is using it."),
                (Why::NoSignal, "No signal", "Nothing is coming in on it now."),
                (Why::Failed, "Can\u{2019}t be opened", "the log says why"),
                (
                    Why::Refused,
                    "Not allowed",
                    if cfg!(target_os = "macos") {
                        "Allow it in System Settings, under Privacy & Security, Camera"
                    } else {
                        "Allow it in Settings, under Privacy & security, Camera"
                    },
                ),
            ] {
                view.troubled = vec![(source.clone(), why)];
                assert_eq!(badge(&view, &item), (says, false));
                assert!(hint(&view).contains(tells), "{why:?}: {}", hint(&view));
                assert!(hint(&view).contains("by itself"), "{why:?} comes back by itself: {}", hint(&view));
                // Its device is there, so the item can still be taken live: the picture
                // shows as soon as there is one.
                assert_eq!(view.media_reason(&item), None);
            }
            // Free again: nothing is said.
            view.troubled.clear();
            assert_eq!((badge(&view, &item), hint(&view)), (("USB", true), "".into()));
        });
    }

    /// A capture input is wanted and received through the one system NDI's are: on the Media
    /// layer its receiver starts with or without NDI installed, finds no such device on this
    /// computer, and says so; taken off, it is let go.
    #[test]
    fn a_capture_input_is_received_without_ndi_and_says_its_device_is_not_connected() {
        let source = camera("No such capture device (test)", "no such id (test)");
        let mut inputs = Inputs::default();
        let media = (Some(source.as_str()), None, None);
        let (_, report) = inputs.sync(&[], media, false, false, &[], &[]);
        assert!(!report.showing_video, "no NDI video is showing");
        assert!(inputs.receiving.iter().any(|have| have.source == source), "its receiver started");
        let until = Instant::now() + Duration::from_secs(10);
        let view = loop {
            let (view, _) = inputs.sync(&[], media, false, false, &[], &[]);
            if view.is_stopped(&source) || Instant::now() > until {
                break view;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(view.why(&source), Some(Why::NotConnected));
        assert!(view.is_stopped(&source) && view.gone(&source));
        assert_eq!(inputs.take_delay(&source), Delay::default(), "no picture came");
        let (_, report) = inputs.sync(&[], (None, None, None), false, false, &[], &[]);
        assert_eq!(report.dropped, [source]);
    }

    /// The way in is measured: how old each picture was when it reached the program (where the
    /// driver stamps them) and how long it then took to be ready for the screens.
    #[test]
    fn the_delay_of_a_devices_pictures_is_summed_for_the_log() {
        let ms = Duration::from_millis;
        let mut delay = Delay::default();
        assert_eq!(delay.words(), None, "nothing came, nothing is said");
        delay.add(None, ms(2));
        assert_eq!(delay.words().as_deref(), Some("made ready in 2.0 ms (most 2.0), 1 pictures"));
        delay.add(Some(ms(4)), ms(3));
        delay.add(Some(ms(8)), ms(4));
        assert_eq!(
            delay.words().as_deref(),
            Some("driver to app 6.0 ms (most 8.0), made ready in 3.0 ms (most 4.0), 3 pictures")
        );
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
            assert_eq!(view.media_reason(&item).as_deref(), Some("Not found on the network"));
            view.sources.push("PC (Lectern)".into());
            assert_eq!(badge(&view, &item), ("NDI", true));
            view.sources.clear();
            view.looked = false;
            assert_eq!(badge(&view, &item), ("Looking…", false));
            assert_eq!(view.media_reason(&item), None);
            view.not_installed = true;
            assert_eq!(badge(&view, &item), ("NDI not installed", false));
            assert!(!view.getting_ready() && !view.keeps_show_of(&item));
            // NDI being made ready by the app itself: a Show of it is kept, and said so.
            view.getting_ready = true;
            assert!(view.getting_ready() && view.keeps_show_of(&item));
            assert_eq!(view.media_reason(&item).as_deref(), Some("Getting NDI ready…"));
            let none_chosen = sp_model::MediaItem::ndi(sp_model::Uuid::new_v4(), "None".into(), Default::default());
            assert!(!view.keeps_show_of(&none_chosen), "no source chosen: nothing to keep");
            assert_eq!(view.media_reason(&none_chosen).as_deref(), Some("NDI isn’t installed on this computer"));
            // Once NDI is here, being made ready says nothing more.
            view.not_installed = false;
            assert!(!view.getting_ready() && !view.keeps_show_of(&item));
            assert_eq!(view.media_reason(&item), None);
            view.getting_ready = false;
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
