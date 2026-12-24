//! Audio: playlists of tracks to play, such as walk-in music, and the player that plays them
//! (crossfading from one to the next if asked, round and round with Loop). The playlists are
//! kept in `audio.json`; the files stay where they are.

mod deck;
pub(crate) mod live;
mod resample;
mod ring;
mod stream;

pub use stream::sounds;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sp_model::Uuid;

use crate::applog;
use crate::i18n::{t, tf, tg, tgf};

/// The file endings of audio the player can play, as the file chooser lists them: those the app
/// decodes itself, and those FFmpeg decodes (Opus, WMA, CAF, AC-3, MP2, audiobooks), with the
/// videos whose sound can be played. `.m4p` (bought or kept from Apple's shops) is taken too,
/// so that one that is locked says so.
pub const AUDIO_ENDINGS: [&str; 19] = [
    "mp3", "wav", "m4a", "aac", "flac", "ogg", "oga", "opus", "aif", "aiff", "aifc", "caf", "wma", "ac3", "mp2", "m4b",
    "m4p", "mp4", "mov",
];

/// True for a file whose name says it is a sound.
pub fn is_audio(path: &std::path::Path) -> bool {
    path.extension().is_some_and(|ext| AUDIO_ENDINGS.iter().any(|ending| ext.eq_ignore_ascii_case(ending)))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Track {
    pub id: Uuid,
    pub name: String,
    pub path: PathBuf,
}

impl Track {
    pub fn of(path: PathBuf) -> Track {
        let name = path.file_stem().map_or_else(
            || tg("tools.audio.track_name", "Track").to_owned(),
            |stem| stem.to_string_lossy().into_owned(),
        );
        Track { id: Uuid::new_v4(), name, path }
    }
}

/// A named list of tracks, such as "Walk-in" or "Offering".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Playlist {
    pub id: Uuid,
    pub name: String,
    pub tracks: Vec<Track>,
}

impl Playlist {
    pub fn new(name: String) -> Playlist {
        Playlist { id: Uuid::new_v4(), name, tracks: Vec::new() }
    }
}

/// Every audio playlist, the one shown, and how tracks follow one another.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Library {
    pub playlists: Vec<Playlist>,
    #[serde(default)]
    pub current: usize,
    /// When a track ends, a random other track of its playlist plays next.
    #[serde(default)]
    pub shuffle: bool,
    /// When a track ends, the next one plays.
    #[serde(default)]
    pub through: bool,
    /// After the last track, the first plays again (with shuffle, a fresh order); without
    /// Play through, the track playing plays again. A file from before it had this takes it from
    /// Play through, which went back to the first track after the last then.
    #[serde(default, rename = "loop")]
    pub looping: bool,
    /// Seconds the next track fades in over the end of the one before; 0 for none.
    #[serde(default)]
    pub crossfade: f32,
    /// The track playing, when it has been taken out of its playlist: it plays on to its end.
    /// Not kept between runs.
    #[serde(skip)]
    pub leaving: Option<Leaving>,
    /// The tracks played this time round, for shuffle. Not kept between runs.
    #[serde(skip)]
    pub round: Round,
}

/// The tracks of one playlist played since its shuffled order began, so that each plays once
/// before any plays again.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Round {
    pub playlist: Option<Uuid>,
    pub played: Vec<Uuid>,
}

/// A track taken out of its playlist (or with its playlist) while it played. It plays on to its
/// end; then the playlist goes on as it now stands, from the place it had.
#[derive(Clone, Debug, PartialEq)]
pub struct Leaving {
    pub track: Track,
    /// The playlist it was in, and its place there, kept up as tracks above it are taken out.
    pub playlist: Uuid,
    pub at: usize,
    /// The track that came after it (none after the last), which comes next wherever it has
    /// moved to; while it is in the playlist, its place stands for the leaving track's.
    pub next: Option<Uuid>,
}

impl Default for Library {
    fn default() -> Library {
        Library {
            playlists: vec![Playlist::new(first_name())],
            current: 0,
            shuffle: false,
            through: false,
            looping: false,
            crossfade: 0.0,
            leaving: None,
            round: Round::default(),
        }
    }
}

impl Library {
    /// Reads the file's words. A file from before playlists is a plain list of tracks. The
    /// error, for the log, says why it isn't an audio list.
    pub fn from_json(text: &str) -> Result<Library, String> {
        if let Ok(tracks) = serde_json::from_str::<Vec<Track>>(text) {
            return Ok(Library {
                playlists: vec![Playlist { tracks, ..Playlist::new(first_name()) }],
                ..Library::default()
            });
        }
        let value: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let has_loop = value.get("loop").is_some();
        let mut library: Library = serde_json::from_value(value).map_err(|e| e.to_string())?;
        if !has_loop {
            library.looping = library.through;
        }
        if library.playlists.is_empty() {
            library.playlists.push(Playlist::new(first_name()));
        }
        library.current = library.current.min(library.playlists.len() - 1);
        Ok(library)
    }

    /// The playlist shown. There is always one.
    pub fn shown(&self) -> &Playlist {
        &self.playlists[self.current.min(self.playlists.len() - 1)]
    }

    pub fn shown_mut(&mut self) -> &mut Playlist {
        let at = self.current.min(self.playlists.len() - 1);
        &mut self.playlists[at]
    }

    /// A track in any playlist, or the one playing that has been taken out of its playlist.
    pub fn track(&self, id: Uuid) -> Option<&Track> {
        self.playlists
            .iter()
            .flat_map(|playlist| playlist.tracks.iter())
            .chain(self.leaving.as_ref().map(|leaving| &leaving.track))
            .find(|track| track.id == id)
    }

    /// The playlist a track is in and its place there. For the one playing that has been taken
    /// out, the playlist it was in and the place it had, where the track after it now is.
    pub fn place_of(&self, id: Uuid) -> Option<(&Playlist, usize)> {
        let listed = self
            .playlists
            .iter()
            .find_map(|playlist| playlist.tracks.iter().position(|track| track.id == id).map(|at| (playlist, at)));
        listed.or_else(|| {
            let leaving = self.leaving.as_ref().filter(|leaving| leaving.track.id == id)?;
            let playlist = self.playlists.iter().find(|playlist| playlist.id == leaving.playlist)?;
            let next = leaving.next.and_then(|next| playlist.tracks.iter().position(|track| track.id == next));
            Some((playlist, next.unwrap_or(leaving.at)))
        })
    }

    /// The track to play when `id` has played to its end by itself, leaving out those in
    /// `failed` (they could not be played just now). With Play through, the next in its
    /// playlist ([`following`](Self::following)), and after the last the first again only with
    /// Loop; without Play through, the same track again with Loop, else nothing. `pick` chooses
    /// a number below the one given, for shuffle.
    pub fn after_end(&self, id: Uuid, pick: impl FnOnce(usize) -> usize, failed: &[Uuid]) -> Option<&Track> {
        match (self.through, self.looping) {
            (true, wrap) => self.following(id, pick, wrap, failed),
            // The track goes round only while it is in a playlist: one taken out ends there.
            (false, true) => self
                .playlists
                .iter()
                .flat_map(|playlist| playlist.tracks.iter())
                .find(|track| track.id == id && !failed.contains(&track.id)),
            (false, false) => None,
        }
    }

    /// The track the Next key goes to from `id`: the next, round to the first after the last,
    /// whatever Loop says (with shuffle, the next of this time round's order).
    pub fn next_by_hand(&self, id: Uuid, pick: impl FnOnce(usize) -> usize) -> Option<&Track> {
        self.following(id, pick, true, &[])
    }

    /// The track before `id` in its playlist, round to the last from the first, shuffled or not.
    pub fn before(&self, id: Uuid) -> Option<&Track> {
        let (playlist, at) = self.place_of(id)?;
        let count = playlist.tracks.len();
        playlist.tracks.get((at + count).checked_sub(1)? % count.max(1))
    }

    /// The track after `id` in its playlist, leaving out `failed`: the next, or with shuffle one
    /// not yet played this time round. After the last (with shuffle, once every track has
    /// played), round to the first again (a fresh order, never the track that just played
    /// unless it is the only one left) only when `wrap` says so. After the one playing that has
    /// been taken out, the playlist goes on as it now stands: from the track now at its place.
    fn following(&self, id: Uuid, pick: impl FnOnce(usize) -> usize, wrap: bool, failed: &[Uuid]) -> Option<&Track> {
        let listed = self.playlists.iter().any(|playlist| playlist.tracks.iter().any(|track| track.id == id));
        let (playlist, at) = self.place_of(id)?;
        let tracks = &playlist.tracks;
        if self.shuffle {
            let round: &[Uuid] = if self.round.playlist == Some(playlist.id) { &self.round.played } else { &[] };
            let open = |track: &&Track| track.id != id && !failed.contains(&track.id);
            let fresh: Vec<&Track> = tracks.iter().filter(open).filter(|track| !round.contains(&track.id)).collect();
            if !fresh.is_empty() {
                return Some(fresh[pick(fresh.len()).min(fresh.len() - 1)]);
            }
            if !wrap {
                return None;
            }
            let again: Vec<&Track> = tracks.iter().filter(open).collect();
            if !again.is_empty() {
                return Some(again[pick(again.len()).min(again.len() - 1)]);
            }
            return tracks.iter().find(|track| track.id == id && !failed.contains(&track.id));
        }
        // In order: from the next place (from its own, for one taken out), round past the end
        // only with `wrap`; the track itself comes last, once all the others have failed.
        let from = if listed { at + 1 } else { at };
        let count = tracks.len();
        for step in 0..count {
            let place = from + step;
            if place >= count && !wrap {
                return None;
            }
            let track = &tracks[place % count];
            if !failed.contains(&track.id) {
                return Some(track);
            }
        }
        None
    }

    /// Says that a track has begun to play, for shuffle's order: `fresh` when nothing played
    /// just before, which begins a new order. A track that has played this time round (a new
    /// time round, or one chosen again) begins a new one too.
    pub fn started(&mut self, id: Uuid, fresh: bool) {
        let Some(playlist) = self.place_of(id).map(|(playlist, _)| playlist.id) else { return };
        if fresh || self.round.playlist != Some(playlist) || self.round.played.contains(&id) {
            self.round = Round { playlist: Some(playlist), played: Vec::new() };
        }
        self.round.played.push(id);
    }

    /// Takes a track out of the playlist shown. The one playing (`playing`) plays on to its end,
    /// and the playlist then goes on from its place (see [`after`](Self::after)).
    pub fn remove_track(&mut self, id: Uuid, playing: Option<Uuid>) {
        let shown = self.shown_mut();
        let Some(at) = shown.tracks.iter().position(|track| track.id == id) else { return };
        let track = shown.tracks.remove(at);
        let playlist = shown.id;
        let next = shown.tracks.get(at).map(|track| track.id);
        if playing == Some(id) {
            self.leaving = Some(Leaving { track, playlist, at, next });
        } else if let Some(leaving) = self.leaving.as_mut().filter(|leaving| leaving.playlist == playlist) {
            // A track above the place of the one leaving: that place moves up with the rest.
            if at < leaving.at {
                leaving.at -= 1;
            }
        }
    }

    /// Deletes an audio playlist (by its place), unless it is the last. A track of it that is
    /// playing plays on to its end, and nothing follows it.
    pub fn remove_playlist(&mut self, at: usize, playing: Option<Uuid>) -> bool {
        if self.playlists.len() <= 1 || at >= self.playlists.len() {
            return false;
        }
        let gone = self.playlists.remove(at);
        if let Some(place) = gone.tracks.iter().position(|track| Some(track.id) == playing) {
            self.leaving =
                Some(Leaving { track: gone.tracks[place].clone(), playlist: gone.id, at: place, next: None });
        }
        true
    }

    /// Lets go of the track taken out while it played once the player no longer plays it.
    pub fn forget_leaving(&mut self, playing: Option<Uuid>) {
        if self.leaving.as_ref().is_some_and(|leaving| Some(leaving.track.id) != playing) {
            self.leaving = None;
        }
    }

    /// A name no audio playlist has: "New Audio Playlist", "New Audio Playlist 2", and so on
    /// ("Playlist" alone is the running order).
    pub fn new_name(&self) -> String {
        let taken = |name: &str| self.playlists.iter().any(|playlist| playlist.name == name);
        std::iter::once(tg("tools.audio.new_name", "New Audio Playlist").to_owned())
            .chain(
                (2..).map(|n| tgf("tools.audio.new_name.numbered", "New Audio Playlist {n}", &[("n", &n.to_string())])),
            )
            .find(|name| !taken(name))
            .unwrap_or_default()
    }
}

/// What the player is doing, for the Audio tab.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Playing {
    pub track: Option<Uuid>,
    pub position: Duration,
    pub length: Option<Duration>,
    pub paused: bool,
}

/// Something that happened to the player since it was last asked.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A track began to be heard: `fresh` when nothing played just before it, `followed` when
    /// it followed another by itself (with Play through or Loop).
    Began { track: Uuid, fresh: bool, followed: bool, said: String },
    /// A track played to its end, and nothing followed it.
    Ended { track: Uuid },
    /// A track could not be played: one asked for (what played goes on), or one lined up to
    /// follow (`lined_up`).
    Failed { track: Uuid, problem: String, lined_up: bool },
    /// What plays has had no sound output to be heard through for a while: in words, for a
    /// notice that stands until [`Event::OutputBack`].
    NoOutput { problem: String },
    /// There is one again, or nothing plays that wants it: the notice with these words goes.
    OutputBack { problem: String },
}

/// A track the player has asked to play.
struct Asked {
    track: Uuid,
    stream: Arc<stream::Shared>,
    /// Asked for by hand (or a seek), not lined up to follow.
    fresh: bool,
    /// When it was asked for.
    at: Instant,
}

/// The sound output, with the deck playing in it.
struct Out {
    /// Kept open for as long as the app runs, once a track has been played (none for a test's
    /// stand-in).
    output: Option<sp_video::sound::Output>,
    /// Since when a test's stand-in has had no output, while it hasn't.
    #[cfg(test)]
    stand_in_gone: tests::Since,
    /// That is so because only keys are on displays.
    #[cfg(test)]
    stand_in_withheld: Arc<std::sync::atomic::AtomicBool>,
    orders: std::sync::mpsc::SyncSender<deck::Order>,
    returned: std::sync::mpsc::Receiver<Arc<stream::Shared>>,
    controls: Arc<deck::Controls>,
    rate: u32,
}

impl Out {
    /// The player's end of a deck made at `rate`, and the deck, for the sound output to play:
    /// paused from its first block, if asked.
    fn with_deck(rate: u32, volume: f32, paused: bool) -> (Out, deck::Deck) {
        let (orders, orders_in) = std::sync::mpsc::sync_channel(32);
        let (returned_out, returned) = std::sync::mpsc::sync_channel(64);
        let controls = Arc::new(deck::Controls::default());
        controls.set_volume(volume);
        controls.set_paused(paused);
        let deck = deck::Deck::new(rate, deck::Keeps::Place, orders_in, returned_out, controls.clone());
        let out = Out {
            output: None,
            #[cfg(test)]
            stand_in_gone: tests::Since::default(),
            #[cfg(test)]
            stand_in_withheld: Arc::default(),
            orders,
            returned,
            controls,
            rate,
        };
        (out, deck)
    }

    /// How long there has been no sound output to be heard through; `None` while there is one.
    fn gone(&self) -> Option<Duration> {
        #[cfg(test)]
        if let Some(since) = *self.stand_in_gone.lock().unwrap() {
            return Some(since.elapsed());
        }
        self.output.as_ref()?.gone()
    }

    /// Whether that is so on purpose: only keys are on a Room box's displays.
    fn withheld(&self) -> bool {
        #[cfg(test)]
        if self.stand_in_withheld.load(std::sync::atomic::Ordering::Relaxed) {
            return true;
        }
        self.output.as_ref().is_some_and(sp_video::sound::Output::withheld)
    }
}

/// How long a reply held for a track waiting for the sound output (`audio play`, `audio next`)
/// waits before it says so: an output that runs is seen running within a few milliseconds.
pub const REPLY_WAITING_AFTER: Duration = Duration::from_millis(500);

/// What plays has had no sound output for this long when a notice says so: a change from one
/// output to another, which takes a moment, is no news.
const SAY_NO_OUTPUT_AFTER: Duration = Duration::from_secs(2);

/// A wait for the sound output to be seen running before it is opened: the computer's own
/// check, or a test's stand-in.
enum Wait {
    Output(sp_video::sound::OutputWait),
    #[cfg(test)]
    StandIn(tests::StandIn),
}

impl Wait {
    /// `None` once the output may be opened, otherwise how soon to look again; and what to put
    /// in the log.
    fn look(&mut self, name: &str) -> (Option<Duration>, Option<String>) {
        match self {
            Wait::Output(wait) => wait.look(name),
            #[cfg(test)]
            Wait::StandIn(stand_in) => stand_in.look(),
        }
    }
}

/// The sound output not opened yet, waiting to be seen running first, with the track asked to
/// play meanwhile. On a Mac whose output can't start (its display asleep, a TV switched off),
/// opening it held the window's thread in `AudioDeviceStart` (3 to 10 s on a Late 2014 Mac
/// mini), and the track played only once the display woke: it is opened once the check videos
/// with sound wait on has seen the output running (`sp_video::sound::OutputWait`), and the track
/// plays then, with the window free meanwhile.
struct Opening {
    wait: Wait,
    /// When the wait began.
    since: Instant,
    /// How soon to look at the wait again.
    again: Duration,
    /// The track to play once the output is open (the last asked for), from where, and when it
    /// was asked for.
    track: Track,
    from: Duration,
    at: Instant,
    /// Paused meanwhile: it is opened paused.
    paused: bool,
    /// The track's length, read from its file meanwhile ([`length_found`]; `None` inside while
    /// it can't be told): a place past its end is refused, or brought back, as for a track that
    /// plays.
    length: Arc<std::sync::OnceLock<Option<Duration>>>,
}

impl Opening {
    /// The track's length, once read from its file.
    fn length(&self) -> Option<Duration> {
        self.length.get().copied().flatten()
    }
}

/// The length of `track`, read from its file on a thread of its own (the window's thread never
/// reads a file): set to `None` if it can't be told.
fn length_found(track: &Track) -> Arc<std::sync::OnceLock<Option<Duration>>> {
    let length = Arc::new(std::sync::OnceLock::new());
    let found = length.clone();
    let path = track.path.clone();
    let reading = std::thread::Builder::new().name("audio length".to_owned()).spawn(move || {
        let _ = found.set(stream::length_of(&path));
    });
    if reading.is_err() {
        let _ = length.set(None);
    }
    length
}

/// Plays the tracks: each decoded ahead on a thread of its own ([`stream`]), and joined, faded
/// and mixed on the sound card's thread ([`deck`]). The sound output is opened the first time
/// a track is played, so a computer that never plays audio never opens it; on a Mac, once it has
/// been seen running ([`Opening`]).
pub struct Player {
    out: Option<Out>,
    /// The sound output waited for before it is opened, and the track to play then.
    opening: Option<Opening>,
    volume: f32,
    /// The track being heard.
    now: Option<Asked>,
    /// A track asked to play in its place (or the same track from another place), until it has
    /// its first frames.
    asked: Option<Asked>,
    /// The track lined up to follow the one heard.
    then: Option<Asked>,
    /// A track lined up and then let go, until the deck hands it back: had it begun already
    /// as the order reached the deck, it is the one heard.
    dropped: Option<Asked>,
    /// Every track handed to the deck, kept until it hands it back, so the sound card's thread
    /// never lets go of one.
    held: Vec<stream::Stream>,
    /// The tracks after the one heard that could not be played, this time round.
    failed: Vec<Uuid>,
    /// The track after which nothing could be played: nothing is lined up after it again.
    gave_up: Option<Uuid>,
    /// The last track asked for that could not be played, and why.
    refused: Option<(Uuid, String)>,
    /// The words of the notice that stands, while there is no sound output.
    no_output: Option<String>,
    /// The minute's figures for the log.
    minute: Minute,
    /// Stands in for the sound output and its check in a test.
    #[cfg(test)]
    stand_in: Option<tests::StandIn>,
}

/// What the log is told each minute something plays.
struct Minute {
    began: Instant,
    underruns: u64,
    blocks: u64,
}

impl Default for Player {
    fn default() -> Player {
        Player {
            out: None,
            opening: None,
            volume: 1.0,
            now: None,
            asked: None,
            then: None,
            dropped: None,
            held: Vec::new(),
            failed: Vec::new(),
            gave_up: None,
            refused: None,
            no_output: None,
            minute: Minute { began: Instant::now(), underruns: 0, blocks: 0 },
            #[cfg(test)]
            stand_in: None,
        }
    }
}

/// The time to line the next track up before the one heard ends, beside the crossfade: long
/// enough for any track to be opened and decoded ahead, FFmpeg's too.
const LEAD: Duration = Duration::from_secs(3);

impl Player {
    /// The sound output, opened the first time it is needed, with the deck in it.
    fn out(&mut self) -> Result<&Out, String> {
        self.open_output(false)?;
        self.out.as_ref().ok_or_else(|| t("tools.audio.no_output.none", "No sound output.").to_owned())
    }

    /// Opens the sound output, with the deck in it (paused from its first block, if asked), if it
    /// isn't open yet.
    fn open_output(&mut self, paused: bool) -> Result<(), String> {
        if self.out.is_some() {
            return Ok(());
        }
        let no_output = |e: String| {
            tf("tools.audio.no_output", "Could not open the computer's sound output: {error}", &[("error", &e)])
        };
        #[cfg(test)]
        if let Some(stand_in) = &self.stand_in {
            self.out = Some(stand_in.open(self.volume, paused).map_err(no_output)?);
            return Ok(());
        }
        let output = sp_video::sound::Output::open().map_err(no_output)?;
        let rate = output.rate();
        let (mut out, deck) = Out::with_deck(rate, self.volume, paused);
        output.mixer().add(deck);
        out.output = Some(output);
        applog::event(
            "audio",
            &format!("sound output opened: stereo at {rate} Hz, decoded ahead and joined to the frame"),
        );
        self.out = Some(out);
        Ok(())
    }

    /// A wait for the sound output to be seen running before it is opened.
    fn begin_wait(&self) -> Wait {
        #[cfg(test)]
        if let Some(stand_in) = &self.stand_in {
            return Wait::StandIn(stand_in.clone());
        }
        Wait::Output(sp_video::sound::OutputWait::begin())
    }

    /// Before the sound output is first opened for `track`: whether it may be opened now, with
    /// the wait to hold until it is (the check keeps the output running meanwhile). If it must
    /// first be seen running, the track is kept to play once it has been ([`Opening`]), on the
    /// wait begun for an earlier track if there was one, and this gives `None`.
    fn may_open(&mut self, track: &Track) -> Option<Wait> {
        let mut opening = self.opening.take().unwrap_or_else(|| Opening {
            wait: self.begin_wait(),
            since: Instant::now(),
            again: Duration::ZERO,
            track: track.clone(),
            from: Duration::ZERO,
            at: Instant::now(),
            paused: false,
            length: Arc::default(),
        });
        let (again, note) = opening.wait.look(&track.name);
        if let Some(note) = note {
            applog::event("audio", &note);
        }
        let Some(again) = again else { return Some(opening.wait) };
        self.opening = Some(Opening {
            again,
            track: track.clone(),
            from: Duration::ZERO,
            at: Instant::now(),
            paused: false,
            length: length_found(track),
            ..opening
        });
        None
    }

    /// The track kept while the sound output was waited for: once the output has been seen
    /// running (or that can't be found out), it is opened and the track played from the place
    /// asked for, paused if it was paused meanwhile, with no crossfade (nothing played before
    /// it). A track that can't be played, or an output that can't be opened, says so as any
    /// track asked for does ([`Event::Failed`]).
    fn open_once_running(&mut self, events: &mut Vec<Event>) {
        let Some(opening) = self.opening.as_mut() else { return };
        let (again, note) = opening.wait.look(&opening.track.name);
        if let Some(note) = note {
            applog::event("audio", &note);
        }
        if let Some(again) = again {
            opening.again = again;
            return;
        }
        // A place asked for meanwhile is taken once the track's length has been read (in a
        // moment), so a place past its end is brought back, as `seek_audio` does.
        if !opening.from.is_zero() && opening.length.get().is_none() {
            opening.again = Duration::from_millis(5);
            return;
        }
        let Some(opening) = self.opening.take() else { return };
        let from = opening
            .length()
            .map_or(opening.from, |length| opening.from.min(length.saturating_sub(Duration::from_millis(100))));
        // Paused meanwhile, the deck is made paused: nothing of the track is heard until it is
        // played on.
        let started = self.open_output(opening.paused).and_then(|()| {
            self.start(&opening.track, from, |stream| deck::Order::Play { stream, fade: Duration::ZERO })
        });
        // The wait is let go only once the output is open: the check keeps it running meanwhile.
        let Opening { track, at, .. } = opening;
        match started {
            Ok(stream) => {
                self.asked = Some(Asked { track: track.id, stream, fresh: true, at });
            }
            Err(problem) => {
                self.refused = Some((track.id, problem.clone()));
                events.push(Event::Failed { track: track.id, problem, lined_up: false });
            }
        }
    }

    /// Whether a track waits for a sound output: for one to be seen running before it is opened
    /// (a Mac's display asleep), or because the computer has none now (the TV or the mixer
    /// switched off). It plays, or plays on from where it is, once there is one.
    pub fn waiting_for_output(&self) -> bool {
        self.opening.is_some() || self.without_output().is_some_and(|gone| gone >= REPLY_WAITING_AFTER)
    }

    /// How long the track asked for has waited for the sound output, while it waits.
    pub fn waited_for_output(&self, track: Uuid) -> Option<Duration> {
        if let Some(opening) = &self.opening {
            return (opening.track.id == track).then(|| opening.since.elapsed());
        }
        let asked = self.asked.as_ref().filter(|asked| asked.track == track)?;
        self.without_output().map(|gone| gone.min(asked.at.elapsed()))
    }

    /// How long what plays has had no sound output to be heard through.
    fn without_output(&self) -> Option<Duration> {
        self.asked.as_ref().or(self.now.as_ref())?;
        self.out.as_ref()?.gone()
    }

    /// Whether what waits for the sound output waits for a fill to be on a display: only keys are
    /// on a Room box's displays, and a key's never carries the sound.
    pub fn waiting_for_a_fill(&self) -> bool {
        self.opening.is_none() && self.out.as_ref().is_some_and(Out::withheld)
    }

    /// Says once that what plays has no sound output, and once that it is over; and says why
    /// anew when that changes (a fill has come, and its display's card doesn't open).
    fn tell_output(&mut self, events: &mut Vec<Event>) {
        let paused = self.out.as_ref().is_some_and(|out| out.controls.paused());
        let without = self.without_output().filter(|_| !paused);
        let problem = without.map(|_| {
            if self.waiting_for_a_fill() {
                t(
                    "tools.audio.no_output.only_keys",
                    "Only keys are on displays, and a key's display never carries the sound. The audio plays on once \
                     a fill is on one.",
                )
            } else {
                t(
                    "tools.audio.no_output.waiting",
                    "This computer has no sound output right now. The audio plays on once it has one.",
                )
            }
            .to_owned()
        });
        if self.no_output != problem {
            events.extend(self.no_output.take().map(|problem| Event::OutputBack { problem }));
        }
        if self.no_output.is_none()
            && without.is_some_and(|gone| gone >= SAY_NO_OUTPUT_AFTER)
            && let Some(problem) = problem
        {
            self.no_output = Some(problem.clone());
            events.push(Event::NoOutput { problem });
        }
    }

    /// How soon to look again while the sound output is waited for (often at first, as an output
    /// that runs is seen running within a few milliseconds).
    pub fn look_again(&self) -> Option<Duration> {
        self.opening.as_ref().map(|opening| opening.again)
    }

    /// Starts decoding a track from `from` and hands it to the deck with `order`.
    fn start(
        &mut self,
        track: &Track,
        from: Duration,
        order: impl FnOnce(Arc<stream::Shared>) -> deck::Order,
    ) -> Result<Arc<stream::Shared>, String> {
        let rate = self.out()?.rate;
        let decoding = stream::start(track.path.clone(), track.name.clone(), from, rate);
        let shared = decoding.shared.clone();
        // Never waits: a sound card that has stopped taking sound (taken away, say) leaves the
        // orders unread, and the window must not stop with it.
        let sent = self.out.as_ref().is_some_and(|out| out.orders.try_send(order(shared.clone())).is_ok());
        if !sent {
            return Err(t("tools.audio.output_stuck", "The computer's sound output isn't taking sound.").to_owned());
        }
        self.held.push(decoding);
        Ok(shared)
    }

    /// Plays a track from its start, in place of what plays (which fades out over `fade`, or
    /// a moment so it doesn't click, once this one has its first frames). A track that can't
    /// be played leaves what plays as it was, and says so ([`Event::Failed`]); only a sound
    /// output that can't be opened is an error here. After the deck accepts the order (or the
    /// track is kept until the sound output runs), `before_replacing` can read the previous
    /// request's outcome.
    pub fn play_fading(
        &mut self,
        track: &Track,
        fade: Duration,
        before_replacing: impl FnOnce(&Self),
    ) -> Result<(), String> {
        self.cancel_then();
        // Nothing heard yet (the track before still opening, or waiting for the sound output, or
        // none): there is nothing to crossfade from, so the track begins at once rather than
        // fading in from silence.
        let fade = if self.heard() { fade } else { Duration::ZERO };
        // The sound output, not opened yet, may have to be seen running first: the track is then
        // kept, and played once it has been (`open_once_running`). The wait is let go only once
        // the output is open, at the end: the check keeps the output running meanwhile.
        let _wait = match self.out {
            Some(_) => None,
            None => match self.may_open(track) {
                Some(wait) => Some(wait),
                None => {
                    before_replacing(self);
                    self.failed.clear();
                    self.gave_up = None;
                    self.refused = None;
                    return Ok(());
                }
            },
        };
        let shared = match self.start(track, Duration::ZERO, |stream| deck::Order::Play { stream, fade }) {
            Ok(shared) => shared,
            Err(problem) => {
                self.refused = Some((track.id, problem.clone()));
                return Err(problem);
            }
        };
        before_replacing(self);
        if let Some(out) = &self.out {
            out.controls.set_paused(false);
        }
        self.asked = Some(Asked { track: track.id, stream: shared, fresh: true, at: Instant::now() });
        self.failed.clear();
        self.gave_up = None;
        self.refused = None;
        Ok(())
    }

    /// Lines a track up to follow the one heard: fading in over its last `fade`, or from the
    /// frame after its last.
    pub fn line_up(&mut self, track: &Track, fade: Duration) -> Result<(), String> {
        let shared = self.start(track, Duration::ZERO, |stream| deck::Order::Then { stream, fade })?;
        self.then = Some(Asked { track: track.id, stream: shared, fresh: false, at: Instant::now() });
        Ok(())
    }

    /// Forgets the track lined up to follow.
    pub fn cancel_then(&mut self) {
        if let Some(then) = self.then.take()
            && let Some(out) = &self.out
        {
            let _ = out.orders.try_send(deck::Order::NoThen);
            self.dropped = Some(then);
        }
    }

    /// The track lined up to follow, if one is.
    pub fn lined_up(&self) -> Option<Uuid> {
        self.then.as_ref().map(|then| then.track)
    }

    /// True when the track heard is near enough its end for the next to be lined up (`fade`
    /// before it, and time to decode the next ahead), and none is.
    pub fn wants_next(&self, fade: Duration) -> Option<Uuid> {
        let now = self.now.as_ref().filter(|_| self.then.is_none() && self.asked.is_none())?;
        let near = now.stream.decoded() || now.stream.left().is_some_and(|left| left <= fade + LEAD);
        (near && self.gave_up != Some(now.track)).then_some(now.track)
    }

    /// Whether a track is being heard (or paused after it was): one asked for counts once its
    /// first frame has played.
    fn heard(&self) -> bool {
        self.now.is_some() || self.asked.as_ref().is_some_and(|asked| asked.stream.began.load(Ordering::Acquire))
    }

    /// True while a track is on its way (asked for, waiting for the sound output, or lined up),
    /// or the deck has tracks to hand back: worth looking at again soon, playing or not.
    pub fn busy(&self) -> bool {
        self.opening.is_some()
            || self.asked.is_some()
            || self.held.len() > usize::from(self.now.is_some()) + usize::from(self.then.is_some())
    }

    /// The tracks after the one heard that could not be played this time round.
    pub fn failed(&self) -> &[Uuid] {
        &self.failed
    }

    /// Nothing could be played after this track: nothing more is lined up after it.
    pub fn give_up(&mut self, after: Uuid) {
        self.gave_up = Some(after);
    }

    /// Whether the deck has begun playing the track (`Some(Ok)`), it can't be played
    /// (`Some(Err)`), or it hasn't started yet (`None`).
    pub fn outcome(&self, track: Uuid) -> Option<Result<(), String>> {
        // Waiting for the sound output, it hasn't started yet.
        if self.opening.as_ref().is_some_and(|opening| opening.track.id == track) {
            return None;
        }
        let asked = self.asked.as_ref().filter(|asked| asked.track == track);
        let Some(asked) = asked else {
            // Already heard, or gone with its problem said.
            if let Some((_, problem)) = self.refused.as_ref().filter(|(refused, _)| *refused == track) {
                return Some(Err(problem.clone()));
            }
            return self.now.as_ref().filter(|now| now.track == track).map(|_| Ok(()));
        };
        if let Some(problem) = asked.stream.failed() {
            return Some(Err(problem));
        }
        // Buffered frames can still be waiting for the sound callback. A reply sent now
        // could let another play request replace `asked` before tick records it in `now`.
        asked.stream.began.load(Ordering::Acquire).then_some(Ok(()))
    }

    /// Whether the track is the one asked for, still on its way to be heard (also while it waits
    /// for the sound output): not yet heard, not told it can't be played, and not put aside for
    /// another track or by Stop.
    pub fn on_its_way(&self, track: Uuid) -> bool {
        self.asked.as_ref().is_some_and(|asked| asked.track == track)
            || self.opening.as_ref().is_some_and(|opening| opening.track.id == track)
    }

    /// Pauses, or goes on from where it was paused (a track waiting for the sound output is
    /// opened paused, or not, as it was left).
    pub fn toggle_pause(&mut self) {
        if let Some(opening) = &mut self.opening {
            opening.paused = !opening.paused;
        } else if let Some(out) = &self.out
            && (self.now.is_some() || self.asked.is_some())
        {
            out.controls.set_paused(!out.controls.paused());
        }
    }

    /// Stops, fading out over a moment; whatever was lined up goes too.
    pub fn stop(&mut self) {
        if let Some(out) = &self.out {
            let _ = out.orders.try_send(deck::Order::Stop);
            out.controls.set_paused(false);
        }
        self.opening = None;
        self.now = None;
        self.asked = None;
        self.then = None;
        self.dropped = None;
        self.failed.clear();
    }

    /// Goes to a place in the track, playing or paused: the track is decoded again from there,
    /// and taken up where it is ready, with a moment's fade so it doesn't click.
    pub fn seek(&mut self, track: &Track, to: Duration) {
        // Waiting for the sound output: it is opened at that place.
        if let Some(opening) = self.opening.as_mut().filter(|opening| opening.track.id == track.id) {
            opening.from = to;
            return;
        }
        let Some(current) = self.asked.as_ref().or(self.now.as_ref()).map(|asked| asked.track) else { return };
        if current != track.id {
            return;
        }
        self.cancel_then();
        if let Ok(shared) = self.start(track, to, |stream| deck::Order::Play { stream, fade: Duration::ZERO }) {
            self.asked = Some(Asked { track: track.id, stream: shared, fresh: false, at: Instant::now() });
        }
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.5);
        if let Some(out) = &self.out {
            out.controls.set_volume(self.volume);
        }
    }

    /// What is heard now: a track asked for and still opening shows already, at its place (also
    /// while it waits for the sound output).
    pub fn playing(&self) -> Playing {
        if let Some(opening) = &self.opening {
            let track = Some(opening.track.id);
            return Playing { track, position: opening.from, length: opening.length(), paused: opening.paused };
        }
        let paused = self.out.as_ref().is_some_and(|out| out.controls.paused());
        match self.asked.as_ref().or(self.now.as_ref()) {
            Some(asked) => {
                // A place asked for in the track heard: its length is known already.
                let heard = self.now.as_ref().filter(|now| now.track == asked.track);
                let length = asked.stream.length().or_else(|| heard.and_then(|now| now.stream.length()));
                Playing { track: Some(asked.track), position: asked.stream.position(), length, paused }
            }
            None => Playing::default(),
        }
    }

    /// Takes in what the deck has done since last asked: tracks begun, ended, or that could
    /// not be played; lets go of the tracks it has handed back; and tells the log once a minute
    /// how the sound kept up. `name` says a track's name, for the log.
    pub fn tick(&mut self, name: impl Fn(Uuid) -> String) -> Vec<Event> {
        let mut events = Vec::new();
        self.open_once_running(&mut events);
        // Tracks the deck holds no longer: let go of here, where letting go of memory is safe.
        if let Some(out) = &self.out {
            while let Ok(done) = out.returned.try_recv() {
                self.held.retain(|held| !Arc::ptr_eq(&held.shared, &done));
            }
        }
        // A track asked for: begun, or not playable.
        if let Some(asked) = &self.asked {
            if let Some(problem) = asked.stream.failed() {
                self.refused = Some((asked.track, problem.clone()));
                events.push(Event::Failed { track: asked.track, problem, lined_up: false });
                self.asked = None;
            } else if asked.stream.began.load(Ordering::Acquire) {
                let asked = self.asked.take().expect("there is one");
                let seek = self.now.as_ref().is_some_and(|now| now.track == asked.track) && !asked.fresh;
                if seek {
                    // How soon a jump in the track was heard.
                    let ready = asked.stream.ready_after().map_or(0, |ready| ready.as_millis());
                    applog::event(
                        "audio",
                        &format!(
                            "heard from {} in {} after {} ms ({}, ready in {ready} ms)",
                            clock(asked.stream.from),
                            name(asked.track),
                            asked.stream.heard_after().unwrap_or_else(|| asked.at.elapsed()).as_millis(),
                            asked.stream.way().map_or("?", stream::Way::word),
                        ),
                    );
                } else {
                    let fresh = self.now.is_none();
                    events.push(Event::Began {
                        track: asked.track,
                        fresh,
                        followed: false,
                        said: said(&asked.stream, &name(asked.track)),
                    });
                }
                self.now = Some(asked);
            }
        }
        // The track lined up: begun (the one before it has gone), or not playable.
        if let Some(then) = &self.then {
            if let Some(problem) = then.stream.failed() {
                events.push(Event::Failed { track: then.track, problem, lined_up: true });
                self.failed.push(then.track);
                self.then = None;
            } else if then.stream.began.load(Ordering::Acquire) {
                let then = self.then.take().expect("there is one");
                events.push(Event::Began {
                    track: then.track,
                    fresh: false,
                    followed: true,
                    said: said(&then.stream, &name(then.track)),
                });
                self.failed.clear();
                self.now = Some(then);
            }
        }
        // A track let go just as it began in place of the one heard: it is heard now.
        if let Some(dropped) = self.dropped.take() {
            let began = dropped.stream.began.load(Ordering::Acquire);
            let heard_ended = self.now.as_ref().is_none_or(|now| now.stream.ended.load(Ordering::Acquire));
            if began && !dropped.stream.ended.load(Ordering::Acquire) && self.asked.is_none() && heard_ended {
                events.push(Event::Began {
                    track: dropped.track,
                    fresh: false,
                    followed: true,
                    said: said(&dropped.stream, &name(dropped.track)),
                });
                self.now = Some(dropped);
            } else if !dropped.stream.released.load(Ordering::Acquire) {
                self.dropped = Some(dropped);
            }
        }
        // The track heard has ended with nothing after it (one lined up comes in on the frame
        // after its last, so it is waited for).
        if let Some(now) = &self.now
            && now.stream.ended.load(Ordering::Acquire)
            && self.asked.is_none()
            && self.then.is_none()
        {
            events.push(Event::Ended { track: now.track });
            self.now = None;
        }
        self.tell_output(&mut events);
        self.minute_line(&name);
        events
    }

    /// Once a minute while something plays, a line for the log: how many blocks the sound card
    /// played and in how many the decoding hadn't kept up (0 is right), and the least sound
    /// that was ready ahead.
    fn minute_line(&mut self, name: &impl Fn(Uuid) -> String) {
        if self.minute.began.elapsed() < Duration::from_secs(60) {
            return;
        }
        let Some(out) = &self.out else { return };
        let underruns = out.controls.underruns.load(Ordering::Relaxed);
        let blocks = out.controls.blocks.load(Ordering::Relaxed);
        let lowest = out.controls.lowest.swap(u64::MAX, Ordering::Relaxed);
        let (new_underruns, new_blocks) = (underruns - self.minute.underruns, blocks - self.minute.blocks);
        self.minute = Minute { began: Instant::now(), underruns, blocks };
        if new_blocks == 0 {
            return;
        }
        let played = new_blocks as f64 * deck::BLOCK as f64 / f64::from(out.rate);
        let ahead = if lowest == u64::MAX {
            String::new()
        } else {
            format!("; the least ready ahead {:.2} s", lowest as f64 / f64::from(out.rate))
        };
        let heard = self.now.as_ref().map_or_else(String::new, |now| format!("; playing {}", name(now.track)));
        applog::event(
            "audio",
            &format!(
                "last minute: {new_underruns} underruns in {new_blocks} blocks ({played:.1} s played){ahead}{heard}"
            ),
        );
    }
}

/// How a track is being played, for the log: how it is decoded, from what, and how soon it
/// was ready.
fn said(stream: &stream::Shared, name: &str) -> String {
    let way = stream.way().map_or("?", stream::Way::word);
    let ready = stream.ready_after().map_or_else(String::new, |ready| format!(", ready in {} ms", ready.as_millis()));
    format!("{name} ({way}, from {}, stereo at {} Hz{ready})", clock(stream.from), stream.rate)
}

/// Whether a file can be played, and how (for adding tracks), in words for the operator when
/// it can't.
pub fn check(path: &std::path::Path) -> Result<stream::Way, String> {
    let name = path.file_stem().map_or_else(|| path.display().to_string(), |stem| stem.to_string_lossy().into_owned());
    stream::check(path, &name)
}
/// The name of the audio playlist there always is, when none has been made: the app names it
/// and saves it, in the language set.
pub fn first_name() -> String {
    tg("tools.audio.first_name", "Audio").to_owned()
}

/// Minutes and seconds: "3:07".
pub fn clock(time: Duration) -> String {
    let seconds = time.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// The furthest place in a track that can be asked for: 1,000 hours.
const LONGEST_SEEK: Duration = Duration::from_secs(1000 * 3600);

/// Where `sp audio seek TIME` goes in a track at `position`, of `length` when it is known:
/// `1:23` (or `1:02:03`), `83` or `83.5` seconds, or `+15` and `-15` from where it is (back
/// past the start goes to the start). A place past the end is refused, with the track's length.
pub fn seek_to(typed: &str, position: Duration, length: Option<Duration>) -> Result<Duration, String> {
    let typed = typed.trim();
    let usage = || format!("Not a time: {typed}. For example: 1:23, 83 (seconds), +15 or -15.");
    let (sign, number) = match typed.as_bytes().first() {
        Some(b'+') => (1.0, &typed[1..]),
        Some(b'-') => (-1.0, &typed[1..]),
        _ => (0.0, typed),
    };
    let mut seconds = 0.0f64;
    let parts: Vec<&str> = number.split(':').collect();
    if parts.len() > 3 || parts.iter().any(|part| part.is_empty()) {
        return Err(usage());
    }
    for (at, part) in parts.iter().enumerate() {
        let value: f64 = part.parse().map_err(|_| usage())?;
        // Only the last part may have a fraction, and the parts after the first count to 60.
        if !value.is_finite() || value < 0.0 || (at + 1 < parts.len() && value.fract() != 0.0) {
            return Err(usage());
        }
        if at > 0 && value >= 60.0 {
            return Err(usage());
        }
        seconds = seconds * 60.0 + value;
    }
    let to = if sign == 0.0 { seconds } else { (position.as_secs_f64() + sign * seconds).max(0.0) };
    // A number no track is long enough for is no time either, whether or not its length is known.
    let to = Duration::try_from_secs_f64(to).ok().filter(|to| *to <= LONGEST_SEEK).ok_or_else(usage)?;
    match length {
        Some(length) if to > length => {
            Err(format!("The track is {} long; {} is past its end.", clock(length), clock(to)))
        }
        _ => Ok(to),
    }
}

fn file() -> Option<PathBuf> {
    crate::bible_store::data_dir().map(|dir| dir.join("audio.json"))
}

/// The audio playlists as last saved, or one empty one; and a file there that couldn't be read,
/// kept aside (`whole_file`).
pub fn load() -> (Library, Option<crate::whole_file::Unread>) {
    file().map_or_else(|| (Library::default(), None), |path| load_from(&path))
}

fn load_from(path: &Path) -> (Library, Option<crate::whole_file::Unread>) {
    crate::whole_file::read_or_default(path, crate::whole_file::What::Audio, Library::from_json)
}

/// The audio list's file and what goes in it, for the library's writer to write (`writer`), paced (`writer::Paced`). The
/// error is a plain sentence.
pub fn to_save(library: &Library) -> Result<crate::writer::Save, String> {
    let path = file()
        .ok_or_else(|| t("media.no_place", "Could not find where to keep settings on this computer.").to_owned())?;
    Ok(to_save_at(path, library))
}

fn to_save_at(path: std::path::PathBuf, library: &Library) -> crate::writer::Save {
    crate::whole_file::settings_save(
        path,
        crate::whole_file::What::Audio,
        serde_json::to_string_pretty(library).unwrap_or_default().into_bytes(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_audio_list_that_cant_be_read_is_kept_aside_and_never_saved_over() {
        let mut library = Library::default();
        library.playlists[0].tracks.push(Track::of(PathBuf::from("/music/Walk In.mp3")));
        library.through = true;
        let good = serde_json::to_string_pretty(&library).unwrap();
        crate::whole_file::tests::check_loader(
            "audio.json",
            crate::whole_file::What::Audio,
            good.as_bytes(),
            |path| load_from(path).1,
            |path| crate::whole_file::tests::written(to_save_at(path.to_owned(), &Library::default())),
        );
    }

    #[test]
    fn tracks_are_named_by_their_file_and_a_missing_file_says_so() {
        // The words are checked in English, whatever another test sets.
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let track = Track::of(PathBuf::from("/music/Walk In.mp3"));
            assert_eq!(track.name, "Walk In");
            assert_eq!(clock(Duration::from_secs(187)), "3:07");
            // Nothing is played, so no sound output is opened; a missing file fails in words.
            let player = Player::default();
            assert_eq!(player.playing(), Playing::default());
            assert!(player.out.is_none());
            let missing = check(std::path::Path::new("/nowhere/none.mp3"));
            assert!(missing.err().unwrap_or_default().contains("Could not open none"));
        });
    }

    #[test]
    fn an_old_list_loads_as_one_playlist_and_a_file_from_before_loop_keeps_going_round() {
        // The words are checked in English, whatever another test sets.
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let one = Track::of(PathBuf::from("/m/One.mp3"));
            let two = Track::of(PathBuf::from("/m/Two.mp3"));
            let old = serde_json::to_string(&vec![one, two]).unwrap();
            let mut library = Library::from_json(&old).unwrap();
            assert_eq!((library.playlists.len(), library.shown().tracks.len()), (1, 2));
            assert!(!library.through && !library.looping);
            library.playlists.push(Playlist::new(library.new_name()));
            assert_eq!(library.playlists[1].name, "New Audio Playlist");
            assert_eq!(Library::from_json(&serde_json::to_string(&library).unwrap()), Ok(library.clone()));
            // Saved before Loop: Play through went back to the first track after the last
            // then, so it keeps doing so; and the other way round.
            library.through = true;
            let mut saved: serde_json::Value = serde_json::to_value(&library).unwrap();
            saved.as_object_mut().unwrap().remove("loop");
            assert!(Library::from_json(&saved.to_string()).unwrap().looping);
            saved["through"] = serde_json::json!(false);
            assert!(!Library::from_json(&saved.to_string()).unwrap().looping);
            // Saved with it: as it was saved.
            library.looping = false;
            let saved: serde_json::Value = serde_json::to_value(&library).unwrap();
            assert_eq!(saved["loop"], serde_json::json!(false));
            assert!(!Library::from_json(&saved.to_string()).unwrap().looping);
        });
    }

    /// A playlist of these tracks, with Play through, Loop and Shuffle as given. The same
    /// names make tracks of the same ids.
    fn walk_in(names: &[&str], through: bool, looping: bool, shuffle: bool) -> Library {
        let tracks = names
            .iter()
            .enumerate()
            .map(|(at, name)| Track {
                id: Uuid::from_u128(at as u128 + 1),
                ..Track::of(PathBuf::from(format!("/m/{name}.mp3")))
            })
            .collect();
        Library {
            playlists: vec![Playlist { tracks, ..Playlist::new("Walk-in".to_owned()) }],
            through,
            looping,
            shuffle,
            ..Library::default()
        }
    }

    #[test]
    fn at_the_last_track_loop_goes_round_and_without_it_the_music_stops() {
        let names = ["One", "Two", "Three"];
        for through in [false, true] {
            for looping in [false, true] {
                for shuffle in [false, true] {
                    let case = format!("through {through}, loop {looping}, shuffle {shuffle}");
                    let mut library = walk_in(&names, through, looping, shuffle);
                    let ids: Vec<Uuid> = library.shown().tracks.iter().map(|track| track.id).collect();
                    let (first, last) = (ids[0], ids[2]);
                    // With shuffle, the other two have played this time round, so Three is last.
                    library.started(first, true);
                    library.started(ids[1], false);
                    library.started(last, false);
                    for pick in 0..2 {
                        let next = library.after_end(last, |_| pick, &[]).map(|track| track.id);
                        match (through, looping, shuffle) {
                            (_, false, _) => assert_eq!(next, None, "{case}"),
                            // Without Play through, Loop plays the same track again.
                            (false, true, _) => assert_eq!(next, Some(last), "{case}"),
                            (true, true, false) => assert_eq!(next, Some(first), "{case}"),
                            // A fresh order, never the track that has just played.
                            (true, true, true) => assert!(next.is_some() && next != Some(last), "{case}"),
                        }
                    }
                    // Before the last, Play through goes on whatever Loop says; without it the
                    // track ends there unless Loop plays it again.
                    let mut library = walk_in(&names, through, looping, shuffle);
                    library.started(first, true);
                    let next = library.after_end(first, |_| 0, &[]).map(|track| track.id);
                    match (through, looping, shuffle) {
                        (true, _, false) => assert_eq!(next, Some(ids[1]), "{case}"),
                        (true, _, true) => assert!(next.is_some() && next != Some(first), "{case}"),
                        (false, true, _) => assert_eq!(next, Some(first), "{case}"),
                        (false, false, _) => assert_eq!(next, None, "{case}"),
                    }
                    // The Next key goes on round to the first, Loop or not.
                    let mut library = walk_in(&names, through, looping, false);
                    library.started(last, true);
                    assert_eq!(library.next_by_hand(last, |_| 0).map(|track| track.id), Some(first), "{case}");
                }
            }
        }
    }

    #[test]
    fn shuffle_plays_each_track_once_a_time_round_and_never_one_twice_in_a_row() {
        let names = ["One", "Two", "Three", "Four", "Five"];
        let seed = std::cell::Cell::new(7usize);
        let pick = |count: usize| {
            seed.set(seed.get().wrapping_mul(1_103_515_245).wrapping_add(12_345));
            (seed.get() >> 8) % count
        };
        let mut library = walk_in(&names, true, true, true);
        let mut playing = library.shown().tracks[0].id;
        library.started(playing, true);
        let mut heard = vec![playing];
        for _ in 0..(names.len() * 6 - 1) {
            let next = library.after_end(playing, pick, &[]).map(|track| track.id).expect("goes round");
            assert_ne!(next, playing, "the same track twice in a row");
            library.started(next, false);
            heard.push(next);
            playing = next;
        }
        // Six times round: each time, every track once.
        for round in heard.chunks(names.len()) {
            let mut once = round.to_vec();
            once.sort();
            once.dedup();
            assert_eq!(once.len(), names.len(), "{round:?}");
        }
        // Without Loop, the order ends after every track has played once.
        let mut library = walk_in(&names, true, false, true);
        let mut playing = library.shown().tracks[2].id;
        library.started(playing, true);
        let mut count = 1;
        while let Some(next) = library.after_end(playing, pick, &[]).map(|track| track.id) {
            library.started(next, false);
            playing = next;
            count += 1;
            assert!(count <= names.len());
        }
        assert_eq!(count, names.len());
        // A track that has played already, chosen again, begins a new order; so does playing
        // from silence.
        let mut library = walk_in(&names, true, false, true);
        let (one, two) = (library.shown().tracks[0].id, library.shown().tracks[1].id);
        library.started(one, true);
        library.started(two, false);
        library.started(one, false);
        assert_eq!(library.round.played, vec![one]);
        library.started(two, true);
        assert_eq!(library.round.played, vec![two]);
    }

    #[test]
    fn a_playlist_of_one_track_goes_round_only_with_loop() {
        for shuffle in [false, true] {
            for through in [false, true] {
                let mut library = walk_in(&["Solo"], through, true, shuffle);
                let solo = library.shown().tracks[0].id;
                library.started(solo, true);
                assert_eq!(library.after_end(solo, |_| 0, &[]).map(|track| track.id), Some(solo));
                library.looping = false;
                assert!(library.after_end(solo, |_| 0, &[]).is_none());
            }
        }
        // An empty playlist has nothing to play.
        let library = walk_in(&[], true, true, false);
        assert!(library.after_end(Uuid::new_v4(), |_| 0, &[]).is_none());
    }

    #[test]
    fn tracks_that_could_not_be_played_are_passed_over_and_when_all_fail_nothing_follows() {
        for shuffle in [false, true] {
            let library = walk_in(&["One", "Two", "Three"], true, true, shuffle);
            let ids: Vec<Uuid> = library.shown().tracks.iter().map(|track| track.id).collect();
            // Two fails: after One, Three.
            assert_eq!(library.after_end(ids[0], |_| 0, &[ids[1]]).map(|track| track.id), Some(ids[2]));
            // Every other track fails: the one that played plays again.
            assert_eq!(library.after_end(ids[0], |_| 0, &[ids[1], ids[2]]).map(|track| track.id), Some(ids[0]));
            // All fail: nothing, so the player stops rather than trying them again and again.
            assert!(library.after_end(ids[0], |_| 0, &ids).is_none());
        }
        // Each try leaves one more out, so trying the next until one plays always ends, after
        // each track has been tried once.
        let library = walk_in(&["One", "Two", "Three", "Four"], true, true, false);
        let mut failed = Vec::new();
        let mut from = library.shown().tracks[3].id;
        while let Some(next) = library.after_end(from, |_| 0, &failed).map(|track| track.id) {
            assert!(!failed.contains(&next));
            failed.push(next);
            from = next;
            assert!(failed.len() <= 4);
        }
        assert_eq!(failed.len(), 4);
        // Without Play through, Loop plays the same track again only if it can be played.
        let library = walk_in(&["One"], false, true, false);
        let one = library.shown().tracks[0].id;
        assert!(library.after_end(one, |_| 0, &[one]).is_none());
    }

    #[test]
    fn a_track_taken_out_while_it_plays_plays_on_and_the_playlist_goes_on_as_it_now_stands() {
        let tracks: Vec<Track> = ["One", "Two", "Three", "Four"]
            .iter()
            .map(|name| Track::of(PathBuf::from(format!("/m/{name}.mp3"))))
            .collect();
        let id = |at: usize| tracks[at].id;
        let fresh = || Library {
            playlists: vec![Playlist { tracks: tracks.clone(), ..Playlist::new("Walk-in".to_owned()) }],
            through: true,
            looping: true,
            ..Library::default()
        };
        let after = |library: &Library, from: usize| library.after_end(id(from), |_| 0, &[]).map(|t| t.id);
        // Two plays and is taken out: it is still known by name, and Three comes after it.
        let mut library = fresh();
        library.remove_track(id(1), Some(id(1)));
        assert_eq!(library.shown().tracks.len(), 3);
        assert_eq!(library.track(id(1)).map(|t| t.name.as_str()), Some("Two"));
        assert_eq!(after(&library, 1), Some(id(2)));
        let (playlist, at) = library.place_of(id(1)).expect("the place it had");
        assert_eq!((playlist.name.as_str(), at), ("Walk-in", 1));
        // Taken out after it too: the playlist as it now stands goes on from that place.
        library.remove_track(id(2), Some(id(1)));
        assert_eq!(after(&library, 1), Some(id(3)));
        // With shuffle, any track left may follow.
        library.shuffle = true;
        assert_eq!(after(&library, 1), Some(id(0)));
        // Once something else plays (or nothing), it is let go.
        library.forget_leaving(Some(id(1)));
        assert!(library.leaving.is_some());
        library.forget_leaving(Some(id(0)));
        assert!(library.leaving.is_none() && library.track(id(1)).is_none());
        // Tracks above it taken out, or the one after it moved, while it plays: the track that
        // came after it still comes next.
        let mut library = fresh();
        library.remove_track(id(2), Some(id(2)));
        library.remove_track(id(0), Some(id(2)));
        assert_eq!(after(&library, 2), Some(id(3)));
        library.shown_mut().tracks.swap(0, 1);
        assert_eq!(after(&library, 2), Some(id(3)));
        assert_eq!(library.place_of(id(2)).map(|(_, at)| at), Some(0), "Four stands where it was");
        // And that one taken out too: the track now at its place.
        library.remove_track(id(3), Some(id(2)));
        assert_eq!(after(&library, 2), Some(id(1)));
        // The last one taken out while it plays: the first follows with Loop, and nothing
        // without it.
        let mut library = fresh();
        library.remove_track(id(3), Some(id(3)));
        assert_eq!(after(&library, 3), Some(id(0)));
        library.looping = false;
        assert_eq!(after(&library, 3), None);
        // Every track taken out: nothing is left to play.
        library.looping = true;
        for at in 0..3 {
            library.remove_track(id(at), Some(id(3)));
        }
        assert!(library.shown().tracks.is_empty());
        assert_eq!(after(&library, 3), None);
        // Without Play through, Loop doesn't bring back a track taken out: it ends there.
        let mut library = fresh();
        library.through = false;
        library.remove_track(id(1), Some(id(1)));
        assert_eq!(after(&library, 1), None);
        // A track that isn't playing just goes.
        let mut library = fresh();
        library.remove_track(id(0), Some(id(2)));
        assert!(library.leaving.is_none());
        // Its whole playlist deleted while it plays: it plays on, and nothing follows.
        let mut library = fresh();
        library.playlists.push(Playlist::new("Offering".to_owned()));
        assert!(library.remove_playlist(0, Some(id(2))));
        assert_eq!(library.track(id(2)).map(|t| t.name.as_str()), Some("Three"));
        assert_eq!(after(&library, 2), None);
        assert!(!library.remove_playlist(0, None), "there is always one");
        // Not kept between runs.
        let again = Library::from_json(&serde_json::to_string(&library).unwrap()).unwrap();
        assert!(again.leaving.is_none());
    }

    /// Ticks the player until `done` says so (or five seconds pass), gathering what happened.
    fn tick_until(player: &mut Player, done: impl Fn(&Player, &[Event]) -> bool) -> Vec<Event> {
        let mut events = Vec::new();
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(5) {
            events.extend(player.tick(|_| "track".to_owned()));
            if done(player, &events) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        events
    }

    /// Plays a quiet file at no volume through the real sound output: the player moves through
    /// it, holds its place while paused, goes to a place asked for, lines up the same track to
    /// follow (Loop) and joins it, and stops. Needs a sound output, so it is run by hand:
    /// `cargo test -p sp-app plays_ -- --ignored`.
    #[test]
    #[ignore = "needs the computer's sound output"]
    fn plays_pauses_seeks_loops_and_stops_a_track() {
        let path = crate::test_folder::folder().join(format!("pc-play-{}.wav", Uuid::new_v4()));
        std::fs::write(&path, quiet_wav(8000 * 3)).unwrap();
        let track = Track::of(path.clone());
        let mut player = Player::default();
        player.set_volume(0.0);
        player.play_fading(&track, Duration::ZERO, |_| {}).unwrap();
        let events = tick_until(&mut player, |_, events| events.iter().any(|e| matches!(e, Event::Began { .. })));
        assert!(matches!(events.first(), Some(Event::Began { fresh: true, followed: false, .. })), "{events:?}");
        std::thread::sleep(Duration::from_millis(500));
        let playing = player.playing();
        assert_eq!(playing.track, Some(track.id));
        assert!(playing.position > Duration::from_millis(300), "{:?}", playing.position);
        assert!(playing.length.is_some_and(|length| (length.as_secs_f32() - 3.0).abs() < 0.1));
        player.toggle_pause();
        std::thread::sleep(Duration::from_millis(50));
        let paused_at = player.playing().position;
        std::thread::sleep(Duration::from_millis(300));
        assert!(player.playing().paused);
        assert_eq!(player.playing().position, paused_at, "the place is held");
        // A seek while paused: there at once, and still paused, taken up where it is once
        // played on.
        player.seek(&track, Duration::from_millis(500));
        let _ = tick_until(&mut player, |player, _| player.asked.as_ref().is_some_and(|asked| asked.stream.ready()));
        assert!(player.playing().paused);
        assert_eq!(player.playing().position, Duration::from_millis(500));
        player.toggle_pause();
        // A seek while playing: heard from there within 150 ms.
        player.seek(&track, Duration::from_millis(2000));
        let asked = Instant::now();
        let _ = tick_until(&mut player, |player, _| player.asked.is_none());
        // From the seek to its first frame played on the sound card's thread.
        let took = player.now.as_ref().and_then(|now| now.stream.heard_after()).unwrap_or_else(|| asked.elapsed());
        assert!(player.playing().position.abs_diff(Duration::from_millis(2000)) < Duration::from_millis(60));
        assert!(took < Duration::from_millis(150), "the seek took {took:?}");
        // Loop: the same track lined up, and joined without a stop.
        let fade = Duration::ZERO;
        let _ = tick_until(&mut player, |player, _| player.wants_next(fade).is_some());
        player.line_up(&track, fade).unwrap();
        let events = tick_until(&mut player, |_, events| events.iter().any(|e| matches!(e, Event::Began { .. })));
        assert!(events.iter().any(|e| matches!(e, Event::Began { followed: true, .. })), "{events:?}");
        assert!(!events.iter().any(|e| matches!(e, Event::Ended { .. })), "{events:?}");
        assert!(player.playing().position < Duration::from_secs(1));
        if let Some(out) = &player.out {
            assert_eq!(out.controls.underruns.load(Ordering::Relaxed), 0, "no block went short");
        }
        player.stop();
        assert_eq!(player.playing(), Playing::default());
        std::fs::remove_file(path).unwrap();
    }

    /// A track that can't be played, asked for while another plays: the other plays on, and
    /// the problem is said. Needs a sound output: `cargo test -p sp-app a_broken -- --ignored`.
    #[test]
    #[ignore = "needs the computer's sound output"]
    fn a_broken_track_leaves_the_one_playing() {
        let path = crate::test_folder::folder().join(format!("pc-play-{}.wav", Uuid::new_v4()));
        std::fs::write(&path, quiet_wav(8000 * 3)).unwrap();
        let broken = crate::test_folder::folder().join(format!("pc-broken-{}.mp3", Uuid::new_v4()));
        std::fs::write(&broken, b"not audio at all").unwrap();
        let (good, bad) = (Track::of(path.clone()), Track::of(broken.clone()));
        let mut player = Player::default();
        player.set_volume(0.0);
        player.play_fading(&good, Duration::ZERO, |_| {}).unwrap();
        let _ = tick_until(&mut player, |_, events| !events.is_empty());
        player.play_fading(&bad, Duration::ZERO, |_| {}).unwrap();
        let events = tick_until(&mut player, |_, events| events.iter().any(|e| matches!(e, Event::Failed { .. })));
        assert!(events.iter().any(|e| matches!(e, Event::Failed { lined_up: false, .. })), "{events:?}");
        assert_eq!(player.playing().track, Some(good.id));
        player.stop();
        for path in [path, broken] {
            std::fs::remove_file(path).unwrap();
        }
    }

    /// A wave file of silence: one channel, 16 bits, 8000 samples a second.
    fn quiet_wav(samples: u32) -> Vec<u8> {
        level_wav(samples, 0)
    }

    /// A mono 16-bit WAV at 8 kHz, every sample `level`.
    fn level_wav(samples: u32, level: i16) -> Vec<u8> {
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + samples * 2).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&8000u32.to_le_bytes());
        wav.extend_from_slice(&16_000u32.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(samples * 2).to_le_bytes());
        for _ in 0..samples {
            wav.extend_from_slice(&level.to_le_bytes());
        }
        wav
    }

    #[test]
    fn a_track_refused_before_it_was_decoded_says_why_when_asked() {
        // No sound output, so no track was started: what was refused is still the answer, not
        // "Playing".
        let track = Uuid::new_v4();
        let mut player = Player::default();
        assert_eq!(player.outcome(track), None);
        player.refused = Some((track, "No sound output.".to_owned()));
        assert_eq!(player.outcome(track), Some(Err("No sound output.".to_owned())));
        assert_eq!(player.outcome(Uuid::new_v4()), None);
    }

    #[test]
    fn a_play_outcome_waits_until_the_deck_has_started_the_track() {
        let track = Uuid::new_v4();
        let stream = Arc::new(stream::Shared::new(Duration::ZERO, 48_000));
        let mut player = Player {
            asked: Some(Asked { track, stream: stream.clone(), fresh: true, at: Instant::now() }),
            ..Player::default()
        };
        assert_eq!(stream.ring.put(&[[0.0; 2]]), 1);
        assert!(stream.ready());
        assert_eq!(player.outcome(track), None, "the deck hasn't played the buffered frame");

        stream.begin();
        assert_eq!(player.outcome(track), Some(Ok(())));
        let events = player.tick(|_| "Tone".to_owned());
        assert!(matches!(events.as_slice(), [Event::Began { track: id, .. }] if *id == track));
        assert!(player.asked.is_none());
        assert_eq!(player.now.as_ref().map(|now| now.track), Some(track));
    }

    #[test]
    fn a_place_to_seek_to_is_read_as_minutes_seconds_or_a_step_and_never_past_the_end() {
        let s = Duration::from_secs;
        let length = Some(s(187));
        let at = |typed: &str| seek_to(typed, s(60), length);
        assert_eq!(at("1:23"), Ok(s(83)));
        assert_eq!(at("83"), Ok(s(83)));
        assert_eq!(at("83.5"), Ok(Duration::from_millis(83_500)));
        assert_eq!(at("0:00"), Ok(s(0)));
        assert_eq!(at("+15"), Ok(s(75)));
        assert_eq!(at("-15"), Ok(s(45)));
        assert_eq!(at("+1:00"), Ok(s(120)));
        assert_eq!(seek_to("-15", s(5), length), Ok(s(0)), "back past the start: the start");
        assert_eq!(seek_to("1:02:03", s(0), None), Ok(s(3723)));
        // The end itself is a place; past it is refused, with the track's length.
        assert_eq!(at("3:07"), Ok(s(187)));
        assert_eq!(at("3:08"), Err("The track is 3:07 long; 3:08 is past its end.".to_owned()));
        assert_eq!(seek_to("+15", s(180), length), Err("The track is 3:07 long; 3:15 is past its end.".to_owned()));
        assert_eq!(at("500").unwrap_err(), "The track is 3:07 long; 8:20 is past its end.");
        // Not times.
        for typed in ["", "abc", "1:", ":30", "1:60", "1.5:00", "1:2:3:4", "--15", "+", "-1e3x", "nan", "inf"] {
            assert!(at(typed).is_err(), "{typed:?}");
        }
        // Nor is a number no track is long enough for, whether or not the length is known.
        for typed in ["1e30", "+1e30", "99999999999999999999", "1e18", "1001:00:00"] {
            for length in [length, None] {
                let said = seek_to(typed, s(60), length).unwrap_err();
                assert!(said.starts_with("Not a time"), "{typed:?}, {length:?}: {said}");
            }
        }
        assert_eq!(at("-1e30"), Ok(s(0)), "back past the start: the start");
        // A track of no known length takes any place.
        assert_eq!(seek_to("99:00", s(0), None), Ok(s(5940)));
    }

    /// Since when a stand-in has had no output, while it hasn't.
    pub(super) type Since = Arc<std::sync::Mutex<Option<Instant>>>;

    /// Stands in for the computer's sound output and its check, with no sound card: the output
    /// runs while `runs` is on, can't be opened while `refuses` is on, counts its openings, and
    /// hands the deck it would play to the test, which plays it by taking its samples.
    #[derive(Clone, Default)]
    pub(super) struct StandIn {
        runs: Arc<std::sync::atomic::AtomicBool>,
        refuses: Arc<std::sync::atomic::AtomicBool>,
        opened: Arc<std::sync::atomic::AtomicUsize>,
        deck: Arc<std::sync::Mutex<Option<deck::Deck>>>,
        gone: Since,
        withheld: Arc<std::sync::atomic::AtomicBool>,
    }

    impl StandIn {
        /// The output goes away, as if `ago`, or comes back.
        fn set_gone(&self, ago: Option<Duration>) {
            *self.gone.lock().unwrap() = ago.map(|ago| Instant::now().checked_sub(ago).unwrap());
        }

        /// Plays a block to nobody, as the output's keeper does while there is none.
        fn play_unheard(&self) {
            sp_video::sound::while_unheard(|| self.play());
        }

        pub(super) fn look(&self) -> (Option<Duration>, Option<String>) {
            if self.runs.load(Ordering::Relaxed) { (None, None) } else { (Some(Duration::from_millis(5)), None) }
        }

        pub(super) fn open(&self, volume: f32, paused: bool) -> Result<Out, String> {
            if self.refuses.load(Ordering::Relaxed) {
                return Err("the stand-in output refuses".to_owned());
            }
            self.opened.fetch_add(1, Ordering::Relaxed);
            let (mut out, deck) = Out::with_deck(48_000, volume, paused);
            out.stand_in_gone = self.gone.clone();
            out.stand_in_withheld = self.withheld.clone();
            *self.deck.lock().unwrap() = Some(deck);
            Ok(out)
        }

        fn opened(&self) -> usize {
            self.opened.load(Ordering::Relaxed)
        }

        fn set_runs(&self, runs: bool) {
            self.runs.store(runs, Ordering::Relaxed);
        }

        /// Plays a block of the deck, as the sound card's thread would.
        fn play(&self) {
            let _ = self.take(deck::BLOCK * 2);
        }

        /// Plays `samples` of the deck (left and right in turn), and gives them.
        fn take(&self, samples: usize) -> Vec<f32> {
            self.deck.lock().unwrap().as_mut().map(|deck| deck.by_ref().take(samples).collect()).unwrap_or_default()
        }
    }

    /// Waits (up to 5 s) for the length of a track waiting for the sound output to be read.
    fn wait_for_length(player: &Player) -> Option<Duration> {
        let began = Instant::now();
        while player.playing().length.is_none() && began.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
        player.playing().length
    }

    /// A folder of a test's own, deleted when the test is done with it.
    struct Folder(PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A player whose sound output is the stand-in, not running, and quiet tracks of three
    /// seconds by those names to play (their files are deleted with the folder).
    fn stand_in_player(names: &[&str]) -> (StandIn, Player, Vec<Track>, Folder) {
        let levels: Vec<(&str, i16)> = names.iter().map(|name| (*name, 0)).collect();
        stand_in_player_at(&levels)
    }

    /// As [`stand_in_player`], each track at its own level.
    fn stand_in_player_at(tracks: &[(&str, i16)]) -> (StandIn, Player, Vec<Track>, Folder) {
        let folder = Folder(crate::test_folder::folder().join(format!("pc-wait-{}", Uuid::new_v4())));
        std::fs::create_dir_all(&folder.0).unwrap();
        let tracks = tracks
            .iter()
            .map(|(name, level)| {
                let path = folder.0.join(format!("{name}.wav"));
                std::fs::write(&path, level_wav(8000 * 3, *level)).unwrap();
                Track::of(path)
            })
            .collect();
        let stand_in = StandIn::default();
        let player = Player { stand_in: Some(stand_in.clone()), ..Player::default() };
        (stand_in, player, tracks, folder)
    }

    /// A track asked for before the sound output has been seen running (a Mac's display asleep)
    /// doesn't open it: opening an output that can't start held the window 3 to 10 s on a Late
    /// 2014 Mac mini. It waits, shown at its place, and a pause, a place, another track and Stop
    /// are all taken at once meanwhile, opening nothing.
    #[test]
    fn a_track_asked_for_before_the_sound_output_runs_waits_without_opening_it() {
        let (stand_in, mut player, tracks, _folder) = stand_in_player(&["One", "Two"]);
        let mut replaced = 0;
        player.play_fading(&tracks[0], Duration::ZERO, |_| replaced += 1).unwrap();
        assert_eq!(stand_in.opened(), 0, "the output isn't opened before it is seen running");
        assert!(player.waiting_for_output() && player.busy());
        assert_eq!(player.look_again(), Some(Duration::from_millis(5)));
        let shown = |playing: Playing| (playing.track, playing.position, playing.paused);
        assert_eq!(shown(player.playing()), (Some(tracks[0].id), Duration::ZERO, false), "shown at its place");
        assert_eq!(player.outcome(tracks[0].id), None, "not started");
        assert!(player.on_its_way(tracks[0].id));
        assert!(player.waited_for_output(tracks[0].id).is_some());
        player.toggle_pause();
        assert!(player.playing().paused);
        player.seek(&tracks[0], Duration::from_secs(1));
        assert_eq!(player.playing().position, Duration::from_secs(1));
        player.play_fading(&tracks[1], Duration::from_secs(2), |_| replaced += 1).unwrap();
        assert_eq!(replaced, 2, "what replaced it is said, for a reply held for it");
        assert_eq!(shown(player.playing()), (Some(tracks[1].id), Duration::ZERO, false));
        assert!(!player.on_its_way(tracks[0].id) && player.on_its_way(tracks[1].id));
        assert_eq!(player.waited_for_output(tracks[0].id), None);
        for _ in 0..20 {
            assert_eq!(player.tick(|_| "track".to_owned()), Vec::new());
        }
        assert_eq!(stand_in.opened(), 0);
        player.stop();
        assert_eq!(player.playing(), Playing::default());
        assert!(!player.waiting_for_output() && !player.busy() && !player.on_its_way(tracks[1].id));
        // Stopped, nothing is opened when the output runs.
        stand_in.set_runs(true);
        assert_eq!(player.tick(|_| "track".to_owned()), Vec::new());
        assert_eq!(stand_in.opened(), 0);
    }

    /// Once the sound output runs, it is opened and the last track asked for plays, from the
    /// place asked for, paused if it was paused meanwhile; then it goes on as any track does.
    #[test]
    fn once_the_sound_output_runs_the_last_track_asked_for_plays_from_its_place() {
        let (stand_in, mut player, tracks, _folder) = stand_in_player(&["One", "Two"]);
        player.play_fading(&tracks[0], Duration::ZERO, |_| {}).unwrap();
        player.play_fading(&tracks[1], Duration::ZERO, |_| {}).unwrap();
        player.seek(&tracks[1], Duration::from_secs(1));
        player.toggle_pause();
        // A place asked for is taken once the track's length has been read (in a moment).
        wait_for_length(&player);
        stand_in.set_runs(true);
        assert_eq!(player.tick(|_| "track".to_owned()), Vec::new());
        assert_eq!(stand_in.opened(), 1);
        assert!(!player.waiting_for_output());
        assert_eq!(player.look_again(), None);
        let playing = player.playing();
        assert_eq!(
            (playing.track, playing.position, playing.paused),
            (Some(tracks[1].id), Duration::from_secs(1), true)
        );
        // Paused, nothing is heard yet.
        let events = tick_until(&mut player, |player, _| {
            stand_in.play();
            player.asked.as_ref().is_some_and(|asked| asked.stream.ready())
        });
        assert_eq!(events, Vec::new());
        stand_in.play();
        assert_eq!(player.outcome(tracks[1].id), None);
        player.toggle_pause();
        let events = tick_until(&mut player, |_, events| {
            stand_in.play();
            !events.is_empty()
        });
        assert!(
            matches!(events.as_slice(), [Event::Began { track, fresh: true, followed: false, .. }] if *track == tracks[1].id),
            "{events:?}"
        );
        assert_eq!(player.outcome(tracks[1].id), Some(Ok(())));
        assert!(player.playing().position > Duration::from_secs(1), "{:?}", player.playing());
        // Opened once: the next track asked for plays at once.
        player.play_fading(&tracks[0], Duration::ZERO, |_| {}).unwrap();
        assert!(!player.waiting_for_output());
        assert_eq!(stand_in.opened(), 1);
        player.stop();
    }

    /// An output that runs once looked at is opened at once, as before (off a Mac, every time);
    /// one that can't be opened once it runs says so as a track that can't be played does.
    #[test]
    fn an_output_that_runs_is_opened_at_once_and_one_that_cant_be_opened_says_so() {
        let (stand_in, mut player, tracks, _folder) = stand_in_player(&["One"]);
        stand_in.set_runs(true);
        player.play_fading(&tracks[0], Duration::ZERO, |_| {}).unwrap();
        assert_eq!(stand_in.opened(), 1);
        assert!(!player.waiting_for_output() && player.on_its_way(tracks[0].id));
        let (stand_in, mut player, tracks, _folder) = stand_in_player(&["One"]);
        stand_in.refuses.store(true, Ordering::Relaxed);
        player.play_fading(&tracks[0], Duration::ZERO, |_| {}).unwrap();
        stand_in.set_runs(true);
        let events = player.tick(|_| "track".to_owned());
        assert!(
            matches!(events.as_slice(), [Event::Failed { track, lined_up: false, problem }]
                if *track == tracks[0].id && problem.contains("the stand-in output refuses")),
            "{events:?}"
        );
        assert!(matches!(player.outcome(tracks[0].id), Some(Err(_))));
        assert!(!player.waiting_for_output() && !player.on_its_way(tracks[0].id));
        assert_eq!(player.playing(), Playing::default());
    }

    /// The TV or the mixer is switched off as a track plays, and on again: the track holds its
    /// place, one notice says why after a moment, and goes by itself once there is an output. A
    /// track asked for meanwhile waits, says so, and is heard then.
    #[test]
    fn a_track_holds_its_place_while_there_is_no_sound_output_and_the_notice_goes_by_itself() {
        let (stand_in, mut player, tracks, _folder) = stand_in_player(&["One", "Two"]);
        stand_in.set_runs(true);
        player.play_fading(&tracks[0], Duration::ZERO, |_| {}).unwrap();
        tick_until(&mut player, |_, events| {
            stand_in.play();
            !events.is_empty()
        });
        // Just gone (a change of output takes a moment): nothing is said.
        stand_in.set_gone(Some(Duration::from_millis(100)));
        let at = player.playing().position;
        assert_eq!(player.tick(|_| "track".to_owned()), Vec::new());
        assert!(!player.waiting_for_output());
        stand_in.set_gone(Some(SAY_NO_OUTPUT_AFTER));
        let events = player.tick(|_| "track".to_owned());
        let [Event::NoOutput { problem }] = events.as_slice() else { panic!("{events:?}") };
        assert!(player.waiting_for_output());
        for _ in 0..50 {
            stand_in.play_unheard();
            assert_eq!(player.tick(|_| "track".to_owned()), Vec::new(), "said once");
        }
        assert_eq!(player.playing().position, at, "the place is held");
        // Paused, it asks for no output; played on, it does.
        player.toggle_pause();
        assert_eq!(player.tick(|_| "track".to_owned()), [Event::OutputBack { problem: problem.clone() }]);
        player.toggle_pause();
        assert_eq!(player.tick(|_| "track".to_owned()), [Event::NoOutput { problem: problem.clone() }]);
        // It turns out that only keys are on displays, and then that a fill is: said each time.
        assert!(!player.waiting_for_a_fill());
        stand_in.withheld.store(true, Ordering::Relaxed);
        assert!(player.waiting_for_a_fill() && player.waiting_for_output());
        let told = player.tick(|_| "track".to_owned());
        let [Event::OutputBack { problem: before }, Event::NoOutput { problem: only_keys }] = told.as_slice() else {
            panic!("{told:?}")
        };
        assert_eq!(before, problem);
        assert!(only_keys.starts_with("Only keys are on displays"), "{only_keys}");
        assert_eq!(player.tick(|_| "track".to_owned()), [], "said once");
        stand_in.withheld.store(false, Ordering::Relaxed);
        let back = [Event::OutputBack { problem: only_keys.clone() }, Event::NoOutput { problem: problem.clone() }];
        assert_eq!(player.tick(|_| "track".to_owned()), back);
        // Many tracks asked for meanwhile: each is taken, none is refused, and the last waits.
        for turn in 0..100 {
            player.play_fading(&tracks[turn % 2], Duration::ZERO, |_| {}).unwrap();
            stand_in.play_unheard();
            assert_eq!(player.tick(|_| "track".to_owned()), Vec::new());
        }
        assert_eq!(player.outcome(tracks[1].id), None);
        assert!(player.waited_for_output(tracks[1].id).is_some());
        assert_eq!(player.waited_for_output(tracks[0].id), None);
        stand_in.set_gone(None);
        let events = tick_until(&mut player, |_, events| {
            stand_in.play();
            events.iter().any(|event| matches!(event, Event::Began { .. }))
        });
        assert!(events.contains(&Event::OutputBack { problem: problem.clone() }), "{events:?}");
        assert!(events.iter().any(|event| matches!(event, Event::Began { track, .. } if *track == tracks[1].id)));
        assert_eq!(player.outcome(tracks[1].id), Some(Ok(())));
        player.stop();
    }

    /// While a track waits for the sound output, its length is read from its file, so a place
    /// past its end is refused as for a track that plays (`seek_to`); one asked for before the
    /// length was known is brought back to just before the end when the output starts, rather
    /// than the track failing as one that "could not be played from that place".
    #[test]
    fn a_place_past_the_end_of_a_waiting_track_is_refused_or_brought_back() {
        let (stand_in, mut player, tracks, _folder) = stand_in_player(&["One"]);
        player.play_fading(&tracks[0], Duration::ZERO, |_| {}).unwrap();
        assert!(player.waiting_for_output());
        assert_eq!(wait_for_length(&player), Some(Duration::from_secs(3)), "read while it waits");
        let playing = player.playing();
        assert_eq!(
            seek_to("99:00", playing.position, playing.length),
            Err("The track is 0:03 long; 99:00 is past its end.".to_owned())
        );
        // A place taken before the length was known (a window's seek doesn't refuse).
        player.seek(&tracks[0], Duration::from_secs(99 * 60));
        stand_in.set_runs(true);
        let events = tick_until(&mut player, |player, events| {
            stand_in.play();
            !events.is_empty() || player.outcome(tracks[0].id).is_some()
        });
        assert!(!events.iter().any(|event| matches!(event, Event::Failed { .. })), "{events:?}");
        assert_eq!(player.outcome(tracks[0].id), Some(Ok(())));
        player.stop();
    }

    /// A track asked for in the moment the sound output starts, before the track it opened
    /// with has been heard, begins at once: there is nothing to crossfade from, so it isn't
    /// faded in from silence over the crossfade.
    #[test]
    fn a_track_asked_for_before_anything_is_heard_is_not_faded_in_from_silence() {
        let (stand_in, mut player, tracks, _folder) = stand_in_player_at(&[("Quiet", 0), ("Half", 16_384)]);
        player.play_fading(&tracks[0], Duration::ZERO, |_| {}).unwrap();
        stand_in.set_runs(true);
        assert_eq!(player.tick(|_| "track".to_owned()), Vec::new());
        assert_eq!(stand_in.opened(), 1);
        // The window shows the first track playing, so `Next` passes the crossfade.
        assert_eq!(player.playing().track, Some(tracks[0].id));
        player.play_fading(&tracks[1], Duration::from_secs(2), |_| {}).unwrap();
        let mut heard = Vec::new();
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(5) {
            heard.extend(stand_in.take(deck::BLOCK * 2));
            let _ = player.tick(|_| "track".to_owned());
            if heard.iter().position(|sample| *sample != 0.0).is_some_and(|at| heard.len() > at + 4000) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let at = heard.iter().position(|sample| *sample != 0.0).expect("the second track is heard");
        // Past the moment's fade that keeps a start from clicking (10 ms, 480 frames) and a block,
        // it is at its own level, not still rising over two seconds.
        let settled = &heard[at + 2 * (480 + deck::BLOCK)..at + 4000];
        assert!(settled.iter().all(|sample| (sample - 0.5).abs() < 0.01), "{:?}", &settled[..8]);
        player.stop();
    }
}
