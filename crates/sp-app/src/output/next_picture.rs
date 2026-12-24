//! A screen window's next picture to draw into, asked for on a thread of the window's own.
//!
//! The window system lends a window the few pictures it draws into and takes each back once it
//! has shown it. When it isn't showing the window for a moment, it doesn't take them back, and
//! asking for the next one waits until it does: on a Mac, up to about a second (the graphics
//! library only checks first that the window is not covered). Asked on the screens' thread,
//! that wait held every screen with the one window: NDI, the stage, DeckLink and the operator's
//! preview all stood still for the second. So each window asks on a thread of its own, and the
//! screens' thread waits a short while at most. A window whose picture doesn't come in that
//! time is passed over, keeping the picture it shows (as it would have anyway), and is given
//! the newest picture once its next one has come: the window's thread says so when it does
//! (`came`), and the screens' thread, woken by that, copies the picture the window is owed into
//! it. While something moves, each drawing looks for it too, with a short pause, as it does
//! for a window that is covered.
//!
//! How long the screens' thread waits depends on who else is being drawn for. With windows
//! only, up to [`ASKED_WAIT`] for each, which is what paces a fade to the display. With an NDI
//! source somebody watches, or a DeckLink card, [`FED_WAIT`] in all for the windows of one
//! drawing: those are owed a picture every thirtieth of a second or oftener, by their own
//! clocks, and a display whose pictures come slowly (behind a splitter, on a slow connection,
//! at 24 or 30 Hz) must not make theirs late. Such a window is then passed over more often,
//! and shown its picture the moment its next one comes, as often as its display takes them.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use sp_render::wgpu;

/// How long the screens' thread waits for a window's next picture when it asks for it. Longer
/// than a refresh of the slowest screen (a television at 24 Hz refreshes every 42 ms), so that a
/// window shown at its own pace is never passed over, and the wait is what paces a fade, as it
/// always was; short enough that NDI, the stage and DeckLink lose a picture or two at most.
pub(super) const ASKED_WAIT: Duration = Duration::from_millis(50);

/// How long it looks again, each drawing, for a picture that didn't come in [`ASKED_WAIT`]: the
/// pause a covered window has, so that a fade doesn't spin meanwhile.
pub(super) const STILL_WAIT: Duration = Duration::from_millis(8);

/// How long, from when it began, one pass of the screens' thread waits for its windows' next
/// pictures in all while NDI sources somebody watches or DeckLink cards are drawn for too: one
/// refresh of a 60 Hz display, which is all a window on one needs, and half a picture's time at
/// the thirty a second NDI sends, so a pass held this long still gives NDI and DeckLink each
/// picture well within two pictures' times of the one before.
pub(super) const FED_WAIT: Duration = Duration::from_millis(16);

/// The least a window not yet asked is waited for then, however long the pass has taken
/// already: a picture that is ready comes within this, so a window whose display is keeping
/// up is not passed over only because drawing took long.
pub(super) const LEAST_WAIT: Duration = Duration::from_millis(2);

/// How often a window is taken to refresh while the window system doesn't say (it says which
/// display a Wayland window is on only once the window has been shown), in thousandths of a
/// hertz.
const UNKNOWN_REFRESH: u32 = 60_000;

/// How often the window's display is asked again how often it refreshes: the window may have
/// moved to another, or the display been set to another rate.
const REFRESH_ASKED_EVERY: Duration = Duration::from_secs(1);

/// The pace of a window whose surface gives its next picture at once however many it has been
/// given (see [`NextPicture::new`]): one refresh of the display it is on, as that display is
/// now. Kept on the window's own thread.
struct Pace {
    /// How often the window's display refreshes, in thousandths of a hertz: `None` while the
    /// window system doesn't say.
    refresh: Box<dyn Fn() -> Option<u32> + Send>,
    /// What it said last, and when it was asked. Not kept while it doesn't say.
    known: Option<(u32, Instant)>,
    /// When the last picture was given.
    last: Option<Instant>,
}

impl Pace {
    fn new(refresh: impl Fn() -> Option<u32> + Send + 'static) -> Pace {
        Pace { refresh: Box::new(refresh), known: None, last: None }
    }

    /// How long to wait, from `now`, before giving the window its next picture, which then
    /// counts as given; and the refresh it is paced to, when that isn't what it was.
    fn next(&mut self, now: Instant) -> (Duration, Option<u32>) {
        let before = self.known.map(|(refresh, _)| refresh);
        if self.known.is_none_or(|(_, asked)| now.saturating_duration_since(asked) >= REFRESH_ASKED_EVERY) {
            // A display that says nothing usable (0, on one that isn't real) is one that
            // doesn't say. From 20 Hz, so that a paced window is never passed over (`ASKED_WAIT`).
            let said = (self.refresh)().map(whole_rate).filter(|refresh| (20_001..=1_000_000).contains(refresh));
            // While it doesn't say (the window is shown on no display now), what it said last holds.
            self.known = said.or(before).map(|refresh| (refresh, now));
        }
        let refresh = self.known.map(|(refresh, _)| refresh);
        let pace = Duration::from_secs_f64(1000.0 / f64::from(refresh.unwrap_or(UNKNOWN_REFRESH)));
        let (wait, given) = paced(self.last, pace, now);
        self.last = Some(given);
        (wait, refresh.filter(|_| refresh != before))
    }
}

/// Whether a screen's window set up with `mode` has its pictures paced here (see
/// [`NextPicture::new`]): one whose surface never waits for its display. `asked` is the testing
/// aid SOFTPRESENTER_SCREEN_PACE: 1 paces the others too, to compare the two on one computer with
/// no new build. An Intel Mac's surface, which doesn't keep to its display, was paced so for a
/// while: on an iMac of 2015 a slide's dissolve then drew about 35 pictures a second, where its
/// display shows 59.
pub(super) fn paced_here(mode: wgpu::PresentMode, asked: Option<&str>) -> bool {
    mode == wgpu::PresentMode::Mailbox || asked.is_some_and(|asked| asked.trim() != "0")
}

/// The refresh to pace a window to, for one the window system tells (both in thousandths of a
/// hertz). For a display whose mode doesn't say its rate, a Mac's comes with what follows the
/// point cut off: 59 for 59.94, and for 59.99 too. Paced to that, a window would lose a picture
/// a second of a video at the display's own rate. So one short of a rate displays have counts as
/// that rate: 0.1 % too fast at most, where the display itself still paces the window.
fn whole_rate(told: u32) -> u32 {
    let next = told.saturating_add(1000);
    if [24_000, 30_000, 48_000, 50_000, 60_000, 100_000, 120_000, 144_000, 240_000].contains(&next) {
        next
    } else {
        told
    }
}

/// For a window whose pictures are paced here (see [`NextPicture::new`]): how long to wait now
/// before giving the next, and the time it then counts as given, when the one before was given
/// at `last`. Pictures asked for one after another are given exactly `pace` apart (a wait that
/// ran long is not passed on to the next); one asked for after a rest is given at once.
pub(super) fn paced(last: Option<Instant>, pace: Duration, now: Instant) -> (Duration, Instant) {
    match last.map(|last| last + pace) {
        Some(due) if due > now => (due - now, due),
        // Up to one `pace` late: still counted from when it was due, so the pace holds.
        Some(due) if now - due < pace => (Duration::ZERO, due),
        _ => (Duration::ZERO, now),
    }
}

/// How long the screens' thread waits now for a window's next picture: one asked for before
/// (`waiting`) or asked for now, in a pass that may wait for its windows until `until` (`None`
/// when only windows are drawn for, and the wait is what it always was).
pub(super) fn wait_for(waiting: bool, until: Option<Instant>, now: Instant) -> Duration {
    let usual = if waiting { STILL_WAIT } else { ASKED_WAIT };
    let Some(until) = until else { return usual };
    let least = if waiting { Duration::ZERO } else { LEAST_WAIT };
    usual.min(until.saturating_duration_since(now)).max(least)
}

/// What came of looking for a window's next picture.
pub(crate) enum Next<P = Option<wgpu::CurrentSurfaceTexture>> {
    /// What the window system gave: a picture, or why there is none. `None` when the window's
    /// surface isn't set up (see `super::next_texture`).
    Came(P),
    /// Asked for, and not come yet: the window's thread is still waiting for it.
    NotYet,
}

/// A window's surface, and its next picture, asked for on a thread of its own. The surface
/// and the picture are wgpu's, but for the tests.
pub(crate) struct NextPicture<S = wgpu::Surface<'static>, P = Option<wgpu::CurrentSurfaceTexture>> {
    // A picture that came after the screens' thread stopped waiting for it waits in the asker
    // until taken, and wgpu panics when one is let go after its surface (it looks the surface
    // up to give the picture back). Without care, the screens' thread panicked now and then
    // when a window went (a screen hidden or turned off, a display gone, a window made again,
    // quitting), and it draws every screen, NDI and DeckLink. So the asker goes first (fields
    // are let go in the order they are declared), and as it goes it takes the waiting picture
    // and lets it go here, on this thread, while the surface is still held, before it lets the
    // window's thread go (see `Asker`'s `Drop`); that thread lets go of any picture it still
    // holds before its share of the surface. Left to the channel, the waiting picture was now
    // and then let go on the window's thread instead, after this was gone: whichever end of a
    // channel goes last lets go of what is in it. The window's thread still held its share of
    // the surface then, but only because of the order the compiler happened to let go of what
    // the thread held, which Rust leaves open.
    // `a_picture_that_came_but_was_not_taken_is_let_go_before_its_surface` checks it.
    asker: Asker<P>,
    surface: Arc<S>,
}

impl NextPicture {
    /// Starts the window's thread. It ends once this is let go and any picture it is waiting
    /// for has come (and is let go too). With `slow`, every picture asked for comes that much
    /// later (a testing aid: see `super::slow_present`). `came` is called on the window's
    /// thread when a picture the screens' thread stopped waiting for has come: it should only
    /// pass the word on and return.
    ///
    /// With `refresh`, which says how often the display the window is on refreshes (in
    /// thousandths of a hertz, `None` while that isn't known), a picture is given no sooner
    /// than one such refresh after the one before. It is for a surface that gives its next
    /// picture at once however many it has been given (a Wayland window's, see
    /// `surface_setup::present_mode`, and a Mac's): the wait for the next picture is
    /// what paces a fade to the display, and there the window's thread keeps it, here, where
    /// it holds nothing up but this window.
    pub(super) fn new(
        surface: Arc<wgpu::Surface<'static>>,
        slow: Option<Duration>,
        refresh: Option<impl Fn() -> Option<u32> + Send + 'static>,
        name: &str,
        came: impl Fn() + Send + 'static,
    ) -> NextPicture {
        let pace = refresh.map(|refresh| Mutex::new(Pace::new(refresh)));
        let name = name.to_owned();
        let ask = move |surface: &wgpu::Surface<'static>| {
            if let Some(slow) = slow {
                std::thread::sleep(slow);
            }
            if let Some(pace) = &pace {
                let (wait, news) = pace.lock().unwrap_or_else(PoisonError::into_inner).next(Instant::now());
                if let Some(refresh) = news {
                    let hertz = f64::from(refresh) / 1000.0;
                    crate::applog::event(
                        "output",
                        &format!("the window of \"{name}\": its pictures are paced to its display's {hertz:.2} Hz"),
                    );
                }
                std::thread::sleep(wait);
            }
            super::next_screen_texture(surface)
        };
        NextPicture::asking(surface, ask, came)
    }
}

impl<S: Send + Sync + 'static, P: Send + 'static> NextPicture<S, P> {
    /// Starts the window's thread, which gets each picture asked for with `ask`; `came` as for
    /// [`NextPicture::new`]. A Mac's operator's window asks this way too (`surface_setup`).
    pub(crate) fn asking(
        surface: Arc<S>,
        ask: impl Fn(&S) -> P + Send + Sync + 'static,
        came: impl Fn() + Send + 'static,
    ) -> NextPicture<S, P> {
        let theirs = surface.clone();
        NextPicture { asker: Asker::new("window pictures", move || ask(&theirs), came), surface }
    }

    /// The same with no thread, as the operator's window asks: each picture is asked for by whoever
    /// takes it, on their thread, and waited for as long as it takes.
    pub(crate) fn asked_here(surface: Arc<S>, ask: impl Fn(&S) -> P + Send + Sync + 'static) -> NextPicture<S, P> {
        let theirs = surface.clone();
        NextPicture { asker: Asker::here(How::Whole(Arc::new(move || ask(&theirs)))), surface }
    }

    /// The same with no thread and no long wait: whoever takes a picture looks for it on their
    /// own thread, for as long as they can wait, and again later if it hasn't come. `look` says
    /// what came, or `None` for not yet, with nothing taken from the window system.
    pub(crate) fn looked_for_here(
        surface: Arc<S>,
        look: impl Fn(&S, Look) -> Option<P> + Send + Sync + 'static,
    ) -> NextPicture<S, P> {
        let theirs = surface.clone();
        NextPicture { asker: Asker::here(How::Briefly(Box::new(move |how| look(&theirs, how)))), surface }
    }

    /// For one [`NextPicture::looked_for_here`]: a picture not come yet is asked for afresh next
    /// time.
    pub(crate) fn forget(&mut self) {
        if matches!(self.asker.how, How::Briefly(_)) {
            (self.asker.asked, self.asker.since) = (false, None);
        }
    }

    /// True when each picture is asked for on a thread of the window's own: one not come in
    /// time is then still on its way there, with the surface in that thread's hands, and nothing
    /// else may be asked of the surface until it has come. False too where that thread could
    /// not be started, and whoever takes a picture asks for it themselves.
    pub(crate) fn on_a_thread(&self) -> bool {
        self.asker.thread.is_some()
    }

    /// Says when the surface has gone with everyone who held it.
    pub(super) fn surface_left(&self) -> std::sync::Weak<S> {
        Arc::downgrade(&self.surface)
    }

    /// The surface the window is drawn on.
    pub(crate) fn surface(&self) -> &S {
        &self.surface
    }

    /// True while a picture asked for hasn't come. The surface is not set up again meanwhile:
    /// that would wait for it.
    pub(crate) fn waiting(&self) -> bool {
        self.asker.waiting()
    }

    /// Asks for the window's next picture, unless one is asked for already, and waits for it
    /// at most `wait`.
    pub(crate) fn take(&mut self, wait: Duration) -> Next<P> {
        match self.asker.take(wait) {
            Some(came) => Next::Came(came),
            None => Next::NotYet,
        }
    }
}

/// One look for a picture on the thread that wants it ([`NextPicture::looked_for_here`]).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Look {
    /// The first for this picture.
    pub(crate) first: bool,
    /// How long ago the first was.
    pub(crate) since: Duration,
    /// How long this one may wait.
    pub(crate) wait: Duration,
}

/// How something is asked for where there is no thread for it, or none could be started.
enum How<T> {
    /// Waited for as long as it takes.
    Whole(Arc<dyn Fn() -> T + Send + Sync>),
    /// Looked for as long as whoever wants it can wait, time after time.
    Briefly(Box<dyn Fn(Look) -> Option<T> + Send + Sync>),
}

/// Something asked for on a thread of its own, one at a time, and waited for a while at most.
struct Asker<T> {
    how: How<T>,
    /// Since when it is looked for, while it is [`How::Briefly`].
    since: Option<Instant>,
    /// Where the thread is asked, and where it gives what came; `None` when the thread could not
    /// be started, and it is asked here.
    thread: Option<(Sender<()>, Receiver<T>)>,
    /// One has been asked for and hasn't come.
    asked: bool,
    /// The asker stopped waiting for the one asked for: the thread says when it has come.
    ///
    /// Behind a lock, not an atomic flag, for the moment both sides act at once. The asker sets
    /// this and then looks once more for what was asked; the thread gives it and then looks at
    /// this. Each writes one thing and then reads the other's, and with atomics alone (short of
    /// a full barrier on both sides) each may read the other's old value: the asker finds
    /// nothing, the thread sees nobody to tell, and a window passed over is never shown the
    /// picture it is owed. With the asker's write and look under the lock, and the thread's
    /// look under it too, one of them comes first: if the thread's look is first it gave before
    /// the asker's look, which then finds it; if the asker's is first, the thread sees this set.
    tell: Arc<Mutex<bool>>,
}

impl<T> Asker<T> {
    fn here(how: How<T>) -> Asker<T> {
        Asker { how, since: None, thread: None, asked: false, tell: Arc::new(Mutex::new(false)) }
    }
}

impl<T: Send + 'static> Asker<T> {
    /// `came` is called on the thread, after it has given what was asked for, when the asker
    /// had stopped waiting for it.
    fn new(name: &str, ask: impl Fn() -> T + Send + Sync + 'static, came: impl Fn() + Send + 'static) -> Asker<T> {
        let ask: Arc<dyn Fn() -> T + Send + Sync> = Arc::new(ask);
        let (asks, asked) = channel::<()>();
        let (give, given) = channel();
        let theirs = ask.clone();
        let tell = Arc::new(Mutex::new(false));
        let told = tell.clone();
        let started = std::thread::Builder::new().name(name.to_owned()).spawn(move || {
            for () in asked {
                // (What the system leaves in this thread's pool meanwhile goes with each: `main_pool`.)
                let came_now = crate::main_pool::pass(|| theirs());
                // Given back, when the asker has gone, and let go of here, at once.
                if give.send(came_now).is_err() {
                    break;
                }
                // Looked at after it is given: an asker that stops waiting at this very moment
                // either finds it (it looks once more after saying so) or is told (see `tell`).
                let tell = std::mem::take(&mut *told.lock().unwrap_or_else(PoisonError::into_inner));
                if tell {
                    came();
                }
            }
            // Anything given and never taken goes with `give`, before what it was asked with
            // (a window's share of its surface, see `NextPicture`): said here, as Rust leaves
            // open the order in which a thread's closure lets go of what it holds.
            drop(give);
            drop(theirs);
        });
        let thread = match started {
            Ok(_) => Some((asks, given)),
            Err(e) => {
                crate::applog::problem(
                    "output",
                    &format!("Could not start the {name} thread, so they are asked here: {e}"),
                );
                None
            }
        };
        Asker { how: How::Whole(ask), since: None, thread, asked: false, tell }
    }

    fn waiting(&self) -> bool {
        self.asked
    }

    /// Asked for here, on the thread that wants it.
    fn ask_here(&mut self, wait: Duration) -> Option<T> {
        match &self.how {
            How::Whole(ask) => Some(ask()),
            How::Briefly(look) => {
                let first = self.since.is_none();
                let since = self.since.get_or_insert_with(Instant::now).elapsed();
                let came = look(Look { first, since, wait });
                self.asked = came.is_none();
                if came.is_some() {
                    self.since = None;
                }
                came
            }
        }
    }

    /// What was asked for, once it has come; asked for now unless it is already, and waited for
    /// at most `wait`. `None` while it hasn't come.
    fn take(&mut self, wait: Duration) -> Option<T> {
        let Some((asks, given)) = &self.thread else { return self.ask_here(wait) };
        if !self.asked {
            if asks.send(()).is_err() {
                // The thread has gone (it never ends while this is kept): asked here.
                return self.ask_here(wait);
            }
            self.asked = true;
        }
        match given.recv_timeout(wait) {
            Ok(came) => {
                self.asked = false;
                // Taken here: nobody need be told of it, if it was looked for before.
                *self.tell.lock().unwrap_or_else(PoisonError::into_inner) = false;
                Some(came)
            }
            Err(RecvTimeoutError::Timeout) => {
                // Not waited for any longer: the thread is to say when it comes. It may have
                // come this instant, before the thread could see that: looked for once more.
                let mut tell = self.tell.lock().unwrap_or_else(PoisonError::into_inner);
                *tell = true;
                let came = given.try_recv().ok()?;
                *tell = false;
                drop(tell);
                self.asked = false;
                Some(came)
            }
            Err(RecvTimeoutError::Disconnected) => {
                self.asked = false;
                self.ask_here(wait)
            }
        }
    }
}

impl<T> Drop for Asker<T> {
    /// What came and wasn't taken is let go here, on the thread letting the asker go, before
    /// the thread is let go: then where it goes never depends on which end of the channel goes
    /// last (the one that does lets go of what is in it). Taken first, then the end it comes by
    /// let go while the thread still holds the other (which lets go of anything put in
    /// meanwhile, here too), and only then is the thread told to end.
    fn drop(&mut self) {
        let Some((asks, given)) = self.thread.take() else { return };
        while let Ok(waiting) = given.try_recv() {
            drop(waiting);
        }
        drop(given);
        drop(asks);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::time::Instant;

    #[test]
    fn a_paced_window_is_given_its_pictures_a_refresh_apart() {
        let pace = Duration::from_micros(16_667);
        let now = Instant::now();
        let ms = Duration::from_millis;
        // The first, and one asked for after a rest: at once.
        assert_eq!(paced(None, pace, now), (Duration::ZERO, now));
        assert_eq!(paced(Some(now), pace, now + ms(500)), (Duration::ZERO, now + ms(500)));
        // One asked for sooner waits out the pace, and counts as given when it was due.
        assert_eq!(paced(Some(now), pace, now + ms(4)), (pace - ms(4), now + pace));
        // One asked for a little late is given at once, and the next is still due on the beat.
        assert_eq!(paced(Some(now), pace, now + ms(20)), (Duration::ZERO, now + pace));
    }

    #[test]
    fn a_screens_window_is_paced_here_only_where_nothing_else_paces_it() {
        use wgpu::PresentMode::{Fifo, FifoRelaxed, Mailbox};
        assert!(paced_here(Mailbox, None), "a Wayland desktop's");
        assert!(!paced_here(Fifo, None) && !paced_here(FifoRelaxed, None), "one that waits for its display");
        // The testing aid paces the others too, and leaves a Wayland desktop's as it is.
        assert!(paced_here(Fifo, Some("1")));
        assert!(!paced_here(Fifo, Some("0")));
        assert!(paced_here(Mailbox, Some("0")));
    }

    #[test]
    fn a_window_is_never_paced_slower_than_its_display_refreshes() {
        // What the window system tells, and what the display really does, in thousandths of a
        // hertz. Those told in whole hertz are a Mac's whose display's mode says 0.
        for (told, real) in [
            (Some(0), 60_000),
            (None, 60_000),
            (Some(60_000), 60_000),
            (Some(59_940), 59_940),
            (Some(59_000), 59_940),
            (Some(59_000), 59_998),
            (Some(50_000), 50_000),
            (Some(49_000), 49_990),
            (Some(29_970), 29_970),
            (Some(29_000), 29_970),
            (Some(23_976), 23_976),
            (Some(23_000), 23_976),
            (Some(24_000), 24_000),
        ] {
            let began = Instant::now();
            let (mut pace, mut now, mut pictures) = (Pace::new(move || told), began, 0_u32);
            // A minute of pictures asked for the moment the one before was given.
            while now < began + Duration::from_secs(60) {
                now += pace.next(now).0;
                pictures += 1;
            }
            let shown = real * 60 / 1000;
            assert!(pictures >= shown, "told {told:?}: {pictures} pictures a minute, where {shown} are shown");
            assert!(pictures <= shown + shown / 900 + 3, "told {told:?}: {pictures} pictures a minute for {shown}");
        }
    }

    #[test]
    fn a_paced_window_is_given_its_pictures_at_its_own_displays_pace() {
        // The display the window is on: not known at first, then a 50 Hz one, then a 144 Hz one.
        let display = Arc::new(Mutex::new(None));
        let theirs = display.clone();
        let mut pace = Pace::new(move || *theirs.lock().unwrap());
        let mut now = Instant::now();
        // Pictures asked for the moment the one before was given: how many in two seconds.
        let mut in_two_seconds = || {
            let (until, mut pictures, mut news) = (now + Duration::from_secs(2), 0, Vec::new());
            while now < until {
                let (wait, said) = pace.next(now);
                now += wait;
                pictures += 1;
                news.extend(said);
            }
            (pictures, news)
        };
        let is = |(pictures, news): (i32, Vec<u32>), wanted: i32, said: &[u32]| {
            assert!((pictures - wanted).abs() <= 2, "{pictures} pictures in two seconds, not {wanted}");
            assert_eq!(news, said);
        };
        is(in_two_seconds(), 120, &[]);
        *display.lock().unwrap() = Some(50_000);
        is(in_two_seconds(), 100, &[50_000]);
        // Shown on no display for now, or on one that says 0: as it was.
        *display.lock().unwrap() = None;
        is(in_two_seconds(), 100, &[]);
        *display.lock().unwrap() = Some(0);
        is(in_two_seconds(), 100, &[]);
        // Moved to another: within a second, and said once.
        *display.lock().unwrap() = Some(144_000);
        in_two_seconds();
        is(in_two_seconds(), 288, &[]);
    }

    #[test]
    fn a_picture_that_does_not_come_holds_the_asker_a_short_while_and_comes_later() {
        // Each picture asked for comes only once the test lets it, numbered.
        let (let_go, held_back) = channel::<()>();
        let held_back = Mutex::new(held_back);
        let count = Mutex::new(0);
        let (tell, told) = channel::<()>();
        let ask = move || {
            let _ = held_back.lock().unwrap().recv();
            let mut count = count.lock().unwrap();
            *count += 1;
            *count
        };
        let mut asker = Asker::new("test pictures", ask, move || {
            let _ = tell.send(());
        });
        // Not come: the asker is held for the wait it gave, and no longer.
        let began = Instant::now();
        assert_eq!(asker.take(Duration::from_millis(50)), None);
        let held = began.elapsed();
        assert!(held >= Duration::from_millis(50) && held < Duration::from_millis(500), "held {held:?}");
        assert!(asker.waiting(), "still asked for");
        // Looked for again: the same one is waited for, not another asked.
        assert_eq!(asker.take(Duration::from_millis(8)), None);
        // It comes: the asker, which had stopped waiting, is told, and takes it without
        // waiting at all; it is then free to ask again.
        assert!(told.try_recv().is_err(), "nothing to tell of yet");
        let_go.send(()).unwrap();
        told.recv_timeout(Duration::from_secs(5)).expect("told that it has come");
        assert_eq!(asker.take(Duration::ZERO), Some(1));
        assert!(!asker.waiting());
        // One that comes while it is waited for is only taken: nobody is told.
        let_go.send(()).unwrap();
        assert_eq!(asker.take(Duration::from_secs(5)), Some(2), "one asked for at a time");
        assert!(told.recv_timeout(Duration::from_millis(50)).is_err(), "it was waited for");
    }

    #[test]
    fn windows_are_waited_for_less_while_ndi_or_decklink_are_drawn_for_too() {
        let now = Instant::now();
        let ms = Duration::from_millis;
        // Windows only: as long as ever.
        assert_eq!(wait_for(false, None, now), ASKED_WAIT);
        assert_eq!(wait_for(true, None, now), STILL_WAIT);
        // With others drawn for: until the pass has waited its share, however many windows.
        assert_eq!(wait_for(false, Some(now + FED_WAIT), now), FED_WAIT);
        assert_eq!(wait_for(false, Some(now + ms(5)), now), ms(5));
        assert_eq!(wait_for(true, Some(now + FED_WAIT), now), STILL_WAIT);
        assert_eq!(wait_for(true, Some(now + ms(3)), now), ms(3));
        // Past that, one not asked yet is still given a moment (a picture that is ready comes
        // within it), and one asked for before is only looked for.
        assert_eq!(wait_for(false, Some(now), now + ms(30)), LEAST_WAIT);
        assert_eq!(wait_for(true, Some(now), now + ms(30)), Duration::ZERO);
        assert!(FED_WAIT >= STILL_WAIT, "a pass with a window to look for always pauses, so a fade never spins");
    }

    /// A window's thread lives as long as its window: what the system hands it with one picture, to be
    /// let go of later, goes before the next is asked for.
    #[cfg(target_os = "macos")]
    #[test]
    fn what_asking_for_a_picture_autoreleases_goes_before_the_next() {
        let mut asker = Asker::new("test pictures", crate::main_pool::the_last_was_let_go, || {});
        assert_eq!(asker.take(Duration::from_secs(5)), Some(true), "the first has none before it");
        assert_eq!(asker.take(Duration::from_secs(5)), Some(true), "still in memory at the next picture");
    }

    #[test]
    fn a_picture_that_is_ready_comes_at_once() {
        let mut asker = Asker::new("test pictures", || 7, || {});
        let began = Instant::now();
        assert_eq!(asker.take(Duration::from_secs(5)), Some(7));
        assert!(began.elapsed() < Duration::from_secs(1));
        assert_eq!(asker.take(Duration::from_secs(5)), Some(7));
    }

    /// A window passed over is owed its picture; the picture comes and waits to be taken, and
    /// the window goes (hidden, turned off, or at quit) before it is. The picture must be let go
    /// while its surface is still there, on the thread that let the window go, by the time that
    /// is done; and the surface in the end. The picture takes `linger` to be let go: time for
    /// the window's thread, woken as the window goes, to end and let go of the surface too, if
    /// that came first.
    fn a_window_goes_with_its_picture_waiting(linger: Duration) {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::thread::ThreadId;
        // Stand-ins for wgpu's surface and picture. A wgpu picture let go without being shown
        // looks its surface up, and wgpu panics if the surface has gone.
        struct Surface {
            gone: Arc<AtomicBool>,
        }
        impl Drop for Surface {
            fn drop(&mut self) {
                self.gone.store(true, Ordering::SeqCst);
            }
        }
        struct Picture {
            gone: Arc<AtomicBool>,
            linger: Duration,
            /// Whether the surface had gone when this was let go, and on which thread it was.
            found: Arc<Mutex<Option<(bool, ThreadId)>>>,
        }
        impl Drop for Picture {
            fn drop(&mut self) {
                std::thread::sleep(self.linger);
                *self.found.lock().unwrap() = Some((self.gone.load(Ordering::SeqCst), std::thread::current().id()));
            }
        }
        let gone = Arc::new(AtomicBool::new(false));
        let found = Arc::new(Mutex::new(None));
        // The picture comes only once the test lets it.
        let (let_go, held_back) = channel::<()>();
        let held_back = Mutex::new(held_back);
        let theirs = found.clone();
        let ask = move |surface: &Surface| {
            let _ = held_back.lock().unwrap().recv();
            Picture { gone: surface.gone.clone(), linger, found: theirs.clone() }
        };
        let (tell, told) = channel::<()>();
        let surface = Arc::new(Surface { gone: gone.clone() });
        let mut next = NextPicture::asking(surface, ask, move || {
            let _ = tell.send(());
        });
        // Passed over: the window is owed its picture.
        assert!(matches!(next.take(Duration::from_millis(10)), Next::NotYet));
        // It comes, and waits to be taken; the window goes before it is.
        let_go.send(()).unwrap();
        told.recv_timeout(Duration::from_secs(5)).expect("told that it has come");
        drop(next);
        let found = *found.lock().unwrap();
        let (surface_gone, on) = found.expect("the picture was let go as the window went, not later");
        assert!(!surface_gone, "the picture was let go while its surface was still there");
        assert_eq!(on, std::thread::current().id(), "on the thread that let the window go");
        let began = Instant::now();
        while !gone.load(Ordering::SeqCst) {
            assert!(began.elapsed() < Duration::from_secs(5), "the surface is let go in the end");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_picture_that_came_but_was_not_taken_is_let_go_before_its_surface() {
        a_window_goes_with_its_picture_waiting(Duration::from_millis(200));
    }

    /// The same, many times over: how the window's thread and the thread letting the window go
    /// meet differs each time. Before the asker took the waiting picture itself, the channel let
    /// it go on the window's thread now and then (once on GitHub's Linux machine, after weeks).
    #[test]
    fn a_picture_that_came_but_was_not_taken_is_let_go_before_its_surface_every_time() {
        for _ in 0..200 {
            a_window_goes_with_its_picture_waiting(Duration::from_millis(1));
        }
    }
}
