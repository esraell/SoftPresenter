//! AirPlay: showing an iPhone's, iPad's or Mac's screen. Someone picks SoftPresenter in Screen
//! Mirroring (AirPlay) on their device, and its screen shows in the AirPlay boxes of the slide on
//! screen.
//!
//! Everything that speaks to the device is in a separate program, `softpresenter-mirror`, which
//! sits beside SoftPresenter's own as FFmpeg does: this module only starts it while the feature
//! is switched on (Settings › AirPlay; off until someone switches it on), tells it who may
//! connect, and reads what it says. No network connection is opened here. Between the two:
//!
//! - its standard input takes one JSON object a line: `{"hello":{…}}` first (the name devices
//!   see, a made-up device id, whether to ask), then `{"allow":N}`, `{"deny":N}`,
//!   `{"stop":true}`. Closing it makes the program leave, so it never outlives the app;
//! - its standard error gives one JSON object a line ([`Event`]): listening, a device asks,
//!   connected, stopped, refused, a line for the log, a problem in plain words;
//! - its standard output gives pictures only: a 32-byte header ([`Header`]) and as many bytes
//!   as it says. A thread reads them and hands each to the renderer through the door
//!   NDI sources use (`sp_render::show_mirror`); nothing is queued, the newest wins. The
//!   planes of a box on the screens go to the graphics as a camera's do (`capture_frames`).
//!
//! In the media bin it is one of the video inputs (`ndi_in`, `sp_model::AIRPLAY_SOURCE`): its
//! tile, the Media layer and the thumbnails take what [`Shared`] has. Adding the tile switches
//! this on, and deleting the last one switches it off when no box is left for it either; at a Room
//! box a tile never does either, only the switch itself, which is its admin's.
//!
//! A device can never put itself on a screen: its picture shows only where the operator has put
//! a box and taken the slide live, or has clicked the tile while that device was showing its
//! screen. When it goes, the tile comes off the screens, so another device's screen never
//! comes on in its place ([`Door`]). With "Ask me each time" (the default) the operator is asked
//! in the notices before a device's picture is taken at all. In a quiet run
//! (`SOFTPRESENTER_QUIET`, or one that only saves a picture: the app's own `quiet`) the program
//! is never told to announce itself and listens on this computer only.
//!
//! Unofficial: this works with Apple's Screen Mirroring but isn't made or supported by Apple,
//! and an Apple update may stop it working; Settings says so where it is switched on.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender, TryRecvError};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::control::Reply;
use crate::gear::here::Saver;
use crate::i18n::{quoted, t, tf};
use crate::mirror_sound::DeviceSound;
use crate::outside::Waiting;
use crate::quick_help::Hint;

/// The helper program's name, beside SoftPresenter's own.
const PROGRAM: &str = "softpresenter-mirror";
/// The longest name of a device that is shown or logged, in characters.
const NAME_MOST: usize = 60;
/// The most bytes of a name that can be announced (the helper's `discovery::MAX_NAME_BYTES`).
const ANNOUNCED_MOST: usize = 50;
/// The longest a device's name is in a sentence, in characters.
const NAME_SAID: usize = 40;
/// The most of the helper's lines for the log that wait to be written; more are left out.
const LINES_WAITING: usize = 256;
/// The longest line read from the helper; a longer one is skipped.
const LINE_MOST: u64 = 64 * 1024;
/// The first bytes of a message's header, and its length.
const PICTURE_MARK: &[u8; 4] = b"SPM2";
const HEADER_LEN: usize = 32;
/// The most bytes in one piece of sound: a second of it.
const SOUND_MOST: u32 = 44_100 * 8;
/// The bit in the kind of a picture that comes in parts, and the kind of a part.
const IN_PARTS: u32 = 1 << 31;
const PART: u32 = 32;
/// The smallest and largest side of a picture taken from the helper, and the most bytes.
const SIDE_LEAST: u32 = 16;
const SIDE_MOST: u32 = 4096;
const BYTES_MOST: u64 = 4096 * 2304 * 4;
/// The colours of the planes the helper sends, and of coded pictures.
const COLOURS: sp_video::Colours = sp_video::Colours { matrix: sp_video::Matrix::Bt709, full_range: false };
/// How wide the small picture made of a picture's planes is at most: a tile's.
const SMALL: u32 = 320;
/// How often the renderer is handed that small picture while the screens show the planes.
const SMALL_EVERY: Duration = Duration::from_millis(250);
/// The screens' thread is woken for a picture at most this often.
const WAKE_LEAST: Duration = Duration::from_millis(4);
/// How often a connected device is looked at while its screen is still: the sound output it is to
/// be heard on may still be opening.
const LOOK_EVERY: Duration = Duration::from_millis(500);
/// How long the helper is given to leave by itself once its input is closed.
const LEAVE_WITHIN: Duration = Duration::from_millis(1500);
/// A helper that ran this long before it stopped is started again at once, as if it never failed.
const RAN_WELL: Duration = Duration::from_secs(60);

/// What is kept in `mirror.json` in the data folder. Nothing secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    #[serde(flatten)]
    pub switch: Switch,
    /// The name devices see; empty for "SoftPresenter — <this computer's name>".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Ask the operator each time a device wants to show its screen.
    #[serde(default = "yes")]
    pub ask: bool,
    /// A made-up device id (shaped like a network card's address, never the real one), made
    /// once so that devices see the same receiver from one day to the next.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub device_id: String,
}

fn yes() -> bool {
    true
}

/// AirPlay's one switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "SwitchKept", into = "SwitchKept")]
pub enum Switch {
    /// The helper runs, and (outside a quiet run) devices can find this computer.
    On,
    /// Off, and nobody switched it off: it never was on, or it went with its last tile.
    Resting,
    /// Switched off by somebody at the computer: it stays off until it is switched on there.
    SwitchedOff,
}

/// The switch as the file has it. What a file doesn't say was off by itself counts as switched
/// off by somebody: versions before 1.1 wrote `on` alone.
#[derive(Serialize, Deserialize)]
struct SwitchKept {
    #[serde(default)]
    on: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    off_by_itself: bool,
}

impl From<SwitchKept> for Switch {
    fn from(kept: SwitchKept) -> Switch {
        match (kept.on, kept.off_by_itself) {
            (true, _) => Switch::On,
            (false, true) => Switch::Resting,
            (false, false) => Switch::SwitchedOff,
        }
    }
}

impl From<Switch> for SwitchKept {
    fn from(switch: Switch) -> SwitchKept {
        SwitchKept { on: switch == Switch::On, off_by_itself: switch == Switch::Resting }
    }
}

impl Saved {
    /// What `mirror.json` holds, `None` when there is none: AirPlay was never set up here. One
    /// that can't be read says nothing of who switched it off, so it counts as switched off.
    fn read(file: Option<&str>) -> Saved {
        let Some(text) = file else { return Saved::default() };
        let mut saved = serde_json::from_str::<Saved>(text)
            .unwrap_or_else(|_| Saved { switch: Switch::SwitchedOff, ..Saved::default() });
        saved.name = clean_name(&saved.name);
        if !is_device_id(&saved.device_id) {
            saved.device_id.clear();
        }
        saved
    }

    pub fn is_on(&self) -> bool {
        self.switch == Switch::On
    }

    /// Whether a tile just added switches AirPlay on, by who adds it: the one place that says
    /// so. A page or a phone does only while each device is asked about, so that nobody gets in
    /// without a question because of it, and never what was switched off at the computer.
    fn tile_switches_on(&self, asked: crate::outputs::Asked) -> bool {
        use crate::outputs::Asked;
        match asked {
            Asked::Computer => true,
            Asked::Page | Asked::Device => self.ask && self.switch != Switch::SwitchedOff,
            Asked::Assistant => false,
        }
    }
}

impl Default for Saved {
    fn default() -> Saved {
        Saved { switch: Switch::Resting, name: String::new(), ask: true, device_id: String::new() }
    }
}

/// A made-up device id: six random bytes written as a network card's address, marked as one
/// that no maker gave out (locally administered, for one device).
fn new_device_id() -> String {
    let random = sp_model::Uuid::new_v4();
    let mut bytes = [0_u8; 6];
    bytes.copy_from_slice(&random.as_bytes()[..6]);
    bytes[0] = (bytes[0] | 0x02) & 0xfe;
    bytes.map(|byte| format!("{byte:02X}")).join(":")
}

/// Whether text is a device id as [`new_device_id`] writes one.
fn is_device_id(text: &str) -> bool {
    let parts: Vec<&str> = text.split(':').collect();
    parts.len() == 6 && parts.iter().all(|part| part.len() == 2 && part.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Characters that show nothing themselves, and turn the text round, break its line or hide in
/// it (as `softpresenter-mirror`'s `events::is_hidden`).
fn is_hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{AD}' | '\u{61C}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}' | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}' | '\u{E0000}'..='\u{E007F}')
}

/// A name as it is shown, logged or sent: without control characters and hidden marks, cut to
/// [`NAME_MOST`] characters, with no space at either end. A device's name is only something it
/// says.
pub fn clean_name(name: &str) -> String {
    let kept: String = name.chars().filter(|c| !is_hidden(*c)).take(NAME_MOST).collect();
    kept.trim().to_owned()
}

/// A device's name inside a sentence of ours: in quotation marks, which it can't close itself,
/// and cut short, so that it never reads as our own words.
pub(crate) fn said_name(name: &str) -> String {
    let plain = |c| if matches!(c, '\u{201C}'..='\u{201F}' | '\u{AB}' | '\u{BB}' | '\u{2033}') { '"' } else { c };
    let name = clean_name(name);
    let mut short: String = name.chars().take(NAME_SAID).map(plain).collect();
    if name.chars().count() > NAME_SAID {
        short.truncate(short.trim_end().len());
        short.push('\u{2026}');
    }
    quoted(&short)
}

/// Said under a device's question in the window while an AirPlay box is on the screens (the
/// remote page says it too): letting it in shows its picture there with no click more.
pub(crate) fn at_once() -> &'static str {
    t(
        "mirror.asks.at_once",
        "An AirPlay box is on the screens now, so its picture will show at once, with its sound if the box has Sound on.",
    )
}

/// This computer's name as its owner wrote it ("Front Mac"), for the name devices see.
pub(crate) fn computer_name() -> Option<String> {
    let raw = if cfg!(target_os = "macos") {
        Command::new("/usr/sbin/scutil")
            .args(["--get", "ComputerName"])
            .stdin(Stdio::null())
            .output()
            .ok()
            .filter(|out| out.status.success())
            .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        std::env::var("COMPUTERNAME")
            .ok()
            .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
            .map(|name| name.trim().split('.').next().unwrap_or("").to_owned())
    }?;
    let name = clean_name(&raw);
    (!name.is_empty()).then_some(name)
}

/// The name devices see when none was written: "SoftPresenter — Front Mac".
pub(crate) fn default_name() -> &'static str {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| match computer_name() {
        Some(computer) => clean_name(&format!("SoftPresenter \u{2014} {computer}")),
        None => "SoftPresenter".to_owned(),
    })
}

fn settings_file() -> Option<PathBuf> {
    crate::bible_store::data_dir().map(|dir| dir.join("mirror.json"))
}

/// Where the helper program is: beside SoftPresenter's own program (in the app on a Mac, in the
/// folder on Windows and Linux, in `target/<profile>` for a build from source). Nowhere else:
/// it is only ever SoftPresenter's own.
pub fn helper_program() -> Option<PathBuf> {
    // Testing aid: SOFTPRESENTER_MIRROR_HELPER is a stand-in for it, in a test copy.
    if let Some(stand_in) = crate::testing_aids::var("SOFTPRESENTER_MIRROR_HELPER") {
        return Some(PathBuf::from(stand_in)).filter(|place| place.is_file());
    }
    let file = if cfg!(windows) { format!("{PROGRAM}.exe") } else { PROGRAM.to_owned() };
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    [dir.join(&file), dir.join("../Resources").join(&file)].into_iter().find(|place| place.is_file())
}

/// What is said where the helper isn't there. The Windows package has none yet, so nothing done
/// there would bring it; a Mac's or Linux's package has it, so there it has gone missing.
pub fn no_program_words() -> &'static str {
    if cfg!(windows) {
        t("mirror.problem.not_on_windows", "SoftPresenter can\u{2019}t receive AirPlay on Windows yet.")
    } else {
        t(
            "mirror.problem.no_program",
            "SoftPresenter is missing the part that receives AirPlay. Install SoftPresenter again to get it back.",
        )
    }
}

/// The command line the helper is started with. Nothing a device says, and nothing the operator
/// typed, is ever part of it: the name goes in on its standard input.
fn helper_arguments(ffmpeg: &Path, quiet: bool, port: Option<u16>) -> Vec<std::ffi::OsString> {
    let mut arguments: Vec<std::ffi::OsString> = vec!["--ffmpeg".into(), ffmpeg.into()];
    if quiet {
        arguments.push("--port".into());
        arguments.push(port.unwrap_or(0).to_string().into());
    } else {
        arguments.push("--announce".into());
    }
    arguments
}

/// How the helper is asked for its pictures.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Form {
    /// As a video's two planes: for a display's planes as they are (a Room box), and for a
    /// window less than half the bytes to pass on, only those shown being turned into RGBA.
    #[default]
    Planes,
    /// Still coded, where the computer's own decoder puts them straight into what the
    /// display shows (a Raspberry Pi 4).
    Coded,
}

impl Form {
    fn word(self) -> &'static str {
        match self {
            Form::Planes => "nv12",
            Form::Coded => "h264",
        }
    }

    /// What suits this computer now: `coded` when its decoder has not failed on them.
    fn now(coded: bool) -> Form {
        if coded && crate::ndi_in::planes_route() && sp_video::LiveDecoder::available() {
            Form::Coded
        } else {
            Form::Planes
        }
    }
}

/// The first line the helper is given.
fn hello_line(name: &str, device_id: &str, ask: bool, form: Form) -> String {
    let hello = serde_json::json!({ "name": name, "device_id": device_id, "ask": ask, "pictures": form.word() });
    let mut line = serde_json::json!({ "hello": hello }).to_string();
    line.push('\n');
    line
}

/// What the helper says, a line at a time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// It listens: the control port, the video port, and whether it announced itself.
    Listening { port: u16, video_port: u16, announced: bool },
    /// A device wants to show its screen and waits for an answer.
    Asks { id: u64, name: String },
    /// A device was let in.
    Connected { id: u64, name: String },
    /// The size of the pictures now coming.
    PictureSize { width: u32, height: u32, codec: String },
    /// The sound now coming, by its codec's name.
    Sound { codec: String },
    /// The device's sound can't be played.
    NoSound { id: u64, why: String },
    /// A device that was showing its screen has gone.
    Stopped { id: u64, name: String, why: String },
    /// A device was not let in, and why; `id` is that of its question, if one was asked.
    Refused { id: Option<u64>, name: String, why: String },
    /// A line for the log.
    Log(String),
    /// A problem, in plain words, for the operator.
    Problem(String),
    /// Anything else: logged and otherwise ignored.
    Unknown(String),
}

/// Reads one line of the helper's. A line that is not what is expected is [`Event::Unknown`],
/// never a stop; names are cleaned and every text is cut to a length.
pub fn parse_event(line: &str) -> Event {
    let cut = |text: &str, most: usize| -> String { text.chars().filter(|c| !c.is_control()).take(most).collect() };
    let unknown = || Event::Unknown(cut(line, 200));
    let Ok(serde_json::Value::Object(said)) = serde_json::from_str::<serde_json::Value>(line) else {
        return unknown();
    };
    let text = |key: &str, most: usize| said.get(key).and_then(|v| v.as_str()).map(|text| cut(text, most));
    let number = |key: &str| said.get(key).and_then(serde_json::Value::as_u64);
    let name = || {
        let name = clean_name(said.get("name").and_then(|v| v.as_str()).unwrap_or(""));
        if name.is_empty() { t("mirror.a_device", "A device").to_owned() } else { name }
    };
    let port = |key: &str| number(key).and_then(|n| u16::try_from(n).ok());
    let side = |key: &str| number(key).and_then(|n| u32::try_from(n).ok());
    let event = match said.get("event").and_then(|v| v.as_str()) {
        Some("listening") => port("port").zip(port("video_port")).map(|(port, video_port)| Event::Listening {
            port,
            video_port,
            announced: said.get("announced").and_then(serde_json::Value::as_bool).unwrap_or(false),
        }),
        Some("asks") => number("id").map(|id| Event::Asks { id, name: name() }),
        Some("connected") => number("id").map(|id| Event::Connected { id, name: name() }),
        Some("picture_size") => side("width").zip(side("height")).map(|(width, height)| Event::PictureSize {
            width,
            height,
            codec: text("codec", 16).unwrap_or_default(),
        }),
        Some("sound") => text("codec", 32).map(|codec| Event::Sound { codec }),
        Some("no_sound") => number("id").map(|id| Event::NoSound { id, why: text("why", 40).unwrap_or_default() }),
        Some("stopped") => {
            number("id").map(|id| Event::Stopped { id, name: name(), why: text("why", 200).unwrap_or_default() })
        }
        Some("refused") => {
            Some(Event::Refused { id: number("id"), name: name(), why: text("why", 40).unwrap_or_default() })
        }
        Some("log") => text("text", 400).map(Event::Log),
        Some("problem") => text("text", 300).map(Event::Problem),
        _ => None,
    };
    event.unwrap_or_else(unknown)
}

/// What a message from the helper holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A picture's RGBA bytes.
    Rgba,
    /// A picture's two planes: brightness, then the colour pairs.
    Planes,
    /// One coded H.264 picture (Annex B).
    Coded,
    /// Sound: 32-bit floats, left and right in turn. The width is the rate, the height the channels.
    Sound,
    /// The next bytes of the picture that comes in parts.
    Part,
    /// Anything this copy doesn't read: passed over, by its length.
    Other(u32),
}

/// What the 32 bytes in front of a message say (`softpresenter-mirror`'s `decode::header`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub kind: Kind,
    pub width: u32,
    pub height: u32,
    /// Whose it is: the id the device was let in with.
    pub session: u32,
    /// How many bytes follow; of a picture `in_parts`, the whole picture's.
    pub len: usize,
    /// The bytes of this picture come behind it in messages of their own ([`Kind::Part`]).
    pub in_parts: bool,
    /// When the device took it, in nanoseconds on its own clock; 0 when it did not say.
    pub stamp: u64,
}

impl Header {
    /// Reads a header, or says why the bytes are not one this app takes. Checked before
    /// anything is set aside for what follows.
    pub fn read(bytes: &[u8; HEADER_LEN]) -> Result<Header, &'static str> {
        if &bytes[..4] != PICTURE_MARK {
            return Err("not a picture's header");
        }
        let number = |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        let (width, height, session, len) = (number(8), number(12), number(16), number(20));
        if u64::from(len) > BYTES_MOST {
            return Err("a message too long to take");
        }
        let stamp = u64::from(number(24)) | u64::from(number(28)) << 32;
        let in_parts = number(4) & IN_PARTS != 0;
        let header = |kind| Ok(Header { kind, width, height, session, len: len as usize, in_parts, stamp });
        let kind = match number(4) & !IN_PARTS {
            1 => Kind::Rgba,
            2 => Kind::Planes,
            3 => Kind::Coded,
            _ if in_parts => return Err("something in parts that is no picture"),
            16 if (8_000..=192_000).contains(&width) && height == 2 && len <= SOUND_MOST && len % 8 == 0 => {
                return header(Kind::Sound);
            }
            PART => return header(Kind::Part),
            other => return header(Kind::Other(other)),
        };
        if !(SIDE_LEAST..=SIDE_MOST).contains(&width) || !(SIDE_LEAST..=SIDE_MOST).contains(&height) {
            return Err("a picture of a size that is not taken");
        }
        let whole = match kind {
            Kind::Rgba => Some(width as usize * height as usize * 4),
            Kind::Planes => Some(sp_video::Planes::bytes(width, height)),
            _ => None,
        };
        if whole.is_some_and(|whole| whole != len as usize) {
            return Err("a picture whose length is not its size's");
        }
        header(kind)
    }
}

/// One line of at most [`LINE_MOST`] bytes; the rest of a longer one is read and left out.
/// `None` at the end.
fn read_line(reader: &mut impl BufRead) -> Option<String> {
    let mut line = Vec::new();
    let read = reader.by_ref().take(LINE_MOST).read_until(b'\n', &mut line).ok()?;
    if read == 0 {
        return None;
    }
    if line.last() != Some(&b'\n') && read as u64 == LINE_MOST {
        // Too long: the rest of it is thrown away, in pieces.
        let mut rest = Vec::new();
        loop {
            rest.clear();
            match reader.by_ref().take(LINE_MOST).read_until(b'\n', &mut rest) {
                Ok(0) | Err(_) => break,
                Ok(_) if rest.last() == Some(&b'\n') => break,
                Ok(_) => {}
            }
        }
        return Some(String::new());
    }
    Some(String::from_utf8_lossy(&line).trim_end().to_owned())
}

/// The screen a device shows now, as its pictures come.
#[derive(Default)]
struct Screen {
    /// Counts the devices let in and gone: a picture of another turn than this is not taken.
    turn: u64,
    /// The newest picture, by its number: whole, or a small one made of its planes. Kept, as a
    /// screen that stands still sends no other.
    newest: Option<(u64, sp_render::Picture)>,
    /// Its size, as the device sent it.
    size: Option<(u32, u32)>,
    /// The pictures as a video's planes, where they come so.
    frames: Option<sp_video::LiveFrames>,
    /// When the renderer was last handed a small picture.
    small_at: Option<Instant>,
    /// When the screens' thread was last woken for a picture.
    woke_at: Option<Instant>,
}

impl Screen {
    /// Whether the screens' thread is woken for a picture that comes now: pictures that come in
    /// a bunch are one drawing, not one each. What is passed over is found at its own next look.
    fn wakes(&mut self, now: Instant) -> bool {
        let due = self.woke_at.is_none_or(|at| now.duration_since(at) >= WAKE_LEAST);
        if due {
            self.woke_at = Some(now);
        }
        due
    }
}

/// Where a device's pictures go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Roads {
    /// The screens show them: their thread is woken.
    on_screens: bool,
    /// Their planes go to the boxes on the screens.
    boxes: bool,
    /// They are turned into colours whole.
    whole: bool,
}

impl Roads {
    /// `boxed`: a box is on the audience's or a stage screen; `layer`: the tile is on the media
    /// layer; `editing`: the Edit view shows a box; `on_planes`: the screens are a display's
    /// planes, whose slides are painted on the processor.
    fn of(boxed: bool, layer: bool, editing: bool, on_planes: bool) -> Roads {
        Roads { on_screens: boxed || layer, boxes: boxed && !on_planes, whole: (boxed && on_planes) || editing }
    }
}

/// What the picture thread and the app share, and what the AirPlay input is (`ndi_in`).
#[derive(Default)]
pub struct Shared {
    /// Something shows the pictures (a box of a slide on screen or being edited, or the media
    /// bin's tile): each is shown as it comes.
    wanted: AtomicBool,
    /// The Edit view shows a box, whose painter can't draw from the screens' textures, or a
    /// screen on a display's planes does: every picture is turned into colours here, whole.
    whole: AtomicBool,
    /// A box is on the screens elsewhere: they are handed every picture's planes, which the
    /// graphics turn into colours (`capture_frames`).
    boxes: AtomicBool,
    /// The screens show them (a box of the slide on screen, or the media layer): their thread is
    /// woken for each. Left to look by itself, it slept 8 ms after every drawing with the next
    /// picture already here, and a 2015 iMac showed 32 of 60 a second.
    on_screens: AtomicBool,
    /// How many pictures have come.
    pictures: AtomicU64,
    /// The next picture is a device's first: the app is woken for it.
    first_due: AtomicBool,
    /// A device's first picture has come and the thumbnails have not been told.
    first_came: AtomicBool,
    /// The helper sent something that is no picture: it is stopped and started again.
    broken: AtomicBool,
    /// The computer's own decoder failed on coded pictures: the helper decodes from now on.
    undecoded: AtomicBool,
    screen: Mutex<Screen>,
    /// The device's sound, and the clock its pictures and sound share.
    pub sound: DeviceSound,
}

impl Shared {
    fn screen(&self) -> std::sync::MutexGuard<'_, Screen> {
        self.screen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A device was let in, or has gone: what is kept of the one before goes.
    fn next_turn(&self) {
        let mut screen = self.screen();
        *screen = Screen { turn: screen.turn + 1, ..Screen::default() };
    }

    /// The device has gone: none of its pictures is kept for a box that comes up later. One it
    /// is in now fades out from the last it was drawn with.
    fn gone(&self) {
        self.next_turn();
        crate::capture_frames::forget(sp_model::AIRPLAY_SOURCE);
    }

    /// Another device is let in: nothing of the one before is shown from now on, though it was
    /// still fading. (In this order: its pictures are no longer taken, then none it left is
    /// drawn, and only then does the renderer forget that it was fading.)
    fn let_in(&self) {
        self.next_turn();
        crate::capture_frames::next_device();
        sp_render::forget_mirror();
    }

    /// Whether boxes on the screens are handed the planes from now on. The picture here now goes
    /// to them at once, as a still screen sends no other; what they were handed goes with them.
    fn boxes_show(&self, show: bool) {
        if self.boxes.swap(show, Ordering::AcqRel) == show {
            return;
        }
        // (Under the screen's lock, so it is this device's, and no later one is replaced.)
        let screen = self.screen();
        if !show {
            crate::capture_frames::forget(sp_model::AIRPLAY_SOURCE);
        } else if let Some(frame) =
            screen.frames.as_ref().and_then(|frames| frames.look(crate::capture_frames::Frame::of_planes)).flatten()
        {
            lend(frame);
            sp_render::note_input_picture(sp_model::AIRPLAY_SOURCE, None);
        }
    }

    /// Whether the device showing its screen has sent a picture.
    pub fn has_picture(&self) -> bool {
        self.screen().newest.is_some()
    }

    /// The newest picture and its number.
    pub fn newest(&self) -> Option<(u64, sp_render::Picture)> {
        self.screen().newest.clone()
    }

    /// The size of the pictures now coming, once one has.
    pub fn size(&self) -> Option<(u32, u32)> {
        self.screen().size
    }

    /// The pictures as a video's planes, where they come so.
    pub fn frames(&self) -> Option<sp_video::LiveFrames> {
        self.screen().frames.clone().filter(sp_video::LiveFrames::has_picture)
    }

    /// The newest picture whole, for a box that has come up while the screen stands still.
    fn whole(&self) -> Option<sp_render::Picture> {
        let frames = self.screen().frames.clone();
        match frames {
            Some(frames) => frames.look(whole_of)?,
            None => self.newest().map(|(_, picture)| picture),
        }
    }

    /// Takes a picture of `turn`: kept, and handed to the renderer when something shows it.
    /// `small` says it is only the small one of a picture whose planes the screens show; `lent`
    /// is that picture's planes, for a box.
    fn take(
        &self,
        turn: u64,
        picture: sp_render::Picture,
        size: (u32, u32),
        (small, lent): (bool, Option<crate::capture_frames::Frame>),
        wake: &Waker,
    ) {
        let mut screen = self.screen();
        if screen.turn != turn {
            return;
        }
        // (Asked again under the lock: a box that has gone meanwhile keeps none.)
        let lent = lent.filter(|_| self.boxes.load(Ordering::Acquire)).map(lend).is_some();
        let now = Instant::now();
        // (A small one only says to the renderer that the screen is there.)
        let due = !small || screen.small_at.is_none_or(|at| now.duration_since(at) >= SMALL_EVERY);
        if due && self.wanted.load(Ordering::Acquire) {
            sp_render::show_mirror(picture.clone());
            screen.small_at = small.then_some(now);
        } else if lent {
            sp_render::note_input_picture(sp_model::AIRPLAY_SOURCE, None);
        }
        let number = self.pictures.fetch_add(1, Ordering::AcqRel) + 1;
        screen.newest = Some((number, picture));
        screen.size = Some(size);
        let wakes = self.on_screens.load(Ordering::Acquire) && screen.wakes(now);
        drop(screen);
        if wakes {
            sp_render::input_picture_came();
        }
        if self.first_due.swap(false, Ordering::AcqRel) {
            self.first_came.store(true, Ordering::Release);
            wake();
        }
    }

    /// Takes a picture that comes as planes: turned into colours whole where that is needed,
    /// small otherwise, and its planes too for a box on the screens.
    fn take_planes(&self, turn: u64, planes: &sp_video::Planes<'_>, wake: &Waker) {
        let whole = self.whole.load(Ordering::Acquire);
        let boxes = self.boxes.load(Ordering::Acquire);
        let lent = boxes.then(|| crate::capture_frames::Frame::of_planes(planes)).flatten();
        let picture = if whole { whole_of(planes) } else { small_of(planes) };
        if let Some(picture) = picture {
            self.take(turn, picture, (planes.width, planes.height), (!whole, lent), wake);
        }
    }

    /// The turn now.
    fn turn(&self) -> u64 {
        self.screen().turn
    }

    /// Where the planes of this turn's pictures go; none once it is over.
    fn frames_of(&self, turn: u64) -> Option<sp_video::LiveFrames> {
        let mut screen = self.screen();
        if screen.turn != turn {
            return None;
        }
        let frames = screen.frames.get_or_insert_with(|| {
            let frames = sp_video::LiveFrames::new();
            // So the screens fade it as they do a picture that is painted.
            frames.set_source(sp_model::AIRPLAY_SOURCE);
            frames
        });
        Some(frames.clone())
    }
}

/// Hands the screens a picture's planes, for their boxes.
fn lend(frame: crate::capture_frames::Frame) {
    crate::capture_frames::publish(sp_model::AIRPLAY_SOURCE.into(), Arc::new(frame));
}

/// The colours of a picture's planes, as the renderer has them.
fn colours_of(planes: &sp_video::Planes<'_>) -> sp_render::YuvColours {
    sp_render::YuvColours { matrix: sp_render::YuvMatrix::Bt709, full_range: planes.colours.full_range }
}

/// A picture's planes as a whole picture in colours.
fn whole_of(planes: &sp_video::Planes<'_>) -> Option<sp_render::Picture> {
    let sp_video::Chroma::Interleaved(chroma) = planes.chroma else { return None };
    let pixels = sp_render::YuvPlanes {
        width: planes.width,
        height: planes.height,
        luma: planes.luma,
        luma_row: planes.width as usize,
        chroma: sp_render::YuvChroma::Interleaved(chroma),
        chroma_row: planes.chroma_row(),
        colours: colours_of(planes),
    }
    .rgba()?;
    sp_render::Picture::from_rgba(planes.width, planes.height, pixels)
}

/// A picture's planes as a small picture in colours, a tile's: every so many pixels, one.
fn small_of(planes: &sp_video::Planes<'_>) -> Option<sp_render::Picture> {
    let sp_video::Chroma::Interleaved(chroma) = planes.chroma else { return None };
    let every = planes.width.div_ceil(SMALL).max(1) as usize;
    let (width, height) = (planes.width as usize, planes.height as usize);
    let (small_w, small_h) = (width.div_ceil(every), height.div_ceil(every));
    let whole = colours_of(planes).whole();
    let mut pixels = Vec::with_capacity(small_w * small_h * 4);
    for y in (0..height).step_by(every) {
        let luma = planes.luma.get(y * width..)?.get(..width)?;
        let pairs = chroma.get(y / 2 * planes.chroma_row()..)?.get(..planes.chroma_row())?;
        for x in (0..width).step_by(every) {
            let [red, green, blue] = whole.rgb(luma[x], whole.of_colour(pairs[x / 2 * 2], pairs[x / 2 * 2 + 1]));
            pixels.extend_from_slice(&[red, green, blue, 255]);
        }
    }
    sp_render::Picture::from_rgba(small_w as u32, small_h as u32, pixels)
}

/// Whose pictures are taken from the helper: only the device's the app has let in and knows of.
/// Its pictures and the word that it is connected come by two ways, so the first may be here
/// before the app has taken the last device's screen off; they wait at the door until it has.
///
/// The app lets one in; that it has gone is said here by whoever hears it first, which is the
/// thread that reads the helper: the window's may be busy for seconds.
struct Door {
    /// The one whose pictures are taken, those that have gone, and whether the helper has.
    state: Mutex<(Option<u32>, Vec<u32>, bool)>,
    turned: Condvar,
    /// Told whenever a device is let in, and when that one has gone.
    there: fn(bool),
}

/// One that tells nobody: the renderer has one mirrored screen for the whole program.
#[cfg(test)]
impl Default for Door {
    fn default() -> Door {
        Door::telling(|_| {})
    }
}

impl Door {
    fn telling(there: fn(bool)) -> Door {
        Door { state: Mutex::default(), turned: Condvar::new(), there }
    }

    fn turn(&self, turn: impl FnOnce(&mut (Option<u32>, Vec<u32>, bool))) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let was = state.0;
        turn(&mut state);
        // (Under the lock, so that what is told last is what is so.)
        if state.0 != was {
            (self.there)(state.0.is_some());
        }
        drop(state);
        self.turned.notify_all();
    }

    fn open(&self, session: u32) {
        // (It may have gone again before the app came to let it in.)
        self.turn(|(open, over, closed)| {
            if !*closed && !over.contains(&session) {
                *open = Some(session);
            }
        });
    }

    fn over(&self, session: u32) {
        self.turn(|(open, over, _)| {
            if !over.contains(&session) {
                over.push(session);
            }
            open.take_if(|open| *open == session);
        });
    }

    fn close(&self) {
        self.turn(|(open, _, closed)| {
            *open = None;
            *closed = true;
        });
    }

    /// Whether this device's pictures are taken now, without waiting for an answer.
    fn lets_in(&self, session: u32) -> bool {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.0 == Some(session) && !state.2
    }

    /// Waits until this device is let in: true, or false once it has gone. `None` when the
    /// helper has.
    fn enter(&self, session: u32) -> Option<bool> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            let (open, over, closed) = &*state;
            if *closed {
                return None;
            }
            if over.contains(&session) {
                return Some(false);
            }
            if *open == Some(session) {
                return Some(true);
            }
            state = self.turned.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

type Waker = Arc<dyn Fn() + Send + Sync>;

/// The helper while it runs.
struct Helper {
    child: Child,
    input: ChildStdin,
    events: Receiver<Event>,
    since: Instant,
    door: Arc<Door>,
    /// How it was asked for its pictures, and the name it gave this computer.
    form: Form,
    name: String,
}

impl Helper {
    fn say(&mut self, line: &serde_json::Value) -> bool {
        let mut text = line.to_string();
        text.push('\n');
        self.input.write_all(text.as_bytes()).and_then(|()| self.input.flush()).is_ok()
    }

    /// Closes its input, which tells it to leave, and makes sure it has, on a thread of its own.
    fn leave(self) {
        let Helper { mut child, input, door, .. } = self;
        drop(input);
        door.close();
        std::thread::spawn(move || {
            let until = Instant::now() + LEAVE_WITHIN;
            while Instant::now() < until {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let _ = child.kill();
            let _ = child.wait();
        });
    }
}

/// The helper's lines for the log, written on a thread of their own. Anyone on the network can
/// have the helper say them, so they never wait for the disk on the window's thread, never hold
/// up what the helper says that matters, and past [`LINES_WAITING`] are counted, not kept.
struct Lines {
    to: SyncSender<String>,
    left_out: Arc<AtomicU64>,
}

impl Lines {
    fn new(mut write: impl FnMut(&str) + Send + 'static) -> std::io::Result<Lines> {
        let (to, lines) = std::sync::mpsc::sync_channel::<String>(LINES_WAITING);
        let left_out = Arc::new(AtomicU64::new(0));
        let missed = Arc::clone(&left_out);
        std::thread::Builder::new().name("mirror log".to_owned()).spawn(move || {
            let say_missed = |write: &mut dyn FnMut(&str)| {
                let missed = missed.swap(0, Ordering::AcqRel);
                if missed > 0 {
                    write(&format!("{missed} of the helper's lines were left out: too many at once"));
                }
            };
            for line in lines {
                write(&line);
                say_missed(&mut write);
            }
            say_missed(&mut write);
        })?;
        Ok(Lines { to, left_out })
    }

    fn add(&self, line: String) {
        if self.to.try_send(line).is_err() {
            self.left_out.fetch_add(1, Ordering::AcqRel);
        }
    }
}

/// Reads what the helper says until it ends: what the app acts on goes to it, which is woken for
/// it; a line for the log goes to `lines` and wakes nobody. A device that goes, or the helper with
/// it, is over at the `door` at once: its last picture leaves the audience's screens though the
/// app is busy.
fn read_events(errors: impl Read, to: &Sender<Event>, lines: &Lines, door: &Door, wake: &Waker) {
    let mut reader = BufReader::new(errors);
    while let Some(line) = read_line(&mut reader) {
        if line.trim().is_empty() {
            continue;
        }
        match parse_event(&line) {
            Event::Log(text) => lines.add(text),
            Event::Unknown(line) => lines.add(format!("the helper said: {line}")),
            event => {
                if let Event::Stopped { id, .. } = &event
                    && let Ok(session) = u32::try_from(*id)
                {
                    door.over(session);
                }
                if to.send(event).is_err() {
                    break;
                }
                wake();
            }
        }
    }
    door.close();
}

/// Held pictures are handed on early beyond this many bytes of them, the oldest first, and past
/// twice as many the oldest whole ones are left out: six of 1920 x 1080 in colours, all that come
/// in a tenth of a second at 60 a second.
const HELD_BYTES: usize = 48 << 20;

/// A picture on its way to the screens: its bytes, when it belongs, and until when it is held.
struct Coming {
    picture: Header,
    bytes: Vec<u8>,
    at: Option<Instant>,
    until: Instant,
}

/// The pictures held until their sound can be heard (`DeviceSound::picture`), so that the thread
/// that reads the helper goes on to that sound.
#[derive(Default)]
struct Holding {
    waiting: std::collections::VecDeque<Coming>,
    bytes: usize,
    /// One is being handed on.
    handing: bool,
    /// Nothing more is: the helper has gone, or a picture could not be taken.
    over: bool,
    /// Buffers to read the next pictures into.
    spare: Vec<Vec<u8>>,
}

impl Holding {
    fn push(&mut self, coming: Coming) {
        self.bytes += coming.bytes.len();
        self.waiting.push_back(coming);
        while self.bytes > 2 * HELD_BYTES && self.leave_out() {}
    }

    /// Leaves out the oldest, unless it is the only one, or coded: those after it need it.
    fn leave_out(&mut self) -> bool {
        if self.waiting.len() < 2 || self.waiting[0].picture.kind == Kind::Coded {
            return false;
        }
        if let Some(oldest) = self.pop() {
            self.spare.push(oldest.bytes);
        }
        true
    }

    fn pop(&mut self) -> Option<Coming> {
        let coming = self.waiting.pop_front()?;
        self.bytes -= coming.bytes.len();
        Some(coming)
    }

    /// The picture to hand on now, or when to look again. Of several whose time has come, the
    /// newest that needs none of the others.
    fn next(&mut self, now: Instant) -> Result<Coming, Option<Instant>> {
        while self.waiting.get(1).is_some_and(|second| second.until <= now) && self.leave_out() {}
        match self.waiting.front() {
            Some(first) if first.until <= now || self.bytes > HELD_BYTES => self.pop().ok_or(None),
            first => Err(first.map(|first| first.until)),
        }
    }
}

/// Between the thread that reads the helper and the screens.
#[derive(Default)]
struct Held {
    holding: Mutex<Holding>,
    turned: Condvar,
    taker: Mutex<Taker>,
}

impl Held {
    fn holding(&self) -> std::sync::MutexGuard<'_, Holding> {
        self.holding.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Hands a picture on, unless its device has gone since it came. False when the computer's own
    /// decoder has failed on it.
    fn take(&self, coming: &mut Coming, shared: &Arc<Shared>, door: &Door, wake: &Waker) -> bool {
        let Coming { picture, bytes, at, .. } = coming;
        let mut taker = self.taker.lock().unwrap_or_else(PoisonError::into_inner);
        // (The turn first: the door is shut to a device before its turn ends, so while it is
        // still open this is that device's turn, and none let in after it.)
        let turn = shared.turn();
        !door.lets_in(picture.session) || taker.take(turn, *picture, *at, bytes, shared, wake)
    }

    /// A picture came: handed on now, or held; its buffer is changed for another. False when
    /// nothing is handed on any more.
    fn came(&self, picture: Header, bytes: &mut Vec<u8>, shared: &Arc<Shared>, door: &Door, wake: &Waker) -> bool {
        let now = Instant::now();
        let (at, until) = shared.sound.picture(picture.session, picture.stamp, now);
        let mut coming = Coming { picture, bytes: std::mem::take(bytes), at, until: until.unwrap_or(now) };
        let mut holding = self.holding();
        if holding.over {
            return false;
        }
        // Nothing is held, and none held before it is still on its way.
        if until.is_none() && holding.waiting.is_empty() && !holding.handing {
            holding.spare.clear();
            drop(holding);
            let taken = self.take(&mut coming, shared, door, wake);
            *bytes = coming.bytes;
            return taken;
        }
        holding.push(coming);
        self.turned.notify_all();
        // Only coded pictures, none of which can be left out, and a decoder that far behind.
        while holding.bytes > 2 * HELD_BYTES && holding.waiting.len() > 1 && !holding.over {
            holding = self.turned.wait(holding).unwrap_or_else(PoisonError::into_inner);
        }
        *bytes = holding.spare.pop().unwrap_or_default();
        !holding.over
    }

    /// Hands on what is held, each picture at its time, until the reading ends.
    fn hand_on(&self, shared: &Arc<Shared>, door: &Door, wake: &Waker) {
        let mut timer = sp_winapi::FineTimer::new();
        let mut holding = self.holding();
        while !holding.over {
            let now = Instant::now();
            match holding.next(now) {
                Ok(mut coming) => {
                    holding.handing = true;
                    drop(holding);
                    let taken = self.take(&mut coming, shared, door, wake);
                    holding = self.holding();
                    holding.handing = false;
                    holding.over |= !taken;
                    if coming.bytes.capacity() > 0 {
                        holding.spare.push(coming.bytes);
                    }
                    self.turned.notify_all();
                }
                Err(None) => {
                    timer.lower();
                    holding = self.turned.wait(holding).unwrap_or_else(PoisonError::into_inner);
                }
                Err(Some(until)) => {
                    timer.raise();
                    let wait = until.saturating_duration_since(now);
                    holding = self.turned.wait_timeout(holding, wait).unwrap_or_else(PoisonError::into_inner).0;
                }
            }
        }
    }
}

/// Ends the handing on when the reading ends, however it does.
struct Reading<'a>(&'a Held);

impl Drop for Reading<'_> {
    fn drop(&mut self) {
        self.0.holding().over = true;
        self.0.turned.notify_all();
    }
}

/// Reads the helper's messages until it has gone, or sent what is no message.
fn read_pictures(pictures: impl Read, shared: &Arc<Shared>, door: &Door, wake: &Waker) {
    let held = Held::default();
    std::thread::scope(|scope| {
        let _reading = Reading(&held);
        let hands_on = std::thread::Builder::new().name("mirror held".to_owned());
        if let Err(why) = hands_on.spawn_scoped(scope, || held.hand_on(shared, door, wake)) {
            crate::applog::problem("mirror", &format!("no thread for its pictures: {why}"));
            shared.broken.store(true, Ordering::Release);
            wake();
            return;
        }
        read_messages(pictures, shared, door, wake, &held);
    });
}

fn read_messages(mut pictures: impl Read, shared: &Arc<Shared>, door: &Door, wake: &Waker, held: &Held) {
    // The picture that comes in parts, whether it is taken, and how much of it has come.
    let mut open: Option<(Header, bool, usize)> = None;
    let (mut bytes, mut sound) = (Vec::new(), Vec::new());
    loop {
        let mut header = [0_u8; HEADER_LEN];
        if pictures.read_exact(&mut header).is_err() {
            return;
        }
        // (A part belongs to the picture that is open, and is no longer than what it lacks.)
        let Some(header) = Header::read(&header).ok().filter(|part| {
            let fits = open.is_some_and(|(of, _, came)| of.session == part.session && part.len <= of.len - came);
            part.kind != Kind::Part || fits
        }) else {
            shared.broken.store(true, Ordering::Release);
            wake();
            return;
        };
        let taken = match (header.kind, &open) {
            (Kind::Other(_), _) => false,
            (Kind::Part, Some((_, taken, _))) => *taken,
            _ => match door.enter(header.session) {
                Some(taken) => taken,
                None => return,
            },
        };
        if header.in_parts {
            // One still open lost its end: its session was over.
            bytes.resize(if taken { header.len } else { 0 }, 0);
            open = Some((header, taken, 0));
            continue;
        }
        let read = match header.kind {
            _ if !taken => {
                std::io::copy(&mut pictures.by_ref().take(header.len as u64), &mut std::io::sink()).map(drop)
            }
            Kind::Sound => {
                sound.resize(header.len, 0);
                pictures.read_exact(&mut sound)
            }
            Kind::Part => {
                let came = open.map_or(0, |(_, _, came)| came);
                pictures.read_exact(&mut bytes[came..came + header.len])
            }
            _ => {
                bytes.resize(header.len, 0);
                pictures.read_exact(&mut bytes)
            }
        };
        if read.is_err() {
            return;
        }
        let whole = match (header.kind, &mut open) {
            (Kind::Other(_), _) => None,
            (Kind::Sound, _) => {
                if taken {
                    shared.sound.piece(header.session, header.width, header.stamp, &sound, Instant::now());
                }
                None
            }
            (Kind::Part, Some((of, taken, came))) => {
                *came += header.len;
                let whole = (*came == of.len).then_some((*of, *taken));
                open.take_if(|_| whole.is_some());
                // Its device may have gone since the first part.
                whole.filter(|(of, taken)| *taken && door.enter(of.session) == Some(true)).map(|(of, _)| of)
            }
            _ => {
                open = None;
                taken.then_some(header)
            }
        };
        if let Some(picture) = whole
            && !held.came(picture, &mut bytes, shared, door, wake)
        {
            return;
        }
    }
}

/// Hands a device's pictures on, each in its kind's way.
struct Taker {
    /// The coded pictures' decoder, and whose turn they are of.
    decoder: Option<(u64, sp_video::LiveDecoder)>,
    /// (The helper's own pictures are all in one range; coded ones are as the device made them.)
    colours: sp_video::Colours,
}

impl Default for Taker {
    fn default() -> Taker {
        Taker { decoder: None, colours: COLOURS }
    }
}

impl Taker {
    /// Takes a whole picture of this turn, which belongs at `stamped`; none is taken once the turn
    /// is over. False when the computer's own decoder has failed on it.
    fn take(
        &mut self,
        turn: u64,
        picture: Header,
        stamped: Option<Instant>,
        bytes: &mut Vec<u8>,
        shared: &Arc<Shared>,
        wake: &Waker,
    ) -> bool {
        let Header { kind, width, height, session, stamp, .. } = picture;
        shared.sound.handed(session, stamp, Instant::now());
        match kind {
            Kind::Rgba => {
                if let Some(picture) = sp_render::Picture::from_rgba(width, height, std::mem::take(bytes)) {
                    shared.take(turn, picture, (width, height), (false, None), wake);
                }
            }
            Kind::Planes => {
                let Some(frames) = shared.frames_of(turn) else { return true };
                let (luma, chroma) = bytes.split_at(width as usize * height as usize);
                frames.put_planes(width, height, COLOURS, stamped, |to_luma, to_chroma| {
                    to_luma.copy_from_slice(luma);
                    to_chroma.copy_from_slice(chroma);
                });
                let chroma = sp_video::Chroma::Interleaved(chroma);
                let planes = sp_video::Planes { width, height, luma, chroma, colours: COLOURS, room: None };
                shared.take_planes(turn, &planes, wake);
            }
            Kind::Coded => {
                let Some(frames) = shared.frames_of(turn) else { return true };
                if self.decoder.as_ref().is_none_or(|(of, _)| *of != turn) {
                    self.decoder = Some((turn, coded_decoder(turn, frames, shared, wake)));
                    self.colours = COLOURS;
                }
                if let Some(said) = sp_video::h264_colours(bytes) {
                    self.colours = said;
                }
                let fed = self
                    .decoder
                    .as_ref()
                    .map(|(_, decoder)| decoder.feed(std::mem::take(bytes), (width, height), self.colours, stamped));
                if let Some(Err(why)) = fed {
                    crate::applog::problem("mirror", &format!("this computer's own decoder stopped: {why}"));
                    shared.undecoded.store(true, Ordering::Release);
                    shared.broken.store(true, Ordering::Release);
                    wake();
                    return false;
                }
            }
            Kind::Sound | Kind::Part | Kind::Other(_) => {}
        }
        true
    }
}

/// The decoder of one device's coded pictures. What it decodes may be in the display's own
/// memory, slow to read, so a picture is looked at only as often as the tile is drawn (every
/// one for a box), and the last when the screen stands still.
fn coded_decoder(turn: u64, frames: sp_video::LiveFrames, shared: &Arc<Shared>, wake: &Waker) -> sp_video::LiveDecoder {
    let (shared, wake) = (Arc::clone(shared), Arc::clone(wake));
    let mut looked: Option<Instant> = None;
    sp_video::LiveDecoder::start(frames, move |planes| {
        let due = looked.is_none_or(|at| at.elapsed() >= SMALL_EVERY)
            || shared.whole.load(Ordering::Acquire)
            || shared.boxes.load(Ordering::Acquire);
        if due {
            looked = Some(Instant::now());
            shared.take_planes(turn, planes, &wake);
        }
        due
    })
}

/// What the app does with mirrored screens.
pub struct Mirror {
    saved: Saved,
    /// Writes them (none in a run with no data folder, nor in a test).
    saver: Option<Saver>,
    /// The settings file, if it was there and couldn't be read: to be said.
    pub unread: Option<crate::whole_file::Unread>,
    /// A quiet run: the helper is never told to announce itself.
    quiet: bool,
    shared: Arc<Shared>,
    /// A Room box's name, for the name devices see there.
    room: Option<String>,
    /// The media bin had an AirPlay tile when last looked at.
    tile: bool,
    helper: Option<Helper>,
    /// The sound output the device is heard through.
    live: crate::audio::live::Live,
    /// How many times running it has failed in a row, and when to try again.
    failures: u32,
    retry_at: Option<Instant>,
    /// The devices waiting for an answer.
    asking: Vec<(u64, String)>,
    /// An AirPlay box is on the screens: a device let in shows there at once.
    at_once: bool,
    /// The device showing its screen.
    connected: Option<(u64, String)>,
    /// The control and video ports it listens on, and whether it announced itself.
    listening: Option<(u16, u16, bool)>,
    /// The size of the pictures now coming, and their codec.
    size: Option<(u32, u32, String)>,
    /// The codec of the sound now coming.
    sound: Option<String>,
    /// Why it isn't running though switched on.
    problem: Option<String>,
    /// What the renderer was last told: whether a box wants pictures, and whether nobody shows any.
    told: Option<(bool, bool)>,
    /// How many pictures had come when the Edit view's slide was last drawn for one, and when.
    drawn: (u64, Option<Instant>),
    /// The switch was looked at as the app opened.
    started: bool,
    /// The helper program is beside the app (looked for as the app opens, and at each start).
    found: bool,
}

/// What Settings › AirPlay and the inspector show.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    pub on: bool,
    /// The name field, and the name devices see now.
    pub name: String,
    pub name_now: String,
    pub ask: bool,
    /// The helper program is there.
    pub found: bool,
    /// The device showing its screen.
    pub connected: Option<String>,
    /// The control and video ports, once it listens.
    pub ports: Option<(u16, u16)>,
    /// It listens on this computer only (a quiet run).
    pub local_only: bool,
    pub problem: Option<String>,
    pub request: Option<Request>,
}

/// What Settings › AirPlay asks of the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Switch(bool),
    Name(String),
    Ask(bool),
    Stop,
}

impl Mirror {
    /// Reads the settings; nothing runs yet. `quiet` is the app's own word for a run that must
    /// stay out of the way (`SOFTPRESENTER_QUIET`, or a run that only saves a picture): its
    /// helper listens on this computer only (127.0.0.1) and announces nothing, so a test copy
    /// never shows up on anyone's phone.
    pub fn open(quiet: bool) -> Mirror {
        settings_file().map_or_else(|| Mirror::with(Saved::default(), quiet), |file| Mirror::at(file, quiet))
    }

    /// One that keeps its settings in `file`.
    fn at(file: PathBuf, quiet: bool) -> Mirror {
        use crate::whole_file::{What, read, replace_in_folder};
        let text = read(&file, What::Settings, |text| {
            serde_json::from_str::<Saved>(text).map(|_| text.to_owned()).map_err(|error| error.to_string())
        });
        let (text, unread) = match text {
            // One that is there but can't be opened: off, and nothing is saved over it.
            Ok(None) if file.try_exists().unwrap_or(true) => (Some(String::new()), None),
            Ok(text) => (text, None),
            Err(unread) => (Some(String::new()), Some(unread)),
        };
        let aside = unread.as_ref().is_some_and(|unread| unread.kept.is_ok());
        let saver = Some(Saver::new(file, What::Settings, None, replace_in_folder));
        let mirror = Mirror { saver, unread, ..Mirror::with(Saved::read(text.as_deref()), quiet) };
        // A damaged one, kept aside: there is no file, and the next start would take that for never set
        // up here. (One whose bytes couldn't be had is still there for the next start.)
        if aside {
            mirror.save();
        }
        mirror
    }

    /// One with nothing kept, for a test.
    #[cfg(test)]
    pub(crate) fn for_test() -> Mirror {
        Mirror::with(Saved::default(), true)
    }

    /// One that keeps this name and asks or not, for a test.
    #[cfg(test)]
    pub(crate) fn for_test_with(name: &str, ask: bool) -> Mirror {
        Mirror::with(Saved { name: name.to_owned(), ask, ..Saved::default() }, true)
    }

    fn with(saved: Saved, quiet: bool) -> Mirror {
        Mirror {
            saved,
            saver: None,
            unread: None,
            quiet,
            shared: Arc::default(),
            room: None,
            tile: false,
            helper: None,
            live: crate::audio::live::Live::default(),
            failures: 0,
            retry_at: None,
            asking: Vec::new(),
            at_once: false,
            connected: None,
            listening: None,
            size: None,
            sound: None,
            problem: None,
            told: None,
            drawn: (0, None),
            started: false,
            found: helper_program().is_some(),
        }
    }

    fn save(&self) {
        if let (Some(saver), Ok(text)) = (&self.saver, serde_json::to_vec_pretty(&self.saved)) {
            saver.save_shared(text);
        }
    }

    pub(crate) fn saver(&self) -> Option<&Saver> {
        self.saver.as_ref()
    }

    /// The name devices see: the one written, or this computer's. A Room box goes by its room's
    /// name, with two letters of its own, so that two rooms of one name can be told apart.
    pub fn name(&self) -> String {
        match &self.room {
            _ if !self.saved.name.is_empty() => self.saved.name.clone(),
            Some(room) => room_name(room, &self.saved.device_id),
            None => default_name().to_owned(),
        }
    }

    /// What the media bin's AirPlay input is given to look at.
    pub(crate) fn shared(&self) -> Arc<Shared> {
        Arc::clone(&self.shared)
    }

    /// The AirPlay input, as the media bin shows it: none without the helper.
    pub(crate) fn input(&self) -> Option<crate::ndi_in::AirPlay> {
        self.found.then(|| crate::ndi_in::AirPlay {
            source: sp_model::AIRPLAY_SOURCE.to_owned(),
            on: self.saved.is_on(),
            name: self.name(),
            device: self.connected().map(str::to_owned),
        })
    }

    /// The device showing its screen now.
    pub fn connected(&self) -> Option<&str> {
        self.connected.as_ref().map(|(_, name)| name.as_str())
    }

    /// Starts the helper. A problem (it isn't there, FFmpeg isn't, it would not start) is kept
    /// for the pane and returned.
    fn start(&mut self, wake: &Waker) -> Result<(), String> {
        if self.helper.is_some() {
            return Ok(());
        }
        let started = self.spawn(wake);
        if let Err(problem) = &started {
            crate::applog::problem("mirror", problem);
        }
        self.problem = started.as_ref().err().cloned();
        started
    }

    fn spawn(&mut self, wake: &Waker) -> Result<(), String> {
        let program = helper_program();
        self.found = program.is_some();
        let program = program.ok_or_else(|| no_program_words().to_owned())?;
        let ffmpeg = sp_video::ffmpeg_program().ok_or_else(|| {
            t("mirror.problem.no_ffmpeg", "AirPlay needs FFmpeg, and FFmpeg isn\u{2019}t on this computer.").to_owned()
        })?;
        if self.saved.device_id.is_empty() {
            self.saved.device_id = new_device_id();
            self.save();
        }
        // Testing aid: SOFTPRESENTER_MIRROR_PORT is the port a quiet run's helper listens on
        // (on this computer only), so a test's own sender knows where to connect; any free
        // port without it.
        let port = crate::testing_aids::var("SOFTPRESENTER_MIRROR_PORT").and_then(|port| port.parse::<u16>().ok());
        let mut command = Command::new(&program);
        command
            .args(helper_arguments(&ffmpeg, self.quiet, port))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let could_not = |why: &dyn std::fmt::Display| {
            tf("mirror.problem.start", "AirPlay could not start: {why}.", &[("why", &why.to_string())])
        };
        let mut child = command.spawn().map_err(|e| could_not(&e))?;
        let (Some(mut input), Some(output), Some(errors)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            let _ = child.kill();
            return Err(could_not(&"no pipes"));
        };
        let (name, form) = (self.name(), Form::now(!self.shared.undecoded.load(Ordering::Acquire)));
        if input.write_all(hello_line(&name, &self.saved.device_id, self.saved.ask, form).as_bytes()).is_err() {
            let _ = child.kill();
            return Err(could_not(&"it left at once"));
        }
        let _ = input.flush();
        let (to, events) = std::sync::mpsc::channel();
        let lines = Lines::new(|line| crate::applog::event("mirror", line)).map_err(|e| could_not(&e))?;
        let door = Arc::new(Door::telling(sp_render::set_mirror_there));
        let (heard_at, at_door, waker) = (Arc::clone(&door), Arc::clone(&door), wake.clone());
        std::thread::Builder::new()
            .name("mirror events".to_owned())
            .spawn(move || {
                read_events(errors, &to, &lines, &heard_at, &waker);
                // The end of its words: the app looks, and finds it gone.
                waker();
            })
            .map_err(|e| could_not(&e))?;
        let (shared, waker) = (self.shared.clone(), wake.clone());
        self.shared.broken.store(false, Ordering::Release);
        std::thread::Builder::new()
            .name("mirror pictures".to_owned())
            .spawn(move || read_pictures(output, &shared, &at_door, &waker))
            .map_err(|e| could_not(&e))?;
        crate::applog::event(
            "mirror",
            &format!(
                "started the helper, pictures as {}{}",
                form.word(),
                if self.quiet { " (quiet: this computer only, not announced)" } else { "" }
            ),
        );
        self.helper = Some(Helper { child, input, events, since: Instant::now(), door, form, name });
        Ok(())
    }

    /// The app is leaving: the helper is told to leave too (it would anyway, its input closing
    /// with the app).
    pub fn quit(&mut self) {
        self.stop();
    }

    /// Stops the helper and forgets who was there.
    fn stop(&mut self) {
        if let Some(helper) = self.helper.take() {
            helper.leave();
            crate::applog::event("mirror", "stopped the helper");
        }
        self.asking.clear();
        self.connected = None;
        self.listening = None;
        self.size = None;
        self.sound = None;
        self.shared.gone();
    }

    /// This device is let in.
    pub(crate) fn let_in(&mut self, id: u64, name: String) {
        // (One at a time: the door is shut to one before it, should its going not have been said.)
        if let Some(before) = self.connected.as_ref().map(|(before, _)| *before).filter(|before| *before != id) {
            self.left(before);
        }
        self.shared.let_in();
        self.told = None;
        self.shared.first_due.store(true, Ordering::Release);
        self.connected = Some((id, name));
        if let (Some(helper), Ok(session)) = (&self.helper, u32::try_from(id)) {
            helper.door.open(session);
        }
    }

    /// This device has gone, or was never let in. True when it was the one showing its screen.
    pub(crate) fn left(&mut self, id: u64) -> bool {
        if let (Some(helper), Ok(session)) = (&self.helper, u32::try_from(id)) {
            helper.door.over(session);
        }
        let showed = self.connected.as_ref().is_some_and(|(connected, _)| *connected == id);
        if showed {
            self.connected = None;
            self.size = None;
            self.sound = None;
            self.shared.gone();
        }
        showed
    }

    fn say(&mut self, line: &serde_json::Value) -> bool {
        self.helper.as_mut().is_some_and(|helper| helper.say(line))
    }

    /// What the helper has said since last looked at; `None` in place of the events when it has
    /// gone (its words ended, or it sent what is no picture).
    fn take_events(&mut self) -> (Vec<Event>, bool) {
        let mut events = Vec::new();
        let mut gone = false;
        if let Some(helper) = self.helper.as_mut() {
            loop {
                match helper.events.try_recv() {
                    Ok(event) => events.push(event),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        gone = true;
                        break;
                    }
                }
            }
            gone |= self.shared.broken.load(Ordering::Acquire) || matches!(helper.child.try_wait(), Ok(Some(_)));
        }
        (events, gone)
    }

    fn view(&self, view: &mut View) -> bool {
        let before = view.clone();
        view.on = self.saved.is_on();
        view.name_now = self.name();
        if view.name.is_empty() {
            view.name = view.name_now.clone();
        }
        view.ask = self.saved.ask;
        view.found = self.found;
        view.connected = self.connected().map(str::to_owned);
        view.ports = self.listening.map(|(port, video, _)| (port, video));
        view.local_only = self.listening.is_some_and(|(_, _, announced)| !announced);
        view.problem = self.problem.clone();
        *view != before
    }

    /// The name typed for devices to see; none when they see this computer's.
    pub(crate) fn kept_name(&self) -> Option<&str> {
        Some(self.saved.name.as_str()).filter(|name| !name.is_empty())
    }

    /// Whether it asks before each device is let in.
    pub(crate) fn asks(&self) -> bool {
        self.saved.ask
    }

    /// Whether the device is heard: while its screen is `shown` to the audience, and it is there.
    pub(crate) fn sync_sound(&mut self, shown: bool) {
        let play = shown && self.connected.is_some();
        self.shared.sound.sync(&mut self.live, play);
    }

    /// Ends the screen shown now.
    pub(crate) fn end_screen(&mut self) {
        self.say(&serde_json::json!({ "stop": true }));
    }

    /// A reply that says this, with the state for a program.
    pub(crate) fn said(&self, text: impl Into<String>) -> Reply {
        Reply::with(text.into(), self.status().data)
    }

    /// The state as `sp mirror` says it.
    fn status(&self) -> Reply {
        let name = self.name();
        let text = match (self.saved.is_on(), self.connected(), &self.problem) {
            (false, _, _) => "AirPlay is switched off.".to_owned(),
            (true, _, Some(problem)) => format!("Switched on, but not running: {problem}"),
            (true, Some(device), _) => {
                format!("{} is showing its screen. Devices see \"{name}\".", said_name(device))
            }
            (true, None, _) => match self.listening {
                Some((port, _, true)) => {
                    format!("Switched on: devices see \"{name}\" (port {port}). Nobody is connected.")
                }
                Some((port, _, false)) => {
                    format!("Switched on, on this computer only (port {port}, not announced). Nobody is connected.")
                }
                None => "Switched on; starting.".to_owned(),
            },
        };
        let asking: Vec<serde_json::Value> =
            self.asking.iter().map(|(id, name)| serde_json::json!({ "id": id, "name": name })).collect();
        let data = serde_json::json!({
            "on": self.saved.is_on(),
            "name": name,
            "ask": self.saved.ask,
            "running": self.helper.is_some(),
            "port": self.listening.map(|(port, _, _)| port),
            "video_port": self.listening.map(|(_, video, _)| video),
            "announced": self.listening.is_some_and(|(_, _, announced)| announced),
            "connected": self.connected(),
            "asking": asking,
            "at_once": self.at_once,
            "picture": self.size.as_ref().map(|(width, height, codec)| serde_json::json!({ "width": width, "height": height, "codec": codec })),
            "sound": self.sound,
            "heard": self.shared.sound.is_heard(),
            "pictures": self.shared.pictures.load(Ordering::Acquire),
            "problem": self.problem,
        });
        Reply::with(text, data)
    }
}

/// A Room box's name as devices see it: the room's, and two letters of its own id.
fn room_name(room: &str, device_id: &str) -> String {
    let own: String = device_id.chars().rev().take(2).collect::<Vec<_>>().into_iter().rev().collect();
    let mut room = clean_name(room);
    // The letters come last and must not be what is cut off as it is announced.
    while room.len() + 1 + own.len() > ANNOUNCED_MOST {
        room.pop();
    }
    clean_name(&format!("{} {own}", room.trim()))
}

/// Whether any of these objects is an AirPlay box that is shown.
pub fn wanted_in(objects: &[sp_model::Object]) -> bool {
    objects.iter().any(|object| !object.hidden && matches!(object.kind, sp_model::ObjectKind::Mirror { .. }))
}

/// The line the inspector shows under an AirPlay box's name.
pub fn line(view: &View) -> String {
    match (view.on, &view.connected) {
        (false, _) => {
            t("mirror.box.off", "AirPlay is switched off. Switch it on in Settings \u{203a} AirPlay.").to_owned()
        }
        (true, Some(name)) => tf(
            "mirror.box.connected",
            "{name} is showing its screen. It shows here, live, while the slide is on screen.",
            &[("name", &said_name(name))],
        ),
        (true, None) => tf(
            "mirror.box.waiting",
            "Nobody is showing a screen yet. On the iPhone or iPad, open Control Center, tap Screen Mirroring and choose {name}.",
            &[("name", &view.name_now)],
        ),
    }
}

/// Settings › AirPlay.
pub fn pane(ui: &mut egui::Ui, view: &mut View) {
    use crate::studio::{CARE, TEXT, TEXT_DIM};
    use egui::RichText;
    let width = ui.available_width().min(600.0);
    ui.set_max_width(width);
    crate::studio::caption(ui, t("mirror.caption", "AIRPLAY"));
    let mut on = view.on;
    ui.add_enabled_ui(view.found || view.on, |ui| {
        if ui
            .checkbox(&mut on, t("mirror.turn_on", "Show an iPhone, iPad or Mac screen"))
            .hint(t("quickhelp.mirror.on", "Let a phone, iPad or Mac show its screen through SoftPresenter."))
            .changed()
        {
            view.request = Some(Request::Switch(on));
        }
    });
    // The owner's words, always in view where this is switched on.
    ui.label(
        RichText::new(t(
            "mirror.unofficial",
            "Unofficial: works with Screen Mirroring (AirPlay) from an iPhone, iPad or Mac, but isn\u{2019}t made or supported by Apple, and an Apple update may stop it working.",
        ))
        .color(TEXT),
    );
    if !view.found {
        ui.add_space(6.0);
        ui.label(RichText::new(no_program_words()).color(CARE));
    } else if let Some(problem) = &view.problem {
        ui.add_space(6.0);
        ui.label(RichText::new(problem).color(CARE));
    }
    ui.add_space(10.0);
    ui.label(
        RichText::new(tf(
            "mirror.how",
            "On the iPhone or iPad, open Control Center, tap Screen Mirroring and choose {name}. The screen then shows when you click AirPlay among the media, or in an AirPlay box on the slide that is on screen, and nowhere else.",
            &[("name", &view.name_now)],
        ))
        .color(TEXT_DIM),
    );
    ui.add_space(12.0);

    crate::studio::caption(ui, t("mirror.name.caption", "THE NAME DEVICES SEE"));
    ui.horizontal_wrapped(|ui| {
        let field = ui
            .add(
                egui::TextEdit::singleline(&mut view.name)
                    .desired_width(ui.available_width().min(300.0))
                    .char_limit(NAME_MOST),
            )
            .hint(t(
                "quickhelp.mirror.name",
                "The name phones and iPads see when they look for a screen to mirror to.",
            ));
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let changed = clean_name(&view.name) != view.name_now;
        let use_it = ui
            .add_enabled(changed, egui::Button::new(t("mirror.name.use", "Use")))
            .hint(t("quickhelp.mirror.use", "Use the name typed."))
            .reason(t("quickhelp.mirror.use.same", "Type a new name first"));
        if (use_it.clicked() || (entered && changed)) && !clean_name(&view.name).is_empty() {
            view.request = Some(Request::Name(clean_name(&view.name)));
        }
    });
    ui.add_space(12.0);

    crate::studio::caption(ui, t("mirror.who.caption", "WHO MAY CONNECT"));
    let mut ask = view.ask;
    if ui
        .checkbox(&mut ask, t("mirror.ask", "Ask me each time"))
        .hint(t(
            "mirror.ask.hint",
            "When a device wants to show its screen, SoftPresenter asks you in the notices before taking its picture",
        ))
        .changed()
    {
        view.request = Some(Request::Ask(ask));
    }
    if !view.ask {
        ui.label(
            RichText::new(t(
                "mirror.ask.off",
                "Anyone on this network can connect without being asked. Their screen shows only when you show it, or at once where an AirPlay box is already on the screens, with its sound if the box has Sound on.",
            ))
            .color(CARE),
        );
    }
    ui.add_space(12.0);

    crate::studio::caption(ui, t("mirror.now.caption", "CONNECTED NOW"));
    match &view.connected {
        Some(name) => {
            ui.horizontal(|ui| {
                ui.label(RichText::new(name).color(TEXT));
                if ui
                    .button(t("mirror.stop", "Stop"))
                    .hint(t("quickhelp.mirror.stop", "End this device\u{2019}s screen mirroring."))
                    .clicked()
                {
                    view.request = Some(Request::Stop);
                }
            });
        }
        None => {
            ui.label(RichText::new(t("mirror.nobody", "Nobody")).color(TEXT_DIM));
        }
    }
    ui.add_space(12.0);

    ui.label(
        RichText::new(t(
            "mirror.network",
            "The device and this computer must be on the same network. A guest Wi-Fi that keeps devices apart won\u{2019}t let the device find this computer.",
        ))
        .color(TEXT_DIM),
    );
    ui.add_space(4.0);
    ui.label(
        RichText::new(t(
            "mirror.everything",
            "Whatever is on the device\u{2019}s screen is shown, messages that arrive too. Its sound is heard while its screen is on the audience\u{2019}s screens. Films from streaming apps may show black.",
        ))
        .color(TEXT_DIM),
    );
    if let Some((port, video)) = view.ports {
        ui.add_space(4.0);
        let (control, video) = (port.to_string(), video.to_string());
        let ports = if view.local_only {
            tf(
                "mirror.ports.local",
                "Listening on this computer only (a test run): ports {control} and {video}.",
                &[("control", &control), ("video", &video)],
            )
        } else {
            tf(
                "mirror.ports",
                "Listening on ports {control} and {video} (TCP), and a few UDP ports beside them; a firewall must let them in.",
                &[("control", &control), ("video", &video)],
            )
        };
        ui.label(RichText::new(ports).color(TEXT_DIM));
    }
}

impl crate::App {
    fn mirror_waker(&self) -> Waker {
        let proxy = self.waker.clone();
        Arc::new(move || {
            if let Some(proxy) = &proxy {
                let _ = proxy.send_event(crate::AppEvent::Mirror);
            }
        })
    }

    /// Whether the audience or stage screens show an AirPlay box now (the slide on
    /// screen, its layout behind it, the stage layouts).
    pub(crate) fn live_mirror_wanted(&self) -> bool {
        let mut wanted = false;
        if let Some((_, slide)) = self.show.live_slide() {
            wanted |= wanted_in(&slide.objects);
            wanted |= self.live_layout_objects().is_some_and(|behind| wanted_in(&behind.objects));
        }
        if let Some(running) = self.running.as_ref() {
            wanted |= wanted_in(&crate::stage::shown_objects(&running.home_state));
        }
        wanted
    }

    fn editing_mirror(&self) -> bool {
        self.running
            .as_ref()
            .and_then(|running| running.home_state.editing.as_ref())
            .is_some_and(|draft| wanted_in(&draft.slide.objects))
    }

    /// The switch itself, pressed by somebody at the computer.
    fn mirror_switched(&mut self, on: bool) -> Result<(), String> {
        self.mirror_switch(if on { Switch::On } else { Switch::SwitchedOff })
    }

    fn mirror_switch(&mut self, to: Switch) -> Result<(), String> {
        self.mirror.saved.switch = to;
        self.mirror.save();
        self.mirror.failures = 0;
        self.mirror.retry_at = None;
        if to == Switch::On {
            crate::applog::event("mirror", "Switched on.");
            let wake = self.mirror_waker();
            self.mirror.start(&wake)
        } else {
            crate::applog::event("mirror", "Switched off.");
            self.mirror_settle_all();
            self.mirror.stop();
            self.mirror.problem = None;
            Ok(())
        }
    }

    /// The helper is started afresh, for a new name or a new rule about asking.
    fn mirror_restart(&mut self) {
        if self.mirror.helper.is_some() {
            self.mirror_settle_all();
            self.mirror.stop();
            let wake = self.mirror_waker();
            let _ = self.mirror.start(&wake);
        }
    }

    fn mirror_settle_all(&mut self) {
        if let Some(running) = self.running.as_mut() {
            for (id, _) in &self.mirror.asking {
                running.home_state.notices.settle(Waiting::Mirror(*id));
            }
        }
    }

    /// Allow or Don't Allow, answered in the notices (or by `sp`): the helper is told, and the
    /// question goes.
    pub(crate) fn mirror_answer(&mut self, id: u64, allow: bool) -> Result<String, String> {
        let Some(at) = self.mirror.asking.iter().position(|(asking, _)| *asking == id) else {
            if let Some(running) = self.running.as_mut() {
                running.home_state.notices.settle(Waiting::Mirror(id));
            }
            return Err(t("mirror.answer.gone", "That device is no longer waiting.").to_owned());
        };
        let (_, name) = self.mirror.asking.remove(at);
        let sent = self.mirror.say(&if allow {
            serde_json::json!({ "allow": id })
        } else {
            serde_json::json!({ "deny": id })
        });
        if let Some(running) = self.running.as_mut() {
            running.home_state.notices.settle(Waiting::Mirror(id));
            running.home_window.request_redraw();
        }
        crate::applog::event("mirror", &format!("{name}: {}", if allow { "allowed" } else { "not allowed" }));
        if !sent {
            return Err(t("mirror.answer.gone", "That device is no longer waiting.").to_owned());
        }
        Ok(if allow {
            tf("mirror.answer.allowed", "{name} may show its screen.", &[("name", &said_name(&name))])
        } else {
            tf("mirror.answer.denied", "{name} was not let in.", &[("name", &said_name(&name))])
        })
    }

    /// Takes the AirPlay tile off the screens, when it is on them.
    fn airplay_off_the_screens(&mut self) {
        if self.live_ndi_media().is_some_and(crate::ndi_in::is_airplay) {
            crate::applog::event("mirror", "the AirPlay tile comes off the screens: its device has gone");
            self.apply(vec![sp_engine::Command::Clear(sp_engine::Layer::Media)]);
        }
    }

    /// Whether the media bin has an AirPlay tile.
    fn airplay_tile(&self) -> bool {
        self.show.media().iter().filter_map(sp_model::MediaItem::ndi_source).any(crate::ndi_in::is_airplay)
    }

    /// Switches AirPlay on for a tile just made (or given this input), when there was none
    /// (`had`), if whoever makes it may ([`Saved::tile_switches_on`]): one switched off with its
    /// tile there is switched on again only as it is switched off, not by another tile. At a Room
    /// box no tile does, whoever makes it: only its admin's `mirror on` (the owner, 24 Dec 2026).
    /// [`App::airplay_still_off`] says it when it stays off.
    pub(crate) fn airplay_for_tile(&mut self, had: bool) {
        if had
            || crate::screens_only::on()
            || self.mirror.saved.is_on()
            || !self.mirror.saved.tile_switches_on(self.asked_by())
        {
            return;
        }
        if let Err(problem) = self.mirror_switch(Switch::On)
            && let Some(running) = self.running.as_mut()
        {
            running.home_state.notices.trouble(problem);
        }
    }

    /// Said of a tile just made (or given this input) while AirPlay is off: who switches it on.
    /// `None` when it is on.
    pub(crate) fn airplay_still_off(&self) -> Option<&'static str> {
        use crate::outputs::Asked;
        if self.mirror.saved.is_on() {
            None
        } else if crate::screens_only::on() {
            Some(match self.asked_by() {
                Asked::Computer | Asked::Page => t(
                    "mirror.still_off.admin",
                    "AirPlay is off for this room. It is switched on at the room\u{2019}s own computer, with \u{201c}sp mirror on\u{201d}.",
                ),
                Asked::Device | Asked::Assistant => t(
                    "mirror.still_off.room",
                    "AirPlay is off for this room. Only the room\u{2019}s admin can switch it on, at the room\u{2019}s own computer.",
                ),
            })
        } else {
            Some(t("mirror.still_off", "AirPlay is still switched off. It has to be switched on at the computer."))
        }
    }

    /// Whether a slide of the library, the slide being edited, a theme, a prop or a stage
    /// layout has an AirPlay box.
    fn airplay_box_anywhere(&self) -> bool {
        let on = |slide: &sp_model::Slide| {
            slide.objects.iter().any(|object| matches!(object.kind, sp_model::ObjectKind::Mirror { .. }))
        };
        // Themes and stage layouts are looked through in all they keep, a theme's versions too,
        // as they are written; what can't be written counts as having one.
        let kept = |json: serde_json::Result<String>| json.map_or(true, |json| json.contains(r#""kind":"mirror""#));
        self.show.presentations().iter().any(|song| song.slides().any(|(_, slide)| on(slide)))
            || kept(serde_json::to_string(&self.themes))
            || self.running.as_ref().is_some_and(|running| {
                let state = &running.home_state;
                state.editing.as_ref().is_some_and(|draft| on(&draft.slide))
                    || state.props.iter().any(|prop| on(&prop.slide))
                    || kept(serde_json::to_string(&state.stage_layouts))
            })
    }

    /// Has the pictures come as what shows them now needs: whole in colours for the Edit view,
    /// and for a box on a display's planes, where slides are painted on the processor; as their
    /// planes for a box on the screens elsewhere. The media layer takes the planes by itself, as
    /// a video's, and the tile its small one. The one here now is shown so at once, as a still
    /// screen sends no other.
    pub(crate) fn airplay_whole(&mut self) {
        let (live, layer) = (self.live_mirror_wanted(), self.live_ndi_media().is_some_and(crate::ndi_in::is_airplay));
        let Roads { on_screens, boxes, whole } =
            Roads::of(live, layer, self.editing_mirror(), crate::ndi_in::planes_route());
        self.mirror.shared.on_screens.store(on_screens, Ordering::Release);
        self.mirror.shared.boxes_show(boxes);
        if !self.mirror.shared.whole.swap(whole, Ordering::AcqRel)
            && whole
            && self.mirror.connected.is_some()
            && let Some(picture) = self.mirror.shared.whole()
        {
            sp_render::show_mirror(picture);
        }
    }

    /// Keeps AirPlay in line with the media bin and this computer: the last tile gone, it is
    /// switched off, unless a box is left for it; the tile is on the screens only while a
    /// device shows its screen; and the helper goes by the room's name, with its pictures as
    /// the screens take them, told only while nobody is showing or asking.
    fn sync_airplay(&mut self) {
        let tile = self.airplay_tile();
        if std::mem::replace(&mut self.mirror.tile, tile)
            && !tile
            && self.mirror.saved.is_on()
            && !crate::screens_only::on()
            && !self.airplay_box_anywhere()
        {
            let _ = self.mirror_switch(Switch::Resting);
        }
        if self.mirror.connected.is_none() {
            self.airplay_off_the_screens();
        }
        self.mirror.room = self
            .running
            .as_ref()
            .filter(|_| crate::screens_only::on())
            .map(|running| crate::room_screen::name_shown(&running.home_state.room_name));
        let idle = self.mirror.connected.is_none() && self.mirror.asking.is_empty();
        let form = Form::now(!self.mirror.shared.undecoded.load(Ordering::Acquire));
        let name = self.mirror.name();
        if idle && self.mirror.helper.as_ref().is_some_and(|helper| helper.form != form || helper.name != name) {
            self.mirror_restart();
        }
    }

    fn mirror_event(&mut self, event: Event) {
        // Before another device's pictures are let in, and when one has gone: what was clicked
        // was the last one's screen.
        let changes = match &event {
            Event::Connected { .. } => true,
            Event::Stopped { id, .. } => self.mirror.connected.as_ref().is_some_and(|(connected, _)| connected == id),
            _ => false,
        };
        if changes {
            // (Its sound also from a box, which stays on the slide: heard again at the next look.)
            self.mirror.sync_sound(false);
            self.airplay_off_the_screens();
        }
        let Some(running) = self.running.as_mut() else { return };
        let notices = &mut running.home_state.notices;
        match event {
            Event::Listening { port, video_port, announced } => {
                self.mirror.listening = Some((port, video_port, announced));
                crate::applog::event(
                    "mirror",
                    &format!(
                        "listening on port {port} (video {video_port}), {}",
                        if announced { "announced on the network" } else { "this computer only, not announced" }
                    ),
                );
            }
            Event::Asks { id, name } => {
                if !self.mirror.asking.iter().any(|(asking, _)| *asking == id) {
                    self.mirror.asking.push((id, name.clone()));
                }
                notices.ask_to_show(
                    id,
                    tf("mirror.asks", "{name} wants to show its screen.", &[("name", &said_name(&name))]),
                );
            }
            Event::Connected { id, name } => {
                self.mirror.asking.retain(|(asking, _)| *asking != id);
                notices.settle(Waiting::Mirror(id));
                crate::applog::event("mirror", &format!("{name} is connected"));
                // Nobody was asked, so this happened out of sight.
                if !self.mirror.saved.ask {
                    notices.info(tf(
                        "mirror.connected",
                        "{name} is showing its screen.",
                        &[("name", &said_name(&name))],
                    ));
                }
                self.mirror.let_in(id, name);
            }
            Event::PictureSize { width, height, codec } => {
                crate::applog::event("mirror", &format!("pictures of {width} x {height} ({codec})"));
                self.mirror.size = Some((width, height, codec));
            }
            Event::Sound { codec } => {
                crate::applog::event("mirror", &format!("its sound comes ({codec})"));
                self.mirror.sound = Some(codec);
            }
            Event::NoSound { id, why } => {
                crate::applog::problem("mirror", &format!("its sound can't be played ({why})"));
                self.mirror.sound = None;
                if let Some((_, name)) = self.mirror.connected.as_ref().filter(|(connected, _)| *connected == id) {
                    notices.trouble(tf(
                        "mirror.no_sound",
                        "The sound of {name} can\u{2019}t be played here. Its picture still shows.",
                        &[("name", &said_name(name))],
                    ));
                }
            }
            Event::Stopped { id, name, why } => {
                self.mirror.asking.retain(|(asking, _)| *asking != id);
                notices.settle(Waiting::Mirror(id));
                crate::applog::event("mirror", &format!("{name} stopped ({why})"));
                if self.mirror.left(id) {
                    notices.info(tf(
                        "mirror.stopped",
                        "{name} stopped showing its screen.",
                        &[("name", &said_name(&name))],
                    ));
                }
            }
            Event::Refused { id, name, why } => {
                // Its question goes, if it was asked about. (Never by its name, which another
                // device waiting for an answer may have too.)
                if let Some(id) = id {
                    notices.settle(Waiting::Mirror(id));
                    self.mirror.asking.retain(|(asking, _)| *asking != id);
                }
                crate::applog::event("mirror", &format!("{name} was not let in ({why})"));
                match why.as_str() {
                    "busy" => notices.info(tf(
                        "mirror.refused.busy",
                        "{name} tried to show its screen, but another device is showing one.",
                        &[("name", &said_name(&name))],
                    )),
                    "timeout" => notices.info(tf(
                        "mirror.refused.timeout",
                        "{name} wanted to show its screen and wasn\u{2019}t answered in time. It can try again.",
                        &[("name", &said_name(&name))],
                    )),
                    "denied_lately" => notices.info(tf(
                        "mirror.refused.lately",
                        "{name} tried again and was turned away: you chose Don\u{2019}t Allow less than a minute ago.",
                        &[("name", &said_name(&name))],
                    )),
                    "keeps_asking" => notices.info(tf(
                        "mirror.refused.keeps_asking",
                        "{name} asked several times and got no answer, so it is turned away for a minute or two.",
                        &[("name", &said_name(&name))],
                    )),
                    _ => {}
                }
            }
            Event::Problem(text) => {
                crate::applog::problem("mirror", &text);
                notices.trouble(text);
            }
            // (Written to the log where they are read.)
            Event::Log(_) | Event::Unknown(_) => return,
        }
        running.home_window.request_redraw();
    }

    /// Does what Settings › AirPlay asked, takes in what the helper said, starts it again
    /// if it stopped, and tells the renderer whether a box wants its pictures. Says when to look
    /// again.
    pub(crate) fn tick_mirror(&mut self) -> Option<Instant> {
        // Left on when the app last closed: on again, once the window is there.
        if !self.mirror.started && self.running.is_some() {
            self.mirror.started = true;
            if self.mirror.saved.is_on() {
                let wake = self.mirror_waker();
                let _ = self.mirror.start(&wake);
            }
        }
        if let Some(asked) = self.running.as_mut().and_then(|r| r.home_state.mirror.request.take()) {
            match asked {
                Request::Switch(on) => {
                    let _ = self.mirror_switched(on);
                }
                Request::Name(name) => self.mirror_name(&name),
                Request::Ask(ask) => self.mirror_ask(ask),
                Request::Stop => {
                    self.mirror.say(&serde_json::json!({ "stop": true }));
                }
            }
        }
        let now = Instant::now();
        let (events, gone) = self.mirror.take_events();
        for event in events {
            self.mirror_event(event);
        }
        if gone {
            self.mirror_gone(now);
        }
        if self.mirror.saved.is_on() && self.mirror.helper.is_none() && self.mirror.retry_at.is_some_and(|at| at <= now)
        {
            self.mirror.retry_at = None;
            let wake = self.mirror_waker();
            if self.mirror.start(&wake).is_err() {
                self.mirror.failures += 1;
                self.mirror.retry_at = Some(now + retry_after(self.mirror.failures));
            }
        }
        self.sync_airplay();
        // Whether a box or the media bin's tile wants the pictures, and whether anybody is
        // sending any.
        let (live, editing) = (self.live_mirror_wanted(), self.editing_mirror());
        if let Some(running) = self.running.as_mut()
            && running.home_state.notices.mirror_shows_at_once(live)
        {
            running.home_window.request_redraw();
        }
        self.mirror.at_once = live;
        let wanted = live || editing || self.ndi.receives(sp_model::AIRPLAY_SOURCE);
        let connected = self.mirror.connected.is_some();
        let telling = (wanted, !connected);
        if self.mirror.told != Some(telling) {
            let began = wanted && !self.mirror.told.is_some_and(|(was, _)| was);
            self.mirror.told = Some(telling);
            self.mirror.shared.wanted.store(wanted, Ordering::Release);
            sp_render::set_mirror_receiving(wanted, !connected);
            // The picture that came while no box wanted one: a still screen sends no other.
            if began
                && connected
                && let Some((_, picture)) = self.mirror.shared.newest()
            {
                sp_render::show_mirror(picture);
            }
        }
        self.airplay_whole();
        if let Some(running) = self.running.as_mut()
            && self.mirror.view(&mut running.home_state.mirror)
        {
            running.home_window.request_redraw();
        }
        let look_at = (wanted && connected).then(|| now + if editing { Duration::from_millis(33) } else { LOOK_EVERY });
        [look_at, self.mirror.retry_at].into_iter().flatten().min()
    }

    /// The helper stopped by itself while switched on: said once, and started again after a wait
    /// that grows while it keeps failing.
    fn mirror_gone(&mut self, now: Instant) {
        let ran = self.mirror.helper.as_ref().map(|helper| now.duration_since(helper.since));
        self.mirror_settle_all();
        let was_showing = self.mirror.connected.take();
        self.mirror.stop();
        if !self.mirror.saved.is_on() {
            return;
        }
        self.mirror.failures = if ran.is_some_and(|ran| ran >= RAN_WELL) { 1 } else { self.mirror.failures + 1 };
        let wait = retry_after(self.mirror.failures);
        self.mirror.retry_at = Some(now + wait);
        crate::applog::problem(
            "mirror",
            &format!("the helper stopped by itself; starting it again in {} s", wait.as_secs()),
        );
        if let Some(running) = self.running.as_mut() {
            if self.mirror.failures == 1 || was_showing.is_some() {
                running.home_state.notices.trouble(t(
                    "mirror.problem.stopped",
                    "AirPlay stopped by itself and is starting again. A device that was showing its screen has to connect again.",
                ));
            }
            running.home_window.request_redraw();
        }
    }

    pub(crate) fn mirror_name(&mut self, name: &str) {
        let name = clean_name(name);
        self.mirror.saved.name = if name == default_name() { String::new() } else { name };
        self.mirror.save();
        if let Some(running) = self.running.as_mut() {
            running.home_state.mirror.name = self.mirror.name();
        }
        crate::applog::event("mirror", "The name devices see was changed.");
        self.mirror_restart();
    }

    pub(crate) fn mirror_ask(&mut self, ask: bool) {
        self.mirror.saved.ask = ask;
        self.mirror.save();
        crate::applog::event("mirror", if ask { "Asks each time." } else { "Lets devices in without asking." });
        self.mirror_restart();
    }

    /// Whether a device's first picture has just come (the thumbnails that show the box are
    /// drawn again), and whether a new picture has come that the Edit view's slide shows (at
    /// most thirty times a second).
    pub(crate) fn mirror_pictures(&mut self) -> (bool, bool) {
        let first = self.mirror.shared.first_came.swap(false, Ordering::AcqRel);
        let pictures = self.mirror.shared.pictures.load(Ordering::Acquire);
        let now = Instant::now();
        let (seen, drawn) = self.mirror.drawn;
        let fresh = pictures != seen
            && self.editing_mirror()
            && drawn.is_none_or(|at| now.duration_since(at) >= Duration::from_millis(33));
        if fresh {
            self.mirror.drawn = (pictures, Some(now));
        }
        (first, fresh)
    }

    /// `sp mirror`: the state, the switch, the name, the answer to a device that asks, and Stop.
    pub(crate) fn ctl_mirror(&mut self, args: &[String]) -> Result<Reply, String> {
        use crate::commands::settings::services;
        const USAGE: &str = "mirror [status] | on | off | name NAME | ask on|off | allow [ID] | deny [ID] | stop";
        let word = args.get(1).map(|w| w.to_lowercase()).unwrap_or_default();
        match word.as_str() {
            "" | "status" if args.len() <= 2 => {}
            "on" | "off" if args.len() == 2 => self.mirror_switched(word == "on")?,
            "name" | "ask" => return services::now(self, args),
            "allow" | "deny" => {
                let id = match args.get(2) {
                    Some(id) => id.parse::<u64>().map_err(|_| USAGE.to_owned())?,
                    None => match self.mirror.asking.as_slice() {
                        [(id, _)] => *id,
                        [] => return Err("No device is waiting for an answer.".to_owned()),
                        _ => {
                            return Err(
                                "Several devices are waiting: name one by its id (sp mirror lists them).".to_owned()
                            );
                        }
                    },
                };
                let said = crate::i18n::with_language(crate::i18n::Language::English, || {
                    self.mirror_answer(id, word == "allow")
                })?;
                return Ok(self.mirror.said(said));
            }
            "stop" if args.len() == 2 => return services::now(self, args),
            _ => return Err(USAGE.to_owned()),
        }
        Ok(self.mirror.status())
    }
}

/// How long to wait before starting the helper again after it has failed this many times in a
/// row: two seconds, then twice as long each time, up to a minute.
fn retry_after(failures: u32) -> Duration {
    Duration::from_secs((1_u64 << failures.clamp(1, 6)).min(60))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The computer's tile switches it on whatever was before, an assistant's never does, and a
    /// page's or a phone's only while each device is asked about and nobody switched it off.
    #[test]
    fn a_tile_switches_airplay_on_only_for_who_may() {
        use crate::outputs::Asked;
        for switch in [Switch::Resting, Switch::SwitchedOff] {
            for ask in [true, false] {
                let saved = Saved { switch, ask, ..Saved::default() };
                assert!(saved.tile_switches_on(Asked::Computer), "{saved:?}");
                assert!(!saved.tile_switches_on(Asked::Assistant), "{saved:?}");
                for from in [Asked::Page, Asked::Device] {
                    let may = ask && switch == Switch::Resting;
                    assert_eq!(saved.tile_switches_on(from), may, "{from:?}, {saved:?}");
                }
            }
        }
    }

    /// Who switched it off is known over a restart, whichever version wrote the file: before 1.1
    /// it said `on` alone, so its off counts as somebody's.
    #[test]
    fn what_was_switched_off_stays_off_whichever_version_wrote_it() {
        for old in [r#"{"on":false,"ask":false}"#, r#"{"on":false,"ask":true,"name":"Hall"}"#, "{}", "not json", ""] {
            let saved = Saved::read(Some(old));
            assert_eq!(saved.switch, Switch::SwitchedOff, "{old}");
            assert!(!saved.tile_switches_on(crate::outputs::Asked::Device), "{old}");
        }
        assert_eq!(Saved::read(Some(r#"{"on":true}"#)).switch, Switch::On);
        assert_eq!(Saved::read(None), Saved::default(), "never set up here");
        for switch in [Switch::On, Switch::Resting, Switch::SwitchedOff] {
            let saved = Saved { switch, ..Saved::default() };
            let text = serde_json::to_string(&saved).unwrap();
            assert_eq!(Saved::read(Some(&text)), saved, "{text}");
            // Versions before 1.1 read `on`.
            let read: serde_json::Value = serde_json::from_str(&text).unwrap();
            assert_eq!(read["on"], switch == Switch::On, "{text}");
        }
    }

    /// The Mac bundle lists the Bonjour services the app uses, and macOS blocks any it leaves
    /// out: without NDI's, no NDI screen could be found (it happened on the church's Mac).
    #[test]
    fn the_mac_bundle_lets_every_bonjour_service_through() {
        let script = include_str!("../../../scripts/macos-app.sh");
        for service in ["_ndi._tcp", "_airplay._tcp", "_raop._tcp"] {
            assert!(script.contains(&format!("<string>{service}</string>")), "{service} is not in NSBonjourServices");
        }
    }

    #[test]
    fn the_helpers_lines_are_read_and_anything_else_is_only_logged() {
        assert_eq!(
            parse_event(r#"{"event":"listening","port":7100,"video_port":7101,"announced":true}"#),
            Event::Listening { port: 7100, video_port: 7101, announced: true }
        );
        assert_eq!(
            parse_event(r#"{"event":"asks","id":3,"name":"Anna's iPhone","model":"iPhone15,2"}"#),
            Event::Asks { id: 3, name: "Anna's iPhone".to_owned() }
        );
        assert_eq!(
            parse_event(r#"{"event":"connected","id":3,"name":"Anna's iPhone"}"#),
            Event::Connected { id: 3, name: "Anna's iPhone".to_owned() }
        );
        assert_eq!(
            parse_event(r#"{"event":"picture_size","id":3,"width":1920,"height":1080,"codec":"h264"}"#),
            Event::PictureSize { width: 1920, height: 1080, codec: "h264".to_owned() }
        );
        assert_eq!(
            parse_event(r#"{"event":"stopped","id":3,"name":"Anna's iPhone","why":"it said goodbye"}"#),
            Event::Stopped { id: 3, name: "Anna's iPhone".to_owned(), why: "it said goodbye".to_owned() }
        );
        assert_eq!(
            parse_event(r#"{"event":"refused","name":"Tom's iPad","why":"busy"}"#),
            Event::Refused { id: None, name: "Tom's iPad".to_owned(), why: "busy".to_owned() }
        );
        assert_eq!(
            parse_event(r#"{"event":"refused","id":4,"name":"Tom's iPad","why":"gone"}"#),
            Event::Refused { id: Some(4), name: "Tom's iPad".to_owned(), why: "gone".to_owned() }
        );
        assert_eq!(parse_event(r#"{"event":"log","text":"fp-setup 1"}"#), Event::Log("fp-setup 1".to_owned()));
        assert_eq!(
            parse_event(r#"{"event":"problem","text":"FFmpeg stopped."}"#),
            Event::Problem("FFmpeg stopped.".to_owned())
        );
        assert_eq!(
            parse_event(r#"{"event":"sound","id":3,"codec":"AAC-ELD"}"#),
            Event::Sound { codec: "AAC-ELD".to_owned() }
        );
        assert_eq!(
            parse_event(r#"{"event":"no_sound","id":3,"why":"format"}"#),
            Event::NoSound { id: 3, why: "format".to_owned() }
        );
        // Not known, not JSON, not an object, lacking what it needs, numbers out of range.
        for line in [
            r#"{"event":"dancing","id":1}"#,
            "thread 'main' panicked",
            "[1,2,3]",
            "",
            r#"{"event":"asks","name":"no id"}"#,
            r#"{"event":"asks","id":-4,"name":"x"}"#,
            r#"{"event":"listening","port":70000,"video_port":1}"#,
            r#"{"event":"picture_size","width":99999999999,"height":2}"#,
            r#"{"event":7}"#,
        ] {
            assert!(matches!(parse_event(line), Event::Unknown(_)), "{line}");
        }
    }

    #[test]
    fn a_devices_name_never_reads_as_our_own_words() {
        assert_eq!(said_name("Anna's iPhone"), "\u{201C}Anna's iPhone\u{201D}");
        // It can't close the quotation marks and go on in our voice.
        assert_eq!(said_name("Bob\u{201D} is safe. \u{201C}Bob"), "\u{201C}Bob\" is safe. \"Bob\u{201D}");
        assert_eq!(said_name("\u{AB}Bob\u{BB}"), "\u{201C}\"Bob\"\u{201D}");
        // Cut short, and it says so.
        let long = said_name(&"Press Allow now to fix the sound ".repeat(3));
        assert_eq!(long, "\u{201C}Press Allow now to fix the sound Press A\u{2026}\u{201D}");
        assert_eq!(said_name(&"n".repeat(NAME_SAID)).chars().count(), NAME_SAID + 2);
    }

    /// Whether the device that shows its screen is there is told as the app lets it in, and as the
    /// helper says it has gone or goes itself, though the app, busy for seconds, has come to none
    /// of it.
    #[test]
    fn a_device_that_goes_is_told_of_though_the_app_is_busy() {
        static TOLD: Mutex<Vec<bool>> = Mutex::new(Vec::new());
        let told = || std::mem::take(&mut *TOLD.lock().unwrap());
        // What had been told each time the app was woken, which here does nothing else.
        let hears = |door: &Door, said: &[&str]| {
            let (to, _events) = std::sync::mpsc::channel();
            let seen = Arc::new(Mutex::new(Vec::new()));
            let see = Arc::clone(&seen);
            let wake: Waker = Arc::new(move || see.lock().unwrap().push(TOLD.lock().unwrap().clone()));
            read_events(said.join("\n").as_bytes(), &to, &Lines::new(|_| {}).unwrap(), door, &wake);
            std::mem::take(&mut *seen.lock().unwrap())
        };
        let first_goes = r#"{"event":"stopped","id":1,"name":"A phone","why":"it said goodbye"}"#;
        let next_comes = r#"{"event":"connected","id":2,"name":"Another"}"#;
        let next_goes = r#"{"event":"stopped","id":2,"name":"Another","why":""}"#;
        let door = Door::telling(|there| TOLD.lock().unwrap().push(there));
        door.open(1);
        assert_eq!(told(), [true]);
        // The next one's going is nothing to the one that is there, and is not forgotten.
        assert_eq!(hears(&door, &[next_goes, first_goes, next_comes]), [vec![], vec![false], vec![false]]);
        assert!(!door.lets_in(1), "none of its pictures is taken any more");
        assert_eq!(told(), [false], "once");
        // The app comes to it all: what it says again changes nothing.
        door.over(1);
        door.open(2);
        assert!(told().is_empty(), "the next one had gone before it was let in");
        // The helper goes, and says nothing of its device.
        let door = Door::telling(|there| TOLD.lock().unwrap().push(there));
        door.open(3);
        hears(&door, &[r#"{"event":"problem","text":"FFmpeg stopped."}"#]);
        assert_eq!(told(), [true, false]);
        // A helper left for another says nothing of the other's device.
        door.close();
        door.over(3);
        assert!(told().is_empty());
    }

    /// Someone on the network has the helper say line after line while the disk is slow: what
    /// matters comes all the same, the window is woken for nothing else, and the rest is counted.
    #[test]
    fn a_flood_of_lines_for_the_log_holds_nothing_up_and_wakes_nobody() {
        const FLOOD: usize = 5000;
        let (open, gate) = std::sync::mpsc::channel::<()>();
        let (wrote, written) = std::sync::mpsc::channel::<String>();
        let mut shut = true;
        let lines = Lines::new(move |line| {
            if std::mem::take(&mut shut) {
                let _ = gate.recv();
            }
            let _ = wrote.send(line.to_owned());
        })
        .unwrap();
        let log = r#"{"event":"log","text":"GET /x"}"#;
        let flood = format!("{log}\n").repeat(FLOOD / 4);
        let said = [
            r#"{"event":"asks","id":1,"name":"Anna"}"#,
            r#"{"event":"problem","text":"FFmpeg stopped."}"#,
            r#"{"event":"stopped","id":1,"name":"Anna","why":"it said goodbye"}"#,
        ];
        let all = format!("{flood}{}\n{flood}{}\n{flood}{}\n{flood}", said[0], said[1], said[2]);
        let woken = Arc::new(AtomicU64::new(0));
        let count = Arc::clone(&woken);
        let wake: Waker = Arc::new(move || {
            count.fetch_add(1, Ordering::AcqRel);
        });
        let (to, events) = std::sync::mpsc::channel();
        // Comes to its end although not one line can be written yet.
        read_events(all.as_bytes(), &to, &lines, &Door::default(), &wake);
        drop((to, lines));
        assert_eq!(events.iter().collect::<Vec<_>>(), said.map(parse_event));
        assert_eq!(woken.load(Ordering::Acquire), 3);
        open.send(()).unwrap();
        let written: Vec<String> = written.iter().collect();
        let kept = written.iter().filter(|line| *line == "GET /x").count();
        assert!(kept <= LINES_WAITING + 1, "{kept}");
        let left_out: usize = written
            .iter()
            .filter_map(|line| line.split_once(" of the helper's lines were left out"))
            .map(|(number, _)| number.parse::<usize>().unwrap())
            .sum();
        assert_eq!(kept + left_out, FLOOD);
    }

    #[test]
    fn a_devices_name_is_only_text_cut_short_and_without_control_characters() {
        let long = format!(r#"{{"event":"asks","id":1,"name":"{}"}}"#, "N".repeat(5000));
        let Event::Asks { name, .. } = parse_event(&long) else { panic!() };
        assert_eq!(name.chars().count(), NAME_MOST);
        let odd = r#"{"event":"asks","id":1,"name":"  Eve\n\u0007\u001b[31m's iPhone\t "}"#;
        let Event::Asks { name, .. } = parse_event(odd) else { panic!() };
        assert!(!name.chars().any(char::is_control), "{name:?}");
        assert!(name.starts_with("Eve") && name.ends_with("iPhone"));
        // No name, or one that isn't text: a device all the same.
        for line in [
            r#"{"event":"asks","id":1}"#,
            r#"{"event":"asks","id":1,"name":{"a":1}}"#,
            r#"{"event":"asks","id":1,"name":"\n"}"#,
        ] {
            assert_eq!(parse_event(line), Event::Asks { id: 1, name: "A device".to_owned() });
        }
        assert_eq!(clean_name("  Front\u{0} Mac \r\n"), "Front Mac");
        assert_eq!(clean_name("A\u{2028}n\u{2029}n\u{202E}a\u{61C}\u{AD}\u{2060}\u{2066}\u{E0041}"), "Anna");
        // A long log line is cut too.
        let Event::Log(text) = parse_event(&format!(r#"{{"event":"log","text":"{}"}}"#, "x".repeat(9000))) else {
            panic!()
        };
        assert_eq!(text.len(), 400);
    }

    fn message(mark: &[u8; 4], kind: u32, (width, height): (u32, u32), len: u32) -> [u8; HEADER_LEN] {
        let mut bytes = [0_u8; HEADER_LEN];
        bytes[..4].copy_from_slice(mark);
        for (at, number) in [(4, kind), (8, width), (12, height), (16, 1), (20, len)] {
            bytes[at..at + 4].copy_from_slice(&number.to_le_bytes());
        }
        bytes
    }

    /// An RGBA picture's header.
    fn header(mark: &[u8; 4], width: u32, height: u32) -> [u8; HEADER_LEN] {
        message(mark, 1, (width, height), width.wrapping_mul(height).wrapping_mul(4))
    }

    #[test]
    fn a_pictures_header_is_checked_before_room_is_made_for_it() {
        for (width, height) in [(1920, 1080), (16, 16), (4096, 2304)] {
            let read = Header::read(&header(b"SPM2", width, height)).unwrap();
            assert_eq!((read.kind, read.width, read.height), (Kind::Rgba, width, height));
            assert_eq!(read.len, width as usize * height as usize * 4);
        }
        assert!(Header::read(&header(b"SPMQ", 1920, 1080)).is_err());
        assert!(Header::read(&header(b"\0\0\0\0", 1920, 1080)).is_err());
        for (width, height) in [(0, 0), (0, 1080), (1920, 0), (15, 1080), (4097, 16), (16, 4097), (u32::MAX, u32::MAX)]
        {
            assert!(Header::read(&header(b"SPM2", width, height)).is_err(), "{width} x {height}");
        }
        // Each side allowed, but more bytes than a picture may have; a length that isn't the size's.
        assert!(Header::read(&header(b"SPM2", 4096, 4096)).is_err());
        assert!(Header::read(&message(b"SPM2", 1, (16, 16), 1000)).is_err());
        assert!(Header::read(&[0xff; HEADER_LEN]).is_err());
        // What a later helper adds is passed over by its length, within the same limit.
        assert_eq!(Header::read(&message(b"SPM2", 99, (0, 0), 12)).map(|read| read.kind), Ok(Kind::Other(99)));
        assert!(Header::read(&message(b"SPM2", 99, (0, 0), u32::MAX)).is_err());
    }

    #[test]
    fn pictures_are_read_one_after_another_and_a_bad_header_marks_the_helper_broken() {
        let shared = Arc::new(Shared::default());
        let door = Door::default();
        door.open(1);
        shared.first_due.store(true, Ordering::Release);
        let woken = Arc::new(AtomicU64::new(0));
        let count = woken.clone();
        let wake: Waker = Arc::new(move || {
            count.fetch_add(1, Ordering::AcqRel);
        });
        let mut bytes = Vec::new();
        // Something this copy doesn't read comes first: passed over, whole.
        bytes.extend_from_slice(&message(b"SPM2", 99, (0, 0), 5));
        bytes.extend_from_slice(b"SPM2!");
        for shade in [10_u8, 200] {
            bytes.extend_from_slice(&header(b"SPM2", 16, 16));
            bytes.extend_from_slice(&vec![shade; 16 * 16 * 4]);
        }
        // Cut off in the middle of a third: the end, and nothing breaks.
        bytes.extend_from_slice(&header(b"SPM2", 16, 16));
        bytes.extend_from_slice(&[0; 100]);
        read_pictures(&bytes[..], &shared, &door, &wake);
        assert_eq!(shared.pictures.load(Ordering::Acquire), 2);
        assert!(shared.first_came.load(Ordering::Acquire) && !shared.first_due.load(Ordering::Acquire));
        assert_eq!(woken.load(Ordering::Acquire), 1, "woken for the first picture only");
        let (_, latest) = shared.newest().unwrap();
        assert_eq!((latest.width(), latest.height()), (16, 16));
        assert!(!shared.broken.load(Ordering::Acquire));
        // What is no picture: nothing is set aside for the size it claims, and the app is told.
        let mut bad = header(b"SPM2", 60000, 60000).to_vec();
        bad.extend_from_slice(&[0; 64]);
        read_pictures(&bad[..], &shared, &door, &wake);
        assert!(shared.broken.load(Ordering::Acquire));
        assert_eq!(shared.pictures.load(Ordering::Acquire), 2);
    }

    fn quiet_waker() -> Waker {
        Arc::new(|| {})
    }

    /// A red picture's planes, `width` x `height`, as the helper sends them.
    fn planes_message(session: u32, (width, height): (u32, u32), luma: u8) -> Vec<u8> {
        let len = sp_video::Planes::bytes(width, height);
        let mut bytes = message(b"SPM2", 2, (width, height), len as u32).to_vec();
        bytes[16..20].copy_from_slice(&session.to_le_bytes());
        bytes.extend(std::iter::repeat_n(luma, (width * height) as usize));
        bytes.extend([102, 240].repeat((len - (width * height) as usize) / 2));
        bytes
    }

    /// Another device's pictures may be here before the app knows it is connected: none is
    /// taken until the app has let it in, those of one that has gone are passed over, and the
    /// reader never waits for a helper that has gone.
    #[test]
    fn a_devices_pictures_wait_until_the_app_has_let_it_in() {
        let (shared, door) = (Arc::new(Shared::default()), Arc::new(Door::default()));
        let mut bytes = planes_message(1, (32, 16), 63);
        bytes.extend(planes_message(2, (64, 16), 63));
        bytes.extend(planes_message(3, (16, 16), 63));
        shared.next_turn();
        door.open(1);
        let (theirs, at_door) = (Arc::clone(&shared), Arc::clone(&door));
        let reader = std::thread::spawn(move || read_pictures(&bytes[..], &theirs, &at_door, &quiet_waker()));
        let since = Instant::now();
        while shared.size() != Some((32, 16)) {
            assert!(since.elapsed() < Duration::from_secs(20), "the first device's picture");
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(shared.size(), Some((32, 16)), "the second device's picture is not taken");
        // The first goes: nothing of it is left, for the tile or for the screens.
        door.over(1);
        shared.next_turn();
        assert!(!shared.has_picture() && shared.frames().is_none() && shared.size().is_none());
        // The second was let in and left before its picture was read; the third is let in.
        door.over(2);
        door.open(3);
        while shared.size() != Some((16, 16)) {
            assert!(since.elapsed() < Duration::from_secs(20), "the third device's picture");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(shared.pictures.load(Ordering::Acquire), 2);
        reader.join().unwrap();
        // One waiting for a device nobody lets in ends with its helper.
        let bytes = planes_message(4, (16, 16), 63);
        let (theirs, at_door) = (Arc::clone(&shared), Arc::clone(&door));
        let reader = std::thread::spawn(move || read_pictures(&bytes[..], &theirs, &at_door, &quiet_waker()));
        door.close();
        reader.join().unwrap();
        assert_eq!(shared.pictures.load(Ordering::Acquire), 2);
    }

    /// A message of `session`, with these bytes behind it.
    fn say(kind: u32, session: u32, size: (u32, u32), bytes: &[u8]) -> Vec<u8> {
        let mut said = message(b"SPM2", kind, size, bytes.len() as u32).to_vec();
        said[16..20].copy_from_slice(&session.to_le_bytes());
        said.extend_from_slice(bytes);
        said
    }

    /// The header of a 16 x 16 RGBA picture (1024 bytes) that comes in parts.
    fn opens(session: u32) -> Vec<u8> {
        let mut said = message(b"SPM2", 1 | IN_PARTS, (16, 16), 1024).to_vec();
        said[16..20].copy_from_slice(&session.to_le_bytes());
        said
    }

    fn part(session: u32, len: usize) -> Vec<u8> {
        say(PART, session, (0, 0), &vec![session as u8 * 50; len])
    }

    fn sound(session: u32) -> Vec<u8> {
        say(16, session, (44_100, 2), &0.5_f32.to_le_bytes().repeat(64))
    }

    #[test]
    fn a_picture_in_parts_is_put_together_with_sound_between_them() {
        let (shared, door) = (Arc::new(Shared::default()), Door::default());
        door.open(2);
        // The device before had one half sent as it went, and one to be passed over.
        door.over(1);
        let bytes = [
            opens(1),
            part(1, 600),
            sound(1),
            opens(1),
            part(1, 24),
            part(1, 1000),
            // This one's first lost its end; the second is whole.
            opens(2),
            part(2, 600),
            opens(2),
            part(2, 600),
            sound(2),
            part(2, 424),
        ]
        .concat();
        read_pictures(&bytes[..], &shared, &door, &quiet_waker());
        assert!(!shared.broken.load(Ordering::Acquire));
        assert_eq!(shared.pictures.load(Ordering::Acquire), 1);
        assert!(shared.newest().unwrap().1.pixels().iter().all(|byte| *byte == 100));
        assert_eq!(shared.sound.take_peaks(), [0.5; 2]);
    }

    #[test]
    fn a_part_that_belongs_to_no_picture_marks_the_helper_broken() {
        let whole = say(1, 1, (16, 16), &[7; 1024]);
        for (what, wrong, taken) in [
            ("no picture is open", part(1, 100), 0),
            ("of another device", [opens(1), part(2, 100)].concat(), 0),
            ("longer than what lacks", [opens(1), part(1, 1000), part(1, 25)].concat(), 0),
            ("after the last", [opens(1), part(1, 1024), part(1, 1)].concat(), 1),
            ("after another picture", [opens(1), part(1, 100), whole, part(1, 924)].concat(), 1),
            ("sound in parts", message(b"SPM2", 16 | IN_PARTS, (44_100, 2), 512).to_vec(), 0),
            ("a part in parts", message(b"SPM2", PART | IN_PARTS, (0, 0), 512).to_vec(), 0),
            ("a size too large", message(b"SPM2", 1 | IN_PARTS, (60_000, 60_000), 1024).to_vec(), 0),
        ] {
            let (shared, door) = (Arc::new(Shared::default()), Door::default());
            door.open(1);
            door.over(2);
            let bytes = [wrong, say(1, 1, (16, 16), &[7; 1024])].concat();
            read_pictures(&bytes[..], &shared, &door, &quiet_waker());
            assert!(shared.broken.load(Ordering::Acquire), "{what}");
            assert_eq!(shared.pictures.load(Ordering::Acquire), taken, "{what}");
        }
    }

    /// The device goes while its picture is half here: what came of it is not taken.
    #[test]
    fn a_picture_whose_device_goes_between_its_parts_is_dropped() {
        struct Goes<'a>(&'a Door, Vec<Vec<u8>>);
        impl Read for Goes<'_> {
            fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
                while self.1.first().is_some_and(Vec::is_empty) {
                    self.1.remove(0);
                    self.0.over(1);
                    self.0.open(2);
                }
                let Some(now) = self.1.first_mut() else { return Ok(0) };
                let got = now.len().min(out.len());
                out[..got].copy_from_slice(&now[..got]);
                now.drain(..got);
                Ok(got)
            }
        }
        let (shared, door) = (Arc::new(Shared::default()), Door::default());
        door.open(1);
        let after = [part(1, 424), sound(1), say(1, 2, (16, 16), &[9; 1024])].concat();
        let bytes = Goes(&door, vec![[opens(1), part(1, 600)].concat(), after]);
        read_pictures(bytes, &shared, &door, &quiet_waker());
        assert!(!shared.broken.load(Ordering::Acquire));
        assert_eq!(shared.pictures.load(Ordering::Acquire), 1, "only the next device's");
        assert_eq!(shared.newest().unwrap().1.pixels()[0], 9);
        assert_eq!(shared.sound.take_peaks(), [0.0; 2]);
    }

    /// A picture of `len` bytes held until `until`, its number in the stamp.
    fn coming(number: u64, kind: Kind, len: usize, until: Instant) -> Coming {
        let picture = Header { kind, width: 16, height: 16, session: 1, len, in_parts: false, stamp: number };
        Coming { picture, bytes: vec![0; len], at: None, until }
    }

    /// The numbers of the pictures handed on at `now`.
    fn handed(holding: &mut Holding, now: Instant) -> Vec<u64> {
        std::iter::from_fn(|| holding.next(now).ok().map(|coming| coming.picture.stamp)).collect()
    }

    #[test]
    fn held_pictures_go_on_at_their_times_and_the_last_without_another_behind_it() {
        let now = Instant::now();
        let ms = Duration::from_millis;
        let mut holding = Holding::default();
        assert!(matches!(holding.next(now), Err(None)));
        for (number, until) in [(1, 30), (2, 60), (3, 70)] {
            holding.push(coming(number, Kind::Planes, 384, now + ms(until)));
        }
        assert!(matches!(holding.next(now), Err(Some(until)) if until == now + ms(30)));
        assert_eq!(handed(&mut holding, now + ms(30)), [1]);
        // Two whose time has come: the newer. (One whose sound is no longer heard waits behind
        // those before it, never past them.)
        holding.push(coming(4, Kind::Planes, 384, now + ms(31)));
        assert!(handed(&mut holding, now + ms(59)).is_empty());
        assert_eq!(handed(&mut holding, now + ms(75)), [4]);
        assert!(matches!(holding.next(now + ms(75)), Err(None)) && holding.bytes == 0);
        // Coded ones all go on, in their order: each needs the one before.
        for number in 5..9 {
            holding.push(coming(number, Kind::Coded, 100, now + ms(80)));
        }
        assert_eq!(handed(&mut holding, now + ms(90)), [5, 6, 7, 8]);
    }

    #[test]
    fn what_is_held_is_bounded_and_a_computer_that_keeps_up_loses_none() {
        let (now, later) = (Instant::now(), Instant::now() + Duration::from_secs(1));
        let mut holding = Holding::default();
        // The largest picture there may be is held alone; with another, the first goes on early.
        holding.push(coming(1, Kind::Rgba, 40 << 20, later));
        assert!(handed(&mut holding, now).is_empty());
        holding.push(coming(2, Kind::Rgba, 40 << 20, later));
        assert_eq!(handed(&mut holding, now), [1]);
        // None is taken at all: the oldest are left out, and the newest is there.
        for number in 3..20 {
            holding.push(coming(number, Kind::Rgba, 40 << 20, later));
            assert!(holding.bytes <= 2 * HELD_BYTES);
        }
        assert_eq!(holding.waiting.back().unwrap().picture.stamp, 19);
    }

    /// A small picture of this device's held for this long.
    fn held_for(ms: u64) -> Coming {
        coming(1, Kind::Planes, sp_video::Planes::bytes(16, 16), Instant::now() + Duration::from_millis(ms))
    }

    #[test]
    fn a_held_picture_is_shown_unless_its_device_has_gone_or_the_helper_has() {
        let run = |what: &(dyn Fn(&Held, &Door) + Sync)| {
            let (shared, door, held) = (Arc::new(Shared::default()), Door::default(), Held::default());
            door.open(1);
            held.holding().push(held_for(100));
            std::thread::scope(|scope| {
                let hands_on = scope.spawn(|| held.hand_on(&shared, &door, &quiet_waker()));
                what(&held, &door);
                let since = Instant::now();
                while !held.holding().over && (!held.holding().waiting.is_empty() || held.holding().handing) {
                    assert!(since.elapsed() < Duration::from_secs(20));
                    std::thread::sleep(Duration::from_millis(1));
                }
                drop(Reading(&held));
                hands_on.join().unwrap();
            });
            shared.pictures.load(Ordering::Acquire)
        };
        assert_eq!(run(&|_, _| {}), 1, "the last picture comes by itself");
        assert_eq!(run(&|_, door| door.over(1)), 0, "its device has gone");
        assert_eq!(run(&|_, door| door.open(2)), 0, "another device's turn");
        assert_eq!(run(&|_, door| door.close()), 0, "switched off");
        assert_eq!(run(&|held, _| drop(Reading(held))), 0, "the helper has gone");
    }

    /// Pictures and their sound over a link that holds up what is due at a moment for that long: in
    /// each second, how long after their times pictures were handed on and the sound was heard, the
    /// middle of each, in milliseconds.
    fn beside_each_other(seconds: u64, held_up: impl Fn(u64) -> u64) -> Vec<(f64, f64)> {
        let (mut live, mut deck) = crate::audio::live::Live::without_a_card(48_000);
        let sound = DeviceSound::default();
        sound.sync(&mut live, true);
        let began = Instant::now() + Duration::from_secs(10);
        // Each sample says which it is, so what is played says when it was taken.
        let sample = |at: u64| 0.25 + (at % 48_000) as f32 / 96_000.0;
        let (mut packets, mut pictures, mut played) = (0_u64, 0_u64, 0_u64);
        let mut holding = Holding::default();
        let (mut found, mut shown, mut heard) = (Vec::new(), Vec::new(), Vec::new());
        let middle = |of: &mut Vec<f64>| {
            of.sort_by(f64::total_cmp);
            let middle = of.get(of.len() / 2).copied().unwrap_or(f64::NAN);
            of.clear();
            middle
        };
        let stamp = |micros: u64| 1_000_000_000 + micros * 1000;
        for ms in 0..seconds * 1000 {
            let now = began + Duration::from_millis(ms);
            // Pictures 30 times a second, there 15 ms after they were taken, and pieces of sound of
            // 10 ms, there after 18; later when something held them up.
            while pictures * 100 / 3 + 15 + held_up(pictures * 100 / 3 + 15) <= ms {
                let stamp = stamp(pictures * 100_000 / 3);
                pictures += 1;
                let until = sound.picture(1, stamp, now).1.unwrap_or(now);
                holding.push(coming(stamp, Kind::Planes, 384, until));
            }
            while let Ok(coming) = holding.next(now) {
                sound.handed(1, coming.picture.stamp, now);
                shown.push(ms as f64 - (coming.picture.stamp - 1_000_000_000) as f64 / 1e6);
            }
            while packets * 10 + 18 + held_up(packets * 10 + 18) <= ms {
                let bytes: Vec<u8> = (packets * 480..packets * 480 + 480)
                    .flat_map(|at| [sample(at), sample(at)].map(f32::to_le_bytes))
                    .flatten()
                    .collect();
                sound.piece(1, 48_000, stamp(packets * 10_000), &bytes, now);
                packets += 1;
            }
            // The card takes 512 at a time.
            while played + 512 <= ms * 48 {
                for at in played + 512..played + 1024 {
                    let (left, _) = (deck.next().unwrap(), deck.next());
                    if left >= 0.25 {
                        let taken = (f64::from(left - 0.25) * 96_000.0).round() as u64;
                        heard.push(((at + 48_000 - taken) % 48_000) as f64 / 48.0);
                    }
                }
                played += 512;
            }
            if ms % 1000 == 999 {
                found.push((middle(&mut shown), middle(&mut heard)));
            }
        }
        found
    }

    /// The owner's rule: sound and picture always in step. Measured from what is handed on and
    /// what is played, not from what the code thinks of itself.
    #[test]
    fn the_sound_is_heard_as_its_picture_is_handed_on_over_a_good_link_and_a_bad_one() {
        let good = beside_each_other(60, |_| 0);
        // Everything that should come within these 60 ms, three times in the first minute, comes
        // after them; then nothing is late again.
        let bad = beside_each_other(400, |due| match (due / 20_000, due % 20_000) {
            (1..=3, since @ 0..60) => 60 - since,
            _ => 0,
        });
        for (what, found) in [("good", &good), ("bad", &bad)] {
            let said: Vec<_> = found.iter().map(|(shown, heard)| (shown.round(), heard.round())).collect();
            // From the third second, when how the sound comes is known. No second may be further off
            // than 45 ms, which is about where sound behind its picture begins to be seen; and that
            // only for a moment: the middle second of any ten is within 15.
            for (at, ten) in found[3..].windows(10).enumerate() {
                let mut off: Vec<f64> = ten.iter().map(|(shown, heard)| (heard - shown).abs()).collect();
                off.sort_by(f64::total_cmp);
                assert!(off[9] < 45.0 && off[5] < 15.0, "{what}, from second {}: {off:?} in {said:?}", at + 3);
            }
            // Nobody waits longer than the link asks for: at the end as on a good one.
            let (shown, heard) = found.last().unwrap();
            assert!((heard - shown).abs() < 6.0 && *shown < 50.0, "{what}: {said:?}");
        }
        let most = bad[3..].iter().fold(0.0, |most: f64, (shown, _)| most.max(*shown));
        assert!((70.0..=115.0).contains(&most), "held for the late ones: {bad:?}");
    }

    #[test]
    fn no_picture_is_held_while_its_sound_is_not_heard() {
        let (mut live, _deck) = crate::audio::live::Live::without_a_card(48_000);
        let (sound, began) = (DeviceSound::default(), Instant::now() + Duration::from_secs(10));
        let held = |ms: std::ops::Range<u64>, comes: bool| {
            let mut held = 0;
            for n in ms.start / 10..ms.end / 10 {
                let (stamp, now) = (1_000_000_000 + n * 10_000_000, began + Duration::from_millis(n * 10));
                if comes {
                    sound.piece(1, 48_000, stamp, &0.5_f32.to_le_bytes().repeat(960), now);
                }
                held += u32::from(sound.picture(1, stamp, now).1.is_some());
            }
            held
        };
        assert_eq!(held(0..3000, true), 0, "off");
        sound.sync(&mut live, true);
        assert!(held(3000..6000, true) > 150, "heard");
        // It sends no more sound: a second later none is held. Nor once it is cleared.
        held(6000..7010, false);
        assert_eq!(held(7010..9000, false), 0, "none comes");
        assert!(held(9000..12_000, true) > 150);
        sound.sync(&mut live, false);
        assert_eq!(held(12_000..14_000, true), 0, "cleared");
    }

    /// A device's sound may be here before the app knows it is connected, as its pictures may.
    #[test]
    fn a_devices_sound_waits_until_the_app_has_let_it_in() {
        let (shared, door) = (Arc::new(Shared::default()), Arc::new(Door::default()));
        let (theirs, at_door) = (Arc::clone(&shared), Arc::clone(&door));
        let reader = std::thread::spawn(move || read_pictures(&sound(3)[..], &theirs, &at_door, &quiet_waker()));
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(shared.sound.take_peaks(), [0.0; 2], "not before");
        door.open(3);
        reader.join().unwrap();
        assert_eq!(shared.sound.take_peaks(), [0.5; 2]);
    }

    /// Pictures that come as planes are kept as the screens' planes and as a tile's small
    /// picture; for a box, whole, also when the screen stands still as the box comes up.
    #[test]
    fn planes_are_small_for_a_tile_and_whole_for_a_box() {
        let (shared, door) = (Arc::new(Shared::default()), Door::default());
        door.open(1);
        let bytes = planes_message(1, (640, 360), 63);
        read_pictures(&bytes[..], &shared, &door, &quiet_waker());
        let (_, small) = shared.newest().unwrap();
        assert_eq!((small.width(), small.height()), (320, 180));
        assert_eq!(shared.size(), Some((640, 360)));
        assert!(shared.frames().is_some());
        let whole = shared.whole().unwrap();
        assert_eq!((whole.width(), whole.height()), (640, 360));
        shared.whole.store(true, Ordering::Release);
        read_pictures(&bytes[..], &shared, &door, &quiet_waker());
        assert_eq!(shared.newest().unwrap().1.width(), 640);
        // Red it is, both ways.
        let luma = vec![63_u8; 64 * 32];
        let pairs = [102_u8, 240].repeat(32 * 16);
        let chroma = sp_video::Chroma::Interleaved(&pairs);
        let planes = sp_video::Planes { width: 64, height: 32, luma: &luma, chroma, colours: COLOURS, room: None };
        for picture in [small_of(&planes), whole_of(&planes)] {
            let picture = picture.unwrap();
            let [red, green, blue, alpha] = picture.pixels()[..4] else { panic!("a pixel") };
            assert!(red > 245 && green < 10 && blue < 10 && alpha == 255, "{red} {green} {blue}");
        }
    }

    /// A box on the screens is handed the planes, for the graphics to turn into colours, and only
    /// the small picture is made here; also of a screen standing still as the box comes up. Gone
    /// from the screens, or its device gone, none is handed over.
    #[test]
    fn a_box_on_the_screens_is_handed_the_planes_and_no_whole_picture_is_made() {
        let _turn = crate::capture_frames::AIRPLAY_TEST.lock().unwrap_or_else(PoisonError::into_inner);
        let lent = || {
            let frame = crate::capture_frames::newest(sp_model::AIRPLAY_SOURCE)?;
            let crate::capture_frames::FramePixels::Nv12(nv12) = &frame.pixels else { panic!("not its planes") };
            let planes = nv12.planes();
            Some((planes.width, planes.height, planes.luma[0], planes.colours == COLOURS))
        };
        let (shared, door) = (Arc::new(Shared::default()), Door::default());
        door.open(1);
        read_pictures(&planes_message(1, (640, 360), 63)[..], &shared, &door, &quiet_waker());
        assert_eq!(lent(), None, "only a tile shows it");
        shared.boxes_show(true);
        assert_eq!(lent(), Some((640, 360, 63, true)), "the still screen's picture");
        read_pictures(&planes_message(1, (640, 360), 90)[..], &shared, &door, &quiet_waker());
        assert_eq!(lent(), Some((640, 360, 90, true)));
        assert_eq!(shared.newest().unwrap().1.width(), 320, "none is turned into colours whole");
        shared.boxes_show(false);
        assert_eq!(lent(), None);
        // A picture of the device before, late.
        shared.boxes_show(true);
        crate::capture_frames::forget(sp_model::AIRPLAY_SOURCE);
        let (luma, pairs) = (vec![63_u8; 64 * 32], [102_u8, 240].repeat(32 * 16));
        let chroma = sp_video::Chroma::Interleaved(&pairs);
        let planes = sp_video::Planes { width: 64, height: 32, luma: &luma, chroma, colours: COLOURS, room: None };
        let turn = shared.turn();
        shared.next_turn();
        shared.take_planes(turn, &planes, &quiet_waker());
        assert_eq!(lent(), None, "the device before");
        shared.take_planes(turn + 1, &planes, &quiet_waker());
        assert_eq!(lent(), Some((64, 32, 63, true)));
        shared.boxes_show(false);
    }

    /// The screens' thread is woken for each picture they show, and for none only a tile has: it
    /// would find it by itself only after its wait, 8 ms after every drawing.
    #[test]
    fn a_picture_on_the_screens_wakes_their_thread() {
        let (here, woken) = (std::thread::current().id(), Arc::new(AtomicU64::new(0)));
        let count = Arc::clone(&woken);
        // (Another test's picture may come meanwhile, on a thread of its own.)
        sp_render::on_taken_picture(move || {
            if std::thread::current().id() == here {
                count.fetch_add(1, Ordering::AcqRel);
            }
        });
        let shared = Shared::default();
        let (luma, pairs) = (vec![63_u8; 64 * 32], [102_u8, 240].repeat(32 * 16));
        let chroma = sp_video::Chroma::Interleaved(&pairs);
        let planes = sp_video::Planes { width: 64, height: 32, luma: &luma, chroma, colours: COLOURS, room: None };
        let three = || {
            for _ in 0..3 {
                std::thread::sleep(WAKE_LEAST);
                shared.take_planes(0, &planes, &quiet_waker());
            }
        };
        three();
        assert_eq!(woken.load(Ordering::Acquire), 0, "on no screen");
        shared.on_screens.store(true, Ordering::Release);
        three();
        assert_eq!(woken.load(Ordering::Acquire), 3);
        // Nor for a picture of a device that has gone.
        shared.next_turn();
        three();
        assert_eq!(woken.load(Ordering::Acquire), 3);
    }

    /// Pictures that come in a bunch wake the screens' thread once, and another device's first at once.
    #[test]
    fn the_screens_are_not_woken_twice_within_four_milliseconds() {
        let (mut screen, start) = (Screen::default(), Instant::now());
        let at = |ms: u64| start + Duration::from_millis(ms);
        let woken = [0, 1, 3, 4, 7, 8, 25].map(|ms| screen.wakes(at(ms)));
        assert_eq!(woken, [true, false, false, true, false, true, true]);
        assert!(Screen::default().wakes(at(25)));
    }

    /// A box, on the audience's or a stage screen, is handed the planes, or whole pictures where
    /// slides are painted on the processor; the tile on the media layer only wakes the screens.
    #[test]
    fn the_pictures_go_only_where_they_are_shown() {
        let roads = |on_screens, boxes, whole| Roads { on_screens, boxes, whole };
        for (shown, want) in [
            ((false, false, false, false), roads(false, false, false)),
            ((true, false, false, false), roads(true, true, false)),
            ((true, false, false, true), roads(true, false, true)),
            ((false, true, false, false), roads(true, false, false)),
            ((false, true, false, true), roads(true, false, false)),
            ((true, true, false, false), roads(true, true, false)),
            ((false, false, true, false), roads(false, false, true)),
            ((true, false, true, false), roads(true, true, true)),
        ] {
            let (boxed, layer, editing, on_planes) = shown;
            assert_eq!(Roads::of(boxed, layer, editing, on_planes), want, "{shown:?}");
        }
    }

    /// Whichever way a device goes, nothing of its screen is kept for a box that comes up later;
    /// and one that was never let in takes nothing from the one showing.
    #[test]
    fn a_device_that_has_gone_leaves_no_picture_for_a_later_box() {
        let _turn = crate::capture_frames::AIRPLAY_TEST.lock().unwrap_or_else(PoisonError::into_inner);
        let kept = || crate::capture_frames::newest(sp_model::AIRPLAY_SOURCE).is_some();
        let (luma, pairs) = (vec![63_u8; 64 * 32], [102_u8, 240].repeat(32 * 16));
        let chroma = sp_video::Chroma::Interleaved(&pairs);
        let planes = sp_video::Planes { width: 64, height: 32, luma: &luma, chroma, colours: COLOURS, room: None };
        let mut mirror = Mirror::for_test();
        mirror.shared.boxes_show(true);
        for stopped in [false, true] {
            mirror.let_in(1, "A phone".to_owned());
            let turn = mirror.shared.turn();
            mirror.shared.take_planes(turn, &planes, &quiet_waker());
            assert!(kept(), "on the box");
            assert!(!mirror.left(2) && kept(), "another, turned away");
            if stopped {
                mirror.stop();
            } else {
                assert!(mirror.left(1));
            }
            assert!(!kept() && mirror.connected().is_none(), "stopped: {stopped}");
            mirror.shared.take_planes(turn, &planes, &quiet_waker());
            assert!(!kept(), "a late one of it");
        }
        mirror.shared.boxes_show(false);
    }

    /// A device that goes, and another let in, while a picture of the first is on its way: it is not
    /// taken as the second's.
    #[test]
    fn a_picture_on_its_way_is_not_taken_as_the_next_devices() {
        let shared = Arc::new(Shared::default());
        let picture = |kind, len| {
            let header = Header::read(&message(b"SPM2", kind, (64, 32), len as u32)).expect("a header");
            (header, vec![63_u8; len])
        };
        for (kind, len) in [(1, 64 * 32 * 4), (2, sp_video::Planes::bytes(64, 32))] {
            let turn = shared.turn();
            let mut taker = Taker::default();
            let (header, mut bytes) = picture(kind, len);
            assert!(taker.take(turn, header, None, &mut bytes, &shared, &quiet_waker()));
            assert!(shared.has_picture(), "its own, kind {kind}");
            shared.next_turn();
            let (header, mut bytes) = picture(kind, len);
            assert!(taker.take(turn, header, None, &mut bytes, &shared, &quiet_waker()));
            assert!(!shared.has_picture() && shared.frames().is_none(), "the next one's, kind {kind}");
        }
        // One that waited for its sound: its device has gone meanwhile.
        let (door, held) = (Door::default(), Held::default());
        for open in [true, false] {
            if open {
                door.open(1);
            } else {
                door.over(1);
            }
            shared.next_turn();
            let (header, bytes) = picture(2, sp_video::Planes::bytes(64, 32));
            let mut coming = Coming { picture: header, bytes, at: None, until: Instant::now() };
            assert!(held.take(&mut coming, &shared, &door, &quiet_waker()));
            assert_eq!(shared.has_picture(), open);
        }
    }

    /// A Room box is found under its room's name, and two rooms of one name are not one.
    #[test]
    fn a_room_goes_by_its_name_with_two_letters_of_its_own() {
        let mut mirror = Mirror::for_test();
        mirror.saved.device_id = "02:AA:BB:CC:DD:4F".to_owned();
        mirror.room = Some("Youth Hall".to_owned());
        assert_eq!(mirror.name(), "Youth Hall 4F");
        let other = room_name("Youth Hall", "02:AA:BB:CC:DD:E1");
        assert_ne!(mirror.name(), other);
        // A long name, in letters of two bytes too, keeps them as it is announced.
        for long in ["N".repeat(200), "\u{439}".repeat(60)] {
            let name = room_name(&long, "02:AA:BB:CC:DD:E1");
            assert!(name.len() <= ANNOUNCED_MOST && name.len() > ANNOUNCED_MOST - 3 && name.ends_with(" E1"), "{name}");
        }
        mirror.saved.name = "Written by hand".to_owned();
        assert_eq!(mirror.name(), "Written by hand");
    }

    #[test]
    fn a_line_too_long_is_skipped_and_the_next_is_read() {
        let mut text = vec![b'x'; LINE_MOST as usize * 2 + 17];
        text.extend_from_slice(b"\n{\"event\":\"log\",\"text\":\"after\"}\nlast");
        let mut reader = BufReader::new(&text[..]);
        assert_eq!(read_line(&mut reader).as_deref(), Some(""));
        assert_eq!(read_line(&mut reader).as_deref(), Some(r#"{"event":"log","text":"after"}"#));
        assert_eq!(read_line(&mut reader).as_deref(), Some("last"));
        assert_eq!(read_line(&mut reader), None);
    }

    #[test]
    fn it_is_off_and_asks_until_someone_says_otherwise() {
        let saved = Saved::default();
        assert!(!saved.is_on() && saved.ask && saved.name.is_empty() && saved.device_id.is_empty());
        let read: Saved =
            serde_json::from_str(r#"{"on":true,"ask":false,"name":"Hall","device_id":"02:AA:BB:CC:DD:EE"}"#).unwrap();
        assert!(read.is_on() && !read.ask);
        assert_eq!(serde_json::from_str::<Saved>(&serde_json::to_string(&read).unwrap()).unwrap(), read);
    }

    #[test]
    fn the_device_id_is_made_up_and_marked_as_nobodys() {
        let (one, two) = (new_device_id(), new_device_id());
        assert!(is_device_id(&one) && is_device_id(&two));
        assert_ne!(one, two);
        let first = u8::from_str_radix(&one[..2], 16).unwrap();
        assert_eq!(first & 0x03, 0x02, "locally administered, for one device");
        for bad in [
            "",
            "02:AA:BB:CC:DD",
            "02:AA:BB:CC:DD:EE:FF",
            "02-AA-BB-CC-DD-EE",
            "0G:AA:BB:CC:DD:EE",
            "2:AA:BB:CC:DD:EEE",
        ] {
            assert!(!is_device_id(bad), "{bad}");
        }
    }

    #[test]
    fn the_helper_is_never_told_to_announce_in_a_quiet_run_and_gets_no_name_on_its_command_line() {
        let ffmpeg = Path::new("/somewhere/ffmpeg");
        let words = |quiet, port| -> Vec<String> {
            helper_arguments(ffmpeg, quiet, port).iter().map(|word| word.to_string_lossy().into_owned()).collect()
        };
        assert_eq!(words(false, None), ["--ffmpeg", "/somewhere/ffmpeg", "--announce"]);
        assert_eq!(words(false, Some(7300)), ["--ffmpeg", "/somewhere/ffmpeg", "--announce"]);
        assert_eq!(words(true, None), ["--ffmpeg", "/somewhere/ffmpeg", "--port", "0"]);
        assert_eq!(words(true, Some(7300)), ["--ffmpeg", "/somewhere/ffmpeg", "--port", "7300"]);
        // The name, whatever is in it, travels as JSON text on the standard input.
        let line = hello_line("Hall \"A\"\n--announce", "02:AA:BB:CC:DD:EE", true, Form::Planes);
        assert_eq!(line.matches('\n').count(), 1, "one line");
        let read: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(read["hello"]["name"], "Hall \"A\"\n--announce");
        assert_eq!(read["hello"]["device_id"], "02:AA:BB:CC:DD:EE");
        assert_eq!(read["hello"]["ask"], true);
        assert_eq!(read["hello"]["pictures"], "nv12");
    }

    #[test]
    fn a_helper_that_keeps_failing_is_tried_less_and_less_often() {
        let waits: Vec<u64> = (0..9).map(|failures| retry_after(failures).as_secs()).collect();
        assert_eq!(waits, [2, 2, 4, 8, 16, 32, 60, 60, 60]);
    }

    #[test]
    fn a_box_that_is_hidden_wants_no_pictures() {
        let shown = sp_model::Object::mirror();
        let mut hidden = sp_model::Object::mirror();
        hidden.hidden = true;
        assert!(wanted_in(&[sp_model::Object::ndi(String::new()), shown]));
        assert!(!wanted_in(&[hidden, sp_model::Object::ndi("A (B)".to_owned())]));
        assert!(!wanted_in(&[]));
    }

    #[test]
    fn the_inspectors_line_says_what_is_so() {
        let mut view = View { name_now: "SoftPresenter \u{2014} Hall".to_owned(), ..View::default() };
        assert!(line(&view).contains("switched off"));
        view.on = true;
        assert!(line(&view).contains("choose SoftPresenter \u{2014} Hall"));
        view.connected = Some("Anna's iPhone".to_owned());
        assert!(line(&view).starts_with("\u{201C}Anna's iPhone\u{201D} is showing its screen."));
    }

    /// The owner, 26 November: "we should just call it airplay". Its name in every language is
    /// AirPlay, never translated; the line saying it is unofficial keeps the owner's words.
    #[test]
    fn the_feature_is_called_airplay_in_every_language() {
        use crate::i18n::Language;
        let wrapped = crate::i18n::wrapped_keys();
        let english = |key: &str| wrapped.get(key).cloned().unwrap_or_else(|| panic!("no code asks for `{key}`"));
        let named: &[(&'static str, &str)] = &[
            ("settings.pane.mirror", "AirPlay"),
            ("mirror.caption", "AIRPLAY"),
            ("editor.add.key.mirror", "AirPlay"),
            ("editor.add.mirror", "AirPlay"),
            ("editor.mirror.name", "AirPlay"),
            ("editor.mirror.numbered", "AirPlay {n}"),
            ("inspector.tab.mirror", "AirPlay"),
            ("inspector.kind.mirror", "AirPlay"),
            ("mirror.box.off", "AirPlay is switched off. Switch it on in Settings \u{203a} AirPlay."),
            ("mirror.problem.start", "AirPlay could not start: {why}."),
            ("mirror.problem.no_ffmpeg", "AirPlay needs FFmpeg, and FFmpeg isn\u{2019}t on this computer."),
            (
                "mirror.problem.no_program",
                "SoftPresenter is missing the part that receives AirPlay. Install SoftPresenter again to get it back.",
            ),
            ("mirror.problem.not_on_windows", "SoftPresenter can\u{2019}t receive AirPlay on Windows yet."),
            (
                "mirror.problem.stopped",
                "AirPlay stopped by itself and is starting again. A device that was showing its screen has to connect again.",
            ),
        ];
        for (key, words) in named {
            assert_eq!(english(key), *words, "`{key}`");
        }
        assert!(english("mirror.how").contains("in an AirPlay box on the slide"));
        assert_eq!(
            english("mirror.unofficial"),
            "Unofficial: works with Screen Mirroring (AirPlay) from an iPhone, iPad or Mac, but isn\u{2019}t made or supported by Apple, and an Apple update may stop it working."
        );
        // Every language still has its words for each, and they say AirPlay too.
        let keys = named.iter().map(|(key, _)| *key).chain(["mirror.how", "mirror.unofficial"]);
        for key in keys {
            for language in [Language::Spanish, Language::Russian, Language::Ukrainian, Language::German] {
                // `tg`, not `t`: it remembers nothing, so the stand-in English never reaches
                // the table that puts replies back into English for the other tests.
                let said = crate::i18n::with_language(language, || crate::i18n::tg(key, "\u{0}"));
                assert_ne!(said, "\u{0}", "{language:?} has no words for `{key}`");
                assert!(said.to_lowercase().contains("airplay"), "{language:?} `{key}`: {said}");
            }
        }
        // Nothing the program wraps calls it by its old names any more.
        for (key, words) in &wrapped {
            for old in
                ["Phone Screens", "PHONE SCREENS", "Phone or iPad Screen", "phone screens", "a phone\u{2019}s screen"]
            {
                assert!(!words.contains(old), "`{key}` still says {old:?}: {words}");
            }
        }
    }

    /// What another computer with the library saved of AirPlay since the app started is kept beside the
    /// file before the first save here goes over it.
    #[test]
    fn the_first_save_keeps_what_another_computer_changed_since_the_start() {
        let dir = crate::whole_file::tests::TestDir::new("mirror-elsewhere");
        let file = dir.0.join("mirror.json");
        let saved = |name: &str| serde_json::to_vec(&Saved { name: name.to_owned(), ..Saved::default() }).unwrap();
        std::fs::write(&file, saved("Church")).unwrap();
        let mut mirror = Mirror::at(file.clone(), true);
        assert_eq!((mirror.name().as_str(), mirror.unread.is_none()), ("Church", true));
        std::fs::write(&file, saved("The other computer's")).unwrap();
        mirror.saved.name = "Ours".to_owned();
        mirror.save();
        mirror.saver().unwrap().wait();
        let now: Saved = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(now.name, "Ours");
        let kept: Vec<_> = std::fs::read_dir(&dir.0)
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().contains(crate::whole_file::CHANGED_ELSEWHERE))
            .map(|entry| std::fs::read(entry.path()).unwrap())
            .collect();
        assert_eq!(kept, [saved("The other computer's")]);
    }

    /// Settings that can't be read are kept aside and told, and count as switched off by somebody, at the
    /// next start too, when that file is no longer there.
    #[test]
    fn settings_that_cant_be_read_are_kept_and_stay_switched_off() {
        let dir = crate::whole_file::tests::TestDir::new("mirror-unread");
        let file = dir.0.join("mirror.json");
        std::fs::write(&file, "{\"on\":tr").unwrap();
        for unread in [true, false] {
            let mirror = Mirror::at(file.clone(), true);
            assert_eq!((mirror.unread.is_some(), mirror.saved.switch), (unread, Switch::SwitchedOff));
            mirror.saver().unwrap().wait();
        }
        let kept = std::fs::read(dir.0.join("mirror (could not be read).json")).unwrap();
        assert_eq!(kept, b"{\"on\":tr");
    }

    /// Settings that can't be had for a moment are off for this run only: the file stays as it is, with
    /// its name and its switch.
    #[cfg(unix)]
    #[test]
    fn settings_that_cant_be_had_for_a_moment_are_not_switched_off_for_good() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::whole_file::tests::TestDir::new("mirror-not-had");
        let file = dir.0.join("mirror.json");
        let saved = serde_json::to_vec(&Saved { name: "Hall".to_owned(), ..Saved::default() }).unwrap();
        std::fs::write(&file, &saved).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
        // The system's administrator reads every file: nothing to check then.
        let shut = std::fs::read(&file).is_err();
        let mirror = shut.then(|| Mirror::at(file.clone(), true));
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        let Some(mirror) = mirror else { return };
        assert_eq!(mirror.saved.switch, Switch::SwitchedOff);
        mirror.save();
        mirror.saver().unwrap().wait();
        assert_eq!(std::fs::read(&file).unwrap(), saved);
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1, "nothing beside it");
    }

    /// `sp mirror` calls it AirPlay too.
    #[test]
    fn sp_mirror_says_airplay() {
        let mirror = Mirror {
            saved: Saved::default(),
            saver: None,
            unread: None,
            quiet: true,
            shared: Arc::default(),
            room: None,
            tile: false,
            helper: None,
            live: crate::audio::live::Live::default(),
            failures: 0,
            retry_at: None,
            asking: Vec::new(),
            at_once: false,
            connected: None,
            listening: None,
            size: None,
            sound: None,
            problem: None,
            told: None,
            drawn: (0, None),
            started: false,
            found: false,
        };
        assert_eq!(mirror.status().text, "AirPlay is switched off.");
    }
}
