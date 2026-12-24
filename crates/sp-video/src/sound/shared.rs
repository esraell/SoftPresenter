//! The sound output on Linux: one opening of the sound card, shared by every [`Output`].
//!
//! A card reached through ALSA alone (a Raspberry Pi's HDMI, with no sound server) takes one
//! opening at a time: a second output failed ("Device or resource busy"), and its video, or the
//! NDI source's sound, played silent for as long as the first was held. So each `Output` is a
//! part ([`Part`]) of the one opening ([`Shared`]), which a thread of its own holds while any is
//! held ([`hold`]).
//!
//! On a box with no window system (a SoftPresenter Room box) that is, by its ALSA name, the card
//! of the display the sound follows ([`card`]); anywhere else ALSA's default, through cpal,
//! which with a sound server is the server's, and it moves what plays by itself.
//!
//! The thread opens the card again when it breaks, moves to another when the display the sound
//! follows changes, and while no card opens takes the sound in its place at the pace it would
//! have been played (`Kept::keep_up`), as the keeper on a Mac and on Windows does. Not as there:
//! where ALSA's default can't be opened, no other card is tried in its place, and without a sound
//! server a default changed in ALSA's settings is not followed while an output is held.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use super::{
    Broken, FORM_WITHOUT_OUTPUT, Form, GONE_LOOKS, Gone, Heard, HeardNow, Hold, KEEPER_LOOKS, KEEPER_STANDS_IN, Kept,
    OPENED_AGAIN_APART, OPENED_AGAIN_MOST, Output, RATE, ROOM_BUFFER, Reader, SAID_APART, Stops, Tap, card,
    catch_panic, gone_for, let_go, say, set_gone, wait_after,
};

/// Told of this many errors while they kept coming, look after look, an output is broken: its
/// thread tells of the same one without end. Fewer, followed by a look with none, are errors it
/// went on from by itself (a write the card took only part of), and the output is left as it is.
///
/// The sound library's thread waits for the sound card with `poll`, and when the card ran dry
/// while it waited (the program held up for a moment, a busy computer) `poll` answers with an
/// error from then on, at once, every time: the library tells of each and asks again, never
/// putting the card right, so the thread takes a whole processor until the output is closed, and
/// nothing is heard. Seen on a Raspberry Pi 4 and 5, where one stop of the program for 1.5 s
/// brought it on every time.
pub(super) const BROKEN_TOLD: u32 = 3;

/// How long the sound library's thread is made to rest each time it tells of an error: it
/// may tell of the same one without end, as fast as it can, until the output is opened again.
const BROKEN_RESTS: Duration = Duration::from_millis(20);

/// How long an output that is to move is tried once a second (see [`keep`]).
const MOVES_WITHIN: Duration = Duration::from_secs(10);

/// How often the computer's sound cards are looked at while none is open.
const CARDS_LOOKS: Duration = Duration::from_millis(500);

/// Opens an output: a part of the one opening the app holds, opened now if none is held. With no
/// card that opens it is no error (see [`Output::gone`]), nor with only keys on displays, when no
/// card is wanted ([`withheld`]): what plays is heard once a fill is on one.
pub(super) fn open() -> Result<Output, String> {
    let shared = Shared::now()?;
    let Form { channels, rate } = shared.form;
    let (mixer, mixed) = rodio::mixer::mixer(channels, rate);
    let alive = Arc::new(AtomicBool::new(true));
    shared.mixer.add(Part { mixed, alive: alive.clone(), channels, rate });
    let (gone, heard) = (shared.gone.clone(), shared.heard.clone());
    Ok(Output { _hold: Box::new(Held { _shared: shared, alive }), mixer, rate, gone, heard })
}

/// Whether no card is wanted now: only keys are on displays.
pub(super) fn withheld() -> bool {
    by_name() && card::route().0.device().is_none()
}

/// Whether cards are opened by name (a Room box).
fn by_name() -> bool {
    crate::room::planes_lent() || card::told()
}

/// What an [`Output`] holds: its share of the opening. Its part of it ends as this is dropped.
struct Held {
    _shared: Arc<Shared>,
    alive: Arc<AtomicBool>,
}

impl Drop for Held {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::Relaxed);
    }
}

/// The one opening of the sound card, held by a thread of its own while any [`Output`] holds
/// this.
struct Shared {
    mixer: rodio::mixer::Mixer,
    form: Form,
    gone: Gone,
    heard: HeardNow,
    /// Dropped, the thread lets the card go and ends.
    _hold: Hold,
}

impl Shared {
    /// The opening held now, or a new one.
    fn now() -> Result<Arc<Shared>, String> {
        static ONE: Mutex<Weak<Shared>> = Mutex::new(Weak::new());
        let mut one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(shared) = one.upgrade() {
            return Ok(shared);
        }
        let shared = Arc::new(Shared::open()?);
        *one = Arc::downgrade(&shared);
        Ok(shared)
    }

    fn open() -> Result<Shared, String> {
        let (tell, answer) = std::sync::mpsc::sync_channel(1);
        let (hold, held) = std::sync::mpsc::sync_channel::<()>(0);
        let (gone, heard) = (Gone::default(), HeardNow::default());
        let (theirs, says) = (gone.clone(), heard.clone());
        let keeper = std::thread::Builder::new()
            .name("sound-output".to_owned())
            .spawn(move || {
                if by_name() {
                    hold_by_name(&tell, &held, &theirs, &says);
                } else {
                    hold_default(&tell, &held, &theirs, &says);
                }
            })
            .map_err(|problem| format!("could not start the sound output's thread: {problem}"))?;
        let (mixer, form) = answer.recv().map_err(|_| "the sound output's thread ended".to_owned())?;
        let hold = Hold { end: Some(hold), keeper: keeper.thread().clone() };
        Ok(Shared { mixer, form, gone, heard, _hold: hold })
    }
}

const ONLY_KEYS: &str = "only keys are on displays, and a key's display never carries the sound";

/// The mixer to play into, and its form.
type Answer = (rodio::mixer::Mixer, Form);

/// A card open and ready: what plays on it is given once it is known in what form.
struct Ready<S> {
    form: Form,
    name: String,
    play: Box<dyn FnOnce(Reader) -> Result<S, String>>,
}

/// ALSA's default through cpal, kept until the opening is let go (`held`).
fn hold_default(tell: &SyncSender<Answer>, held: &Receiver<()>, gone: &Gone, heard: &HeardNow) {
    let broken = Broken::default();
    let open = |_: Option<Form>| -> Result<Ready<rodio::OutputStream>, String> {
        let stream = default_stream(&broken)?;
        let config = stream.config();
        let form = Form { channels: config.channel_count(), rate: config.sample_rate() };
        let play = Box::new(move |what: Reader| {
            stream.mixer().add(what);
            Ok(stream)
        });
        Ok(Ready { form, name: "ALSA's default".to_owned(), play })
    };
    hold(tell, held, (gone, heard), &broken, speakers_silent(), || None, open);
}

/// The card of the display the sound follows, or ALSA's default, opened by its name at the mix's
/// rate with a buffer of [`ROOM_BUFFER`] ([`card::Card`]), and kept until the opening is let go
/// (`held`): opened again when it breaks, and moved to another card when the display it follows
/// changes (see [`keep`]).
fn hold_by_name(tell: &SyncSender<Answer>, held: &Receiver<()>, gone: &Gone, heard: &HeardNow) {
    let broken = Broken::default();
    let opened_for = std::cell::Cell::new(card::route().1);
    // What it will be on any card that takes the buffer asked for, until one says otherwise.
    heard.set(Some(Heard::of_buffer(ROOM_BUFFER, RATE)));
    let moved = || {
        let (route, now) = card::route();
        (now != opened_for.get()).then(|| format!("to {}", route.device_words()))
    };
    let open = |form: Option<Form>| -> Result<Ready<card::Playing>, String> {
        card::note_open(None);
        let (route, now) = card::route();
        opened_for.set(now);
        let device = route.device().ok_or(ONLY_KEYS)?;
        let card = card::Card::open(&device, form.map_or(RATE, |form| form.rate), ROOM_BUFFER)?;
        let (device, channels, rate) = (card.device.clone(), card.channels, card.rate);
        if let Some(form) = form
            && form != (Form { channels, rate })
        {
            return Err(format!(
                "{device} would play at {rate} Hz with {channels} channels, not {} Hz with {}",
                form.rate, form.channels
            ));
        }
        let (buffer, period) = (card.buffer, card.period);
        let (broken, heard) = (broken.clone(), heard.clone());
        let name = format!("{device}, {buffer} frames taken {period} at a time");
        let play = Box::new(move |what: Reader| {
            let playing = card.play(what, broken)?;
            heard.set(Some(Heard::of(buffer, period, rate)));
            card::note_open(Some((device, rate, channels)));
            Ok(playing)
        });
        Ok(Ready { form: Form { channels, rate }, name, play })
    };
    hold(tell, held, (gone, heard), &broken, speakers_silent(), moved, open);
    card::note_open(None);
}

/// Why the output is to be opened at once: what `moved` says, or, while there is none (`gone`), a
/// sound card that was plugged in, by the ids `cards` gives. A card pulled out and put back a
/// minute later would else be tried only when the wait since the last try is over, up to
/// [`OPENED_AGAIN_MOST`]. Nothing is looked at while an output is open.
fn moved_or_plugged_in(
    mut moved: impl FnMut() -> Option<String>,
    gone: Gone,
    mut cards: impl FnMut() -> Vec<String>,
) -> impl FnMut() -> Option<String> {
    let mut before = None::<(Instant, Vec<String>)>;
    move || {
        let moving = moved();
        if gone_for(&gone).is_none() {
            before = None;
            return moving;
        }
        if before.as_ref().is_some_and(|(looked, _)| looked.elapsed() < CARDS_LOOKS) {
            return moving;
        }
        let now = cards();
        let came = before.as_ref().is_some_and(|(_, had)| now.iter().any(|card| !had.contains(card)));
        before = Some((Instant::now(), now));
        moving.or_else(|| came.then(|| "to a sound card that was plugged in".to_owned()))
    }
}

/// Opens the card with `open`, tells what to play into, and looks after it until the opening is
/// let go (`held`). `open` is given the form of what plays, once that is settled. `gone` is told
/// when there is none, and `heard` says how long after a card takes sound it is heard.
fn hold<S>(
    tell: &SyncSender<Answer>,
    held: &Receiver<()>,
    (gone, heard): (&Gone, &HeardNow),
    broken: &Broken,
    silent: bool,
    moved: impl FnMut() -> Option<String>,
    mut open: impl FnMut(Option<Form>) -> Result<Ready<S>, String>,
) -> u32 {
    let first = catch_panic(|| open(None));
    let form = first.as_ref().map_or(FORM_WITHOUT_OUTPUT, |ready| ready.form);
    let (mixer, mixed) = rodio::mixer::mixer(form.channels, form.rate);
    let kept = Kept::new(Tap::new(mixed, form.channels, form.rate, silent), form.channels, form.rate);
    let stream = first.and_then(|Ready { name, play, .. }| Ok((play(kept.next_reader())?, name)));
    let stream = match stream {
        Ok((stream, name)) => {
            say_opened(&format!("{name}, {} Hz, {} channels", form.rate, form.channels));
            Some(stream)
        }
        Err(problem) => {
            kept.nobody_reads();
            set_gone(gone, true);
            say(&format!("no sound output could be opened, so nothing is heard until one can: {problem}"));
            None
        }
    };
    if tell.send((mixer, form)).is_err() {
        return 0;
    }
    // A stream that finds it had stopped wakes it.
    let _ = kept.turn.keeper.set(std::thread::current());
    // With no card, sound is taken as far ahead as the card would have taken it: a video's pictures
    // reckon with that ([`Output::heard_after`]).
    let lead = || heard.get().map_or(Duration::ZERO, |heard| heard.block);
    let mut stops = Stops::default();
    let (mut chunks, mut took) = (0, Instant::now());
    let stands_in = |stands: Stands| {
        match stands {
            Stands::Beside => {
                if let Some(missed) = kept.stand_in() {
                    stops.say(missed);
                }
                let taken = kept.turn.chunks.load(Ordering::Relaxed);
                if taken != chunks || kept.turn.offered.load(Ordering::Relaxed) != 0 {
                    (chunks, took) = (taken, Instant::now());
                } else if took.elapsed() >= KEEPER_LOOKS * GONE_LOOKS {
                    kept.stands_still(taken);
                }
            }
            Stands::Closed => {
                kept.nobody_reads();
                set_gone(gone, true);
                kept.keep_up_ahead(lead());
            }
            Stands::Alone => {
                kept.keep_up_ahead(lead());
            }
        }
        kept.turn.offered.load(Ordering::Relaxed) != 0
    };
    let cards = || card::card_ids(&std::fs::read_to_string("/proc/asound/cards").unwrap_or_default());
    keep(stream, held, broken, moved_or_plugged_in(moved, gone.clone(), cards), stands_in, || {
        let ready = catch_panic(|| open(Some(form)))?;
        let opened = ready.form;
        let reader = kept.next_reader();
        let id = reader.id;
        let stream = (ready.play)(reader)?;
        // What the room missed is let go before anything is heard again. The card fills its buffer
        // at once as it starts, and has the sound from the very frame it plays when that is due.
        let missed = kept.offer(id, lead());
        set_gone(gone, false);
        if opened != form {
            say(&format!(
                "the sound output was opened at {} Hz with {} channels: what plays at {} Hz with {} is converted",
                opened.rate, opened.channels, form.rate, form.channels
            ));
        }
        Ok((stream, missed))
    })
}

/// The default output, with the system's usual buffer. An error the stream's thread tells of is
/// kept in `broken` for [`keep`], and not written out once for every time it is told.
fn default_stream(broken: &Broken) -> Result<rodio::OutputStream, String> {
    let told = broken.clone();
    let builder = rodio::OutputStreamBuilder::from_default_device()
        .map_err(|problem| problem.to_string())?
        .with_error_callback(move |problem| {
            if let Ok(mut told) = told.try_lock() {
                told.first.get_or_insert_with(|| problem.to_string());
                told.times += 1;
            }
            std::thread::sleep(BROKEN_RESTS);
        });
    let mut stream = builder.open_stream_or_fallback().map_err(|problem| problem.to_string())?;
    stream.log_on_drop(false);
    Ok(stream)
}

/// A test copy (`SOFTPRESENTER_QUIET`) is never heard in the room.
fn speakers_silent() -> bool {
    std::env::var_os("SOFTPRESENTER_QUIET").is_some()
}

/// Says how a card was opened, once for each way it is (a video that starts opens it again when
/// nothing else held it).
fn say_opened(how: &str) {
    static SAID: Mutex<String> = Mutex::new(String::new());
    let mut said = SAID.lock().unwrap_or_else(PoisonError::into_inner);
    if *said != how {
        how.clone_into(&mut said);
        say(&format!("sound output opened: {how}"));
    }
}

/// One [`Output`]'s part of the shared opening: what its mixer plays, until the output is let
/// go. (Its mixer gives nothing while nothing plays in it, which would end it: silence then.)
struct Part {
    mixed: rodio::mixer::MixerSource,
    alive: Arc<AtomicBool>,
    channels: u16,
    rate: u32,
}

impl Iterator for Part {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if !self.alive.load(Ordering::Relaxed) {
            return None;
        }
        Some(self.mixed.next().unwrap_or(0.0))
    }
}

impl rodio::Source for Part {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> rodio::ChannelCount {
        self.channels
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// What an output's keeper is asked to see to, as it stands ([`keep`]).
#[derive(Clone, Copy)]
enum Stands {
    /// A stream is open: only what it missed, or doesn't take yet, is the keeper's.
    Beside,
    /// One was closed just now.
    Closed,
    /// There is none: the keeper takes the sound in its place.
    Alone,
}

/// Keeps an output's stream open until the output is let go (`held` loses its other end),
/// and opens it again when its thread told of an error, or at once when `moved` says why it
/// is to play somewhere else now (the display the sound follows changed): the stream it has is
/// closed first, a sound card being open to one at a time, and what played goes on through the
/// new one (`open` gives it, and how long the sound had stopped). One that cannot be opened is
/// tried again less and less often ([`wait_after`]). `stands_in` sees to the sound at each round
/// ([`Stands`]), and says whether it is to be asked again soon. Gives how many times it opened one.
fn keep<S>(
    mut stream: Option<S>,
    held: &Receiver<()>,
    broken: &Broken,
    mut moved: impl FnMut() -> Option<String>,
    mut stands_in: impl FnMut(Stands) -> bool,
    mut open: impl FnMut() -> Result<(S, Duration), String>,
) -> u32 {
    let (mut opened, mut said) = (0, stream.is_none());
    // Errors told by the look before, short of a broken output yet, and when one it went on
    // from was last written out.
    let (mut seen, mut went_on_said) = (0, None::<Instant>);
    // Openings that worked since the last written out, and when that was.
    let (mut unsaid, mut opened_said) = (0, None::<Instant>);
    // When it may be opened again, and the wait after the opening before.
    let mut apart = OPENED_AGAIN_APART;
    let mut next = Instant::now() + if stream.is_none() { apart } else { Duration::ZERO };
    // It was to move, and until then is tried once a second, however long none opened before: a
    // display that is back may let its card be opened only a moment later.
    let mut moved_until = None::<Instant>;
    let mut looked = Instant::now();
    loop {
        let soon = stream.is_none() || stands_in(Stands::Beside);
        let wait = KEEPER_LOOKS.saturating_sub(looked.elapsed());
        std::thread::park_timeout(if soon { wait.min(KEEPER_STANDS_IN) } else { wait });
        if let_go(held) {
            return opened;
        }
        if stream.is_none() {
            stands_in(Stands::Alone);
        } else if looked.elapsed() < KEEPER_LOOKS {
            // Not a look yet at how the stream does: its errors are counted from one to the next.
            continue;
        }
        looked = Instant::now();
        let told = || broken.lock().unwrap_or_else(PoisonError::into_inner);
        let times = told().times;
        let moving = moved();
        if moving.is_none() && stream.is_some() && times < BROKEN_TOLD {
            // Still coming, they are counted on: a thread telling of the same one without end,
            // held up itself, may tell of fewer than that in one look.
            if times > seen {
                seen = times;
                continue;
            }
            seen = 0;
            let what = std::mem::take(&mut *told()).first;
            if let Some(what) = what
                && went_on_said.is_none_or(|said| said.elapsed() >= SAID_APART)
            {
                went_on_said = Some(Instant::now());
                say(&format!("the sound output told of an error and went on: {what}"));
            }
            continue;
        }
        // Closed first, which ends its thread: nothing more is told of it after this.
        if let Some(stream) = stream.take() {
            drop(stream);
            stands_in(Stands::Closed);
        }
        if moving.is_none() && Instant::now() < next {
            continue;
        }
        let why = std::mem::take(&mut *told()).first;
        seen = 0;
        if moving.is_some() {
            moved_until = Some(Instant::now() + MOVES_WITHIN);
        }
        let worked = match open() {
            Ok((new, missed)) => {
                stream = Some(new);
                opened += 1;
                let was_said = std::mem::take(&mut said);
                let missed = missed.as_millis();
                if let Some(moving) = &moving {
                    say(&format!("the sound output was moved {moving}, {missed} ms after the last sound"));
                } else if was_said || opened_said.is_none_or(|at| at.elapsed() >= SAID_APART) {
                    let why = why.map_or_else(String::new, |why| format!(" ({why})"));
                    let more = match unsaid {
                        0 => String::new(),
                        more => format!("; {more} times more since the last line"),
                    };
                    say(&format!("the sound output was opened again{why}, {missed} ms after the last sound{more}"));
                    (unsaid, opened_said) = (0, Some(Instant::now()));
                } else {
                    unsaid += 1;
                }
                true
            }
            Err(problem) => {
                // A move is always said: it is what somebody just asked for.
                if !std::mem::replace(&mut said, true) || moving.is_some() {
                    say(&match &moving {
                        Some(moving) => format!("the sound output could not be moved {moving} yet: {problem}"),
                        None => {
                            let why = why.unwrap_or_default();
                            format!(
                                "the sound output stopped working ({why}) and could not be opened again yet: {problem}"
                            )
                        }
                    });
                }
                false
            }
        };
        // Counted from the end of this opening, however long it took (every output tried in turn).
        let moves = moved_until.is_some_and(|until| Instant::now() < until);
        apart = if moves { OPENED_AGAIN_APART } else { wait_after(apart, worked, OPENED_AGAIN_MOST) };
        next = Instant::now() + apart;
    }
}

/// Gives the thread it is called on, the sound card's, its turn ahead of the app's other
/// threads (nice -11), once: it needs a processor for a moment every few milliseconds, and
/// waits no longer than its card's buffer lasts (46 ms in the room). At the usual priority,
/// on a Raspberry Pi 4 painting a screen for NDI on all four processors, it waited 60 to
/// 105 ms 133 times in 6 minutes: the card ran dry 100 times, and the output had to be opened
/// again 4 to 9 times. Given this from outside, 8 rounds of the same: at most 30 ms, never
/// dry. Where the system does not allow it (an app not run by root, as on a desktop), it is
/// left as it was, silently.
pub(super) fn ahead_of_the_rest() {
    thread_local! {
        static ASKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if !ASKED.replace(true) {
        let _ = rustix::process::setpriority_process(Some(rustix::thread::gettid()), -11);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::sync_channel;

    use super::super::tests::{Counted, plays_into_the_mix, until};
    use super::super::{BEGINS_WITHIN, STOPPED, Told, gone_for};
    use super::*;

    /// The sound thread's endless error on Linux: the card that told of one is closed and
    /// opened again, not again within a second however soon it breaks again, and its keeper
    /// ends when the output is let go.
    #[test]
    fn a_card_that_broke_is_closed_and_opened_again() {
        struct Stream(Arc<Mutex<Vec<&'static str>>>);
        impl Drop for Stream {
            fn drop(&mut self) {
                self.0.lock().unwrap().push("closed");
            }
        }
        let seen = Arc::new(Mutex::new(Vec::new()));
        let openings = Arc::new(Mutex::new(Vec::new()));
        let broken = Broken::default();
        let (hold, held) = std::sync::mpsc::sync_channel::<()>(0);
        let keeper = std::thread::spawn({
            let (seen, openings, broken) = (seen.clone(), openings.clone(), broken.clone());
            move || {
                keep(
                    Some(Stream(seen.clone())),
                    &held,
                    &broken,
                    || None,
                    |_| false,
                    || {
                        seen.lock().unwrap().push("opened");
                        openings.lock().unwrap().push(Instant::now());
                        Ok((Stream(seen.clone()), Duration::ZERO))
                    },
                )
            }
        });
        // Nothing told: nothing is opened.
        std::thread::sleep(KEEPER_LOOKS * 3);
        assert!(seen.lock().unwrap().is_empty());
        // Told of one error, which it went on from: left as it is, once a look has told of no more.
        *broken.lock().unwrap() = Told { first: Some("a short write".to_owned()), times: 1 };
        let asked = Instant::now();
        while broken.lock().unwrap().times > 0 && asked.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(seen.lock().unwrap().is_empty() && broken.lock().unwrap().times == 0);
        // Told of an error over and over, as the library's thread does.
        *broken.lock().unwrap() = Told { first: Some("poll said no".to_owned()), times: 5 };
        let asked = Instant::now();
        while seen.lock().unwrap().len() < 2 && asked.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(*seen.lock().unwrap(), ["closed", "opened"], "the old one closed before the new is opened");
        assert!(broken.lock().unwrap().first.is_none(), "what was told is taken");
        // One that breaks again at once is opened again, but not before a second has passed.
        *broken.lock().unwrap() = Told { first: Some("again".to_owned()), times: 5 };
        let asked = Instant::now();
        while openings.lock().unwrap().len() < 2 && asked.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(10));
        }
        let openings = openings.lock().unwrap().clone();
        assert_eq!(openings.len(), 2, "opened again");
        assert!(openings[1] - openings[0] >= OPENED_AGAIN_APART, "{:?} apart", openings[1] - openings[0]);
        drop(hold);
        assert_eq!(keeper.join().unwrap(), 2);
        assert_eq!(seen.lock().unwrap().last(), Some(&"closed"), "let go, the stream is closed");
    }

    /// The display the sound follows changed: the output is closed and opened again on the
    /// new card at once, within a second of the last opening too, and once for each change.
    #[test]
    fn a_sound_output_moves_at_once_when_the_display_it_follows_changes() {
        struct Stream(&'static str, Arc<Mutex<Vec<String>>>);
        impl Drop for Stream {
            fn drop(&mut self) {
                self.1.lock().unwrap().push(format!("closed {}", self.0));
            }
        }
        let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let way = Arc::new(Mutex::new((0u64, "vc4hdmi0")));
        let broken = Broken::default();
        let (hold, held) = std::sync::mpsc::sync_channel::<()>(0);
        let keeper = std::thread::spawn({
            let (seen, way, broken) = (seen.clone(), way.clone(), broken.clone());
            move || {
                let mut known = 0;
                let asked = way.clone();
                keep(
                    Some(Stream("vc4hdmi0", seen.clone())),
                    &held,
                    &broken,
                    move || {
                        let (now, card) = *asked.lock().unwrap();
                        (now != known).then(|| {
                            known = now;
                            format!("to {card}")
                        })
                    },
                    |_| false,
                    || {
                        let card = way.lock().unwrap().1;
                        seen.lock().unwrap().push(format!("opened {card}"));
                        Ok((Stream(card, seen.clone()), Duration::ZERO))
                    },
                )
            }
        });
        let wait_for = |count: usize| {
            let asked = Instant::now();
            while seen.lock().unwrap().len() < count && asked.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        std::thread::sleep(KEEPER_LOOKS * 3);
        assert!(seen.lock().unwrap().is_empty(), "nothing moved, nothing opened");
        *way.lock().unwrap() = (1, "vc4hdmi1");
        wait_for(2);
        assert_eq!(*seen.lock().unwrap(), ["closed vc4hdmi0", "opened vc4hdmi1"], "the old one closed first");
        // Moved straight back: at once, though it is less than a second since the last opening.
        let asked = Instant::now();
        *way.lock().unwrap() = (2, "vc4hdmi0");
        wait_for(4);
        assert!(asked.elapsed() < OPENED_AGAIN_APART, "moved after {:?}", asked.elapsed());
        assert_eq!(seen.lock().unwrap()[2..], ["closed vc4hdmi1", "opened vc4hdmi0"]);
        std::thread::sleep(KEEPER_LOOKS * 3);
        assert_eq!(seen.lock().unwrap().len(), 4, "once for each change");
        drop(hold);
        assert_eq!(keeper.join().unwrap(), 2);
        assert_eq!(seen.lock().unwrap().last().map(String::as_str), Some("closed vc4hdmi0"));
    }

    /// A display was away so long that its card is tried only seldom. It is back, and the card
    /// opens only at the second try: that comes within a few seconds, not half a minute later.
    #[test]
    fn a_card_that_is_back_is_tried_again_soon_however_long_it_was_away() {
        let (tries, back) = (Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicBool::new(false)));
        let (hold, held) = sync_channel::<()>(0);
        let keeper = std::thread::spawn({
            let (tries, back) = (tries.clone(), back.clone());
            move || {
                let mut told = false;
                let moved = {
                    let back = back.clone();
                    move || {
                        (back.load(Ordering::Relaxed) && !std::mem::replace(&mut told, true))
                            .then(|| "to it".to_owned())
                    }
                };
                keep(
                    None::<()>,
                    &held,
                    &Broken::default(),
                    moved,
                    |_| false,
                    move || {
                        let mut tries = tries.lock().unwrap();
                        tries.push(Instant::now());
                        // Tried after 1 s and 2 s while it is away: 4 s would come next.
                        if tries.len() < 4 { Err("no card".to_owned()) } else { Ok(((), Duration::ZERO)) }
                    },
                )
            }
        });
        until("it was tried twice", || tries.lock().unwrap().len() == 2);
        back.store(true, Ordering::Relaxed);
        until("it opened", || tries.lock().unwrap().len() == 4);
        let tries = tries.lock().unwrap().clone();
        assert!(tries[2] - tries[1] < Duration::from_millis(1500), "tried at once: {:?}", tries[2] - tries[1]);
        assert!(tries[3] - tries[2] < Duration::from_secs(3), "and soon again: {:?}", tries[3] - tries[2]);
        drop(hold);
        assert_eq!(keeper.join().unwrap(), 1);
    }

    /// With no output open, a sound card plugged in is a reason to open one at once, one time; the
    /// cards there already, and one pulled out, are none, nor is any while an output is open.
    #[test]
    fn a_card_plugged_in_while_none_is_open_is_opened_at_once() {
        let (gone, cards) = (Gone::default(), Arc::new(Mutex::new(Vec::new())));
        let mut moved = moved_or_plugged_in(|| None, gone.clone(), {
            let cards = cards.clone();
            move || cards.lock().unwrap().clone()
        });
        let mut look = |there: &[&str]| {
            *cards.lock().unwrap() = there.iter().map(|&card| card.to_owned()).collect();
            std::thread::sleep(CARDS_LOOKS);
            moved().is_some()
        };
        assert!(!look(&["PCH"]) && !look(&["PCH", "USB"]), "an output is open");
        set_gone(&gone, true);
        assert!(!look(&["PCH", "USB"]), "there already");
        assert!(!look(&["PCH"]), "pulled out");
        assert!(look(&["PCH", "USB"]), "put back");
        assert!(!look(&["PCH", "USB"]), "one time");
        set_gone(&gone, false);
        assert!(!look(&["PCH"]) && !look(&["PCH", "USB"]), "an output is open again");
    }

    /// No card opens as the first sound is asked for: a video's sound goes by the clock from its
    /// first block on, so its pictures move, a track waits at its beginning, and both are heard
    /// on the card that comes later, the video with its clock though the card takes its first
    /// 43 ms at once.
    #[test]
    fn a_video_begun_with_no_card_goes_by_the_clock_and_is_heard_on_the_card_that_comes() {
        let _plays = plays_into_the_mix();
        let (there, gone) = (Arc::new(AtomicBool::new(false)), Gone::default());
        let (tell, answer) = sync_channel(1);
        let (let_go, held) = sync_channel::<()>(0);
        let (to_card, card) = sync_channel::<(Instant, Vec<f32>)>(1);
        let holder = std::thread::spawn({
            let (there, gone) = (there.clone(), gone.clone());
            move || {
                let open = |form: Option<Form>| {
                    if !there.load(Ordering::Relaxed) {
                        return Err("no card".to_owned());
                    }
                    let to_card = to_card.clone();
                    // Its thread fills its buffer a moment later, and then takes a quarter of it
                    // each time that has been played.
                    let play = Box::new(move |mut what: Reader| -> Result<(), String> {
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_millis(20));
                            let mut take =
                                |frames: u32| -> Vec<f32> { what.by_ref().take(frames as usize * 2).collect() };
                            let starts = Instant::now();
                            let mut plays = take(ROOM_BUFFER);
                            for _ in 0..20 {
                                std::thread::sleep(Duration::from_micros(10_667));
                                plays.extend(take(ROOM_BUFFER / 4));
                            }
                            let _ = to_card.send((starts, plays));
                        });
                        Ok(())
                    });
                    let form = form.expect("settled at the start");
                    Ok(Ready { form, name: "a card".to_owned(), play })
                };
                hold(&tell, &held, (&gone, &HeardNow::default()), &Broken::default(), false, || None, open)
            }
        });
        let (mixer, form) = answer.recv().unwrap();
        assert_eq!(form, FORM_WITHOUT_OUTPUT);
        assert!(gone_for(&gone).is_some());
        let (track, video) = (Counted::new(false), Counted::new(true));
        let (track_at, frame, began) = (track.frame.clone(), video.frame.clone(), video.began.clone());
        mixer.add(track);
        mixer.add(video);
        until("the video begins", || began.lock().unwrap().is_some());
        // The keeper takes the sound up to now, a step at a time, and a video begins with the first
        // sample of a step: its sound is ahead of its clock by that step (10 ms, and never more than
        // BEGINS_WITHIN), from its beginning on. That is seen just after a step; a twentieth of the
        // looks are left out, as a look held up part way sees too much.
        let mut looks = [(); 250].map(|()| {
            std::thread::sleep(Duration::from_millis(4));
            Counted::behind(&frame, &began) * 1000.0
        });
        looks.sort_by(f64::total_cmp);
        let before = looks[looks.len() / 20];
        let most = BEGINS_WITHIN.as_secs_f64() * 1000.0 + 5.0;
        assert!((-most..5.0).contains(&before), "{before:.1} ms after its clock with no card");
        assert_eq!(track_at.load(Ordering::Relaxed), 0, "the track waits");
        there.store(true, Ordering::Relaxed);
        until("the card is taken", || gone_for(&gone).is_none());
        let (starts, plays) = card.recv().unwrap();
        let frames: Vec<[f32; 2]> = plays.as_chunks::<2>().0.to_vec();
        let first = frames.iter().position(|frame| frame[1] > 0.0).expect("something is heard");
        // Past the fade in both are heard as they are. The left is how many frames of the video came
        // before, and how many of the track, which goes on from its beginning with the first heard.
        let past = 1000;
        assert_eq!(frames[first + past][1], 2.0, "both are heard");
        let heard = f64::from(frames[first + past][0]) - past as f64;
        let began = began.lock().unwrap().unwrap();
        let due = (starts - began).as_secs_f64() * f64::from(RATE) + (first + past) as f64;
        let late = (due - heard) / f64::from(RATE) * 1000.0;
        assert!(
            (late - before).abs() < 5.0,
            "the video is heard {late:.1} ms after its clock, from frame {first} on, and was {before:.1} ms with no card"
        );
        assert!(track_at.load(Ordering::Relaxed) > 1000, "the track goes on");
        drop(let_go);
        assert_eq!(holder.join().unwrap(), 1, "opened once");
    }

    /// A card that stops for 200 ms by itself and goes on (a computer held up, a display's sound
    /// asleep): its keeper gives it the sound back, a video's with its clock and a track's from
    /// the frame it stopped at.
    #[test]
    fn a_card_that_stops_and_goes_on_is_heard_again_and_in_step() {
        let _plays = plays_into_the_mix();
        for video in [true, false] {
            let what = if video { "a video" } else { "a track" };
            // A computer too busy to play in time says nothing of this: once more then. It may
            // hold the keeper up unseen too, so what is wrong must be so three times.
            let mut wrong = Vec::new();
            let right = (0..6).any(|_| {
                match heard_after_a_stop(video) {
                    Ok(in_time) => return in_time,
                    Err(problem) => wrong.push(problem),
                }
                assert!(wrong.len() < 3, "{what}: {wrong:?}");
                false
            });
            if !right {
                crate::skipped_in_part("a card that stops and goes on: this computer is too busy to play in time");
            }
        }
    }

    /// Whether what a card plays after a stop is right, or what is wrong with it; false if this
    /// computer held the card up itself.
    fn heard_after_a_stop(video: bool) -> Result<bool, String> {
        const PART: u32 = ROOM_BUFFER / 4;
        let gone = Gone::default();
        let (tell, answer) = sync_channel(1);
        let (let_go, held) = sync_channel::<()>(0);
        // For each part when it is played, and its frames; the first after the stop is told apart.
        type Taken = (Instant, bool, Vec<[f32; 2]>);
        let (to_card, card) = sync_channel::<Option<Vec<Taken>>>(1);
        let holder = std::thread::spawn({
            let gone = gone.clone();
            move || {
                let open = |_: Option<Form>| {
                    let to_card = to_card.clone();
                    let play = Box::new(move |mut what: Reader| -> Result<(), String> {
                        std::thread::spawn(move || {
                            let lasts = Duration::from_secs_f64(f64::from(PART) / f64::from(RATE));
                            let mut due = Instant::now();
                            let (mut parts, mut in_time) = (Vec::new(), true);
                            for part in 0..150 {
                                let stopped = part == 70;
                                if stopped {
                                    std::thread::sleep(STOPPED * 2);
                                    due = Instant::now();
                                }
                                std::thread::sleep(due.saturating_duration_since(Instant::now()));
                                in_time &= due.elapsed() < STOPPED / 4;
                                let samples: Vec<f32> = what.by_ref().take(PART as usize * 2).collect();
                                let frames = samples.as_chunks::<2>().0.to_vec();
                                parts.push((due, stopped, frames));
                                due += lasts;
                            }
                            let _ = to_card.send(in_time.then_some(parts));
                        });
                        Ok(())
                    });
                    let form = Form { channels: 2, rate: RATE };
                    Ok(Ready { form, name: "a card".to_owned(), play })
                };
                hold(&tell, &held, (&gone, &HeardNow::default()), &Broken::default(), false, || None, open)
            }
        });
        let (mixer, _) = answer.recv().unwrap();
        let source = Counted::new(video);
        let began = source.began.clone();
        mixer.add(source);
        let parts = card.recv().unwrap();
        drop(let_go);
        assert_eq!(holder.join().unwrap(), 0, "it was never opened again");
        let Some(parts) = parts else { return Ok(false) };
        let stop = parts.iter().position(|(_, stopped, _)| *stopped).expect("it stopped");
        // The frames heard at their full loudness: when each was played, and its number.
        let heard = |parts: &[Taken]| -> Vec<(Instant, f64)> {
            let at = |(due, _, frames): &Taken| {
                let due = *due;
                let one = move |(n, frame): (usize, &[f32; 2])| {
                    let plays = due + Duration::from_secs_f64(n as f64 / f64::from(RATE));
                    (frame[1] == 1.0).then_some((plays, f64::from(frame[0])))
                };
                frames.iter().enumerate().filter_map(one).collect::<Vec<_>>()
            };
            parts.iter().flat_map(at).collect()
        };
        let (before, after) = (heard(&parts[..stop]), heard(&parts[stop..]));
        let (Some(last), Some(first)) = (before.last(), after.first()) else {
            return Err("nothing was heard before the stop, or nothing after it".to_owned());
        };
        let silent = first.0 - parts[stop].0;
        if silent > Duration::from_millis(100) {
            return Err(format!("silent for {silent:?} after the card went on"));
        }
        if after.windows(2).any(|two| two[1].1 - two[0].1 != 1.0) {
            return Err("some is let go of after it went on".to_owned());
        }
        if video {
            // Against how far it was from its clock before the stop, as the card's first parts set it.
            let began = began.lock().unwrap().unwrap();
            let late = |(plays, frame): &(Instant, f64)| {
                plays.saturating_duration_since(began).as_secs_f64() - frame / f64::from(RATE)
            };
            let step = (late(first) - late(last)) * 1000.0;
            if step.abs() > 10.0 {
                return Err(format!("{step:.1} ms further from its clock than before"));
            }
        } else if (first.1 - last.1).abs() > f64::from(RATE) / 20.0 {
            // It fades in over 10 ms, and nothing more than that and a part may be lost to the ear.
            return Err(format!("it went on {} frames after the last heard", first.1 - last.1));
        }
        Ok(true)
    }
}
