//! How the operator's window surface is set up, kept apart from the size its window has.
//!
//! Setting a surface up waits for the GPU to come idle, and is lost when the screens' thread
//! hands in work at that moment (see `output::configure`). A lost set-up leaves the surface as
//! it was: at the size before. The graphics library still gives the size asked for as the size
//! of the next picture, so nothing it says tells the two apart; whether the last set-up worked
//! is the only way to know, and it is kept here. A window is drawn only while its surface is set
//! up at the size the drawing is made for, and a set-up that was lost is tried again at a later
//! drawing, as the screens' thread does for its own windows.
//!
//! Without this the window's size was taken on before its surface had it: after a lost set-up
//! every frame was drawn for the new size onto a surface of the old one, which the GPU refuses
//! (a scissor rectangle larger than the picture) when the window had grown, and shows at the
//! wrong size when it had shrunk, until the window was next resized.
//!
//! How often it is tried again. Each try waits for the GPU with the device held for reading,
//! and a screen's window showing its next picture takes the device for writing, so a try that
//! waits can hold the audience's pictures up. A try is therefore never made sooner than a frame
//! after the one before, and each failure in a row doubles the wait, up to a second
//! ([`SetUp::next_try`]): a set-up that keeps failing (the graphics device was lost, the driver
//! refuses the surface) costs a try a second, not a window laid out sixty times a second. The
//! count begins again once the surface gives a picture, or says the window is only covered. A
//! surface that says it must be set up again (its pictures no longer fit the window, or its
//! set-up is not valid) is counted the same way, so a device that was lost, whose set-ups all
//! seem to work and whose surface then refuses every picture, backs off too.
//!
//! A window that isn't shown. A surface asked for its next picture waits for the window system
//! to give one back, and one that waits for the screen (as these do) can wait as long as the
//! graphics library lets it, a second, when the system shows the window nowhere: on a Linux
//! Wayland desktop a window that is hidden, or whose display went away, gets no picture back
//! until it is shown again. Every drawing then held the window's thread for a second, with
//! `sp`, the phone remote and the keys waiting behind it (a copy left running with no display
//! attached drew its window once a second for nine days, a second each). So a surface that
//! kept the thread waiting is not asked again at once ([`SetUp::kept_waiting`]): the window
//! goes on being laid out, nothing is drawn into it, and the surface is asked again after a
//! second, then two, and so on up to half a minute, or as soon as the window is told something
//! that says it is in use ([`SetUp::stirred`]). Each asking of a window still not shown may
//! hold the thread for that second again, which is why they are spread out: a second in every
//! half minute, where it was every second.
//!
//! A picture that comes at once does not end it, nor do two or three. A desktop may give a
//! window it isn't showing a picture back about once a second (X windows on a Wayland desktop
//! get theirs back by a one-second clock when nothing shows them), and a surface has a few: left
//! alone for some seconds it then answers at once as many times as it has pictures back, and
//! keeps the thread waiting again after that. So while pictures come at once the surface is
//! asked at every drawing, as a shown window's is, and only [`SHOWN_AFTER`] of them within
//! [`SHOWN_WITHIN`], more than a window not shown is given, say that the window is shown again
//! ([`SetUp::came_at_once`]); one that waits before that goes on from where the waits had got
//! to.
//!
//! A picture can be late without the window being hidden, and the window's thread doesn't stand
//! still for it. A drawing waits for the picture [`WINDOW_WAIT`] at most:
//! longer than a refresh of the slowest display, so a window shown at its display's pace is
//! drawn as it always was. One that hasn't come by then is left to come: that drawing is laid
//! out and not drawn (nothing is handed to the GPU for it), the keys, `sp` and the phone remote
//! are answered meanwhile, and the window is drawn, laid out afresh, when the picture has come.
//! Only the first picture is waited for as long as it takes, so that a window opens with the app
//! in it. How a picture is left to come differs with the system ([`Asks`]), because what the
//! systems allow differs; the drawing ([`Pictures`]) is the same everywhere.
//!
//! On Windows and Linux no other thread asks for the picture. The window's thread looks for it
//! again every [`LOOK_AGAIN`] without waiting ([`Pictures::look_again`]); a second after the
//! first look the surface is said to have given none, as when the thread stood in that wait.
//! Each look ends with nothing taken from the window system, or with the picture. That takes a
//! change in our copy of the graphics library's lowest layer, which otherwise waits a second
//! whoever asks (`third_party/wgpu-hal`, `patience.rs`). On OpenGL nothing waits here, but as a
//! picture is shown, which this doesn't change. Why not a thread there: on Windows, with every
//! picture of the operator's window made to come 600 ms late and asked for on a thread of its
//! own, minimising and restoring the window while one was on its way left the window's thread
//! stuck for good, outside the app's own code, and the audience's window without pictures from
//! that moment (Intel UHD 770, Vulkan and DirectX 12, 22 December 2026); with the same pictures
//! as late but waited for on the window's thread it went on. What it is stuck in is not known,
//! so no picture is left on its way there.
//!
//! Where DirectX 12 draws in software ([`warp`]), each drawing waits for as long as it takes, up
//! to a second, as every drawing once did. It was made so on 25 December 2026 because 3 of 5 quits
//! of a test build hadn't ended after 10 s where pictures were looked for briefly. They were slow,
//! not stuck: with more time, 16 of 16 such quits ended by themselves (26 December 2026). So this
//! may go again, once the window has been seen to answer better without it.
//!
//! On a Mac the picture is asked for on a thread of the window's own, as the screens' windows
//! ask for theirs (`output::next_picture`). Metal's wait can't be made shorter: it has no limit
//! but a whole second, and the graphics library switches even that off. On an Intel iMac the
//! window's thread stood in it for up to a second at a slide's dissolve, time after time (915,
//! 1001, 487, 1011, 154 and 1001 ms in one evening's run), with every key and command behind
//! it. Now that thread waits [`WINDOW_WAIT`] at most, once for each late picture, and is woken
//! when the picture has come (`came`); nothing looks again by a clock.
//!
//! What that asks of the window's thread. While Metal waits it holds the graphics library's
//! lock on the window's layer, and setting the surface up, or asking what it offers, takes the
//! same lock: either would stand the window's thread in the very wait it was spared, for as
//! long as that lasts. So while a picture is on its way nothing is asked of the surface: a
//! set-up is put off, counts as no try, and asks for no drawing of its own
//! ([`Pictures::follow`], [`Pictures::next_try`]); the drawing the picture's coming asks for
//! looks for the picture first, lets it go (it is of the size before) and makes the set-up
//! then. The window is laid out at its surface's size until then, and the system stretches the
//! picture. What the surface offers is read as the app starts only. macOS itself changes the
//! layer when the window is resized, moved to a display of another scale or made full screen,
//! on the window's thread and without that lock; whether it waits for Metal then is not known
//! (the screens' windows, asked the same way, have shown nothing of the kind, but nobody drags
//! those). When the window goes, its thread is not waited for: one still waiting keeps its
//! share of the surface and ends with the app.
//!
//! The window still shows the picture before for as long as its next one is late: that is not
//! cured, only kept from everything else. So it is said ([`came_late`]), and counted in the
//! reports as the slow frame it is for whoever looks at the window. A window nobody can see
//! (covered, minimised) is owed no picture: none is looked for then.
//!
//! The same on every system. The window library can keep a Wayland window from being told to
//! draw until the desktop has taken its last picture (`pre_present_notify`), which would spare
//! even those askings; it was tried and left out, because on a desktop with no display at all
//! the window was then never drawn again, and nothing here could show that it comes back when
//! a display does.
//!
//! A surface can be no larger than the device's largest texture. A window larger than that has
//! its surface set up at that size, laid out for it, and the system stretches the picture.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use crate::output::next_picture::{Look, Next, NextPicture};

use sp_render::wgpu;

/// The least time between two tries: a frame at sixty a second.
const FRAME: Duration = Duration::from_micros(16_667);
/// The longest wait between two tries of a set-up that keeps failing.
const LONGEST_WAIT: Duration = Duration::from_secs(1);
/// On Linux a surface that takes this long to answer may belong to a window that is hidden,
/// even if the window system eventually gives it a picture.
pub(crate) const KEPT_WAITING: Duration = Duration::from_millis(400);
/// How long a surface that kept the thread waiting is left before it is asked again, the first
/// time; each time in a row doubles it.
const ASK_AGAIN_AFTER: Duration = Duration::from_secs(1);
/// The longest a surface that keeps the thread waiting is left before it is asked again.
const ASK_AGAIN_LONGEST: Duration = Duration::from_secs(30);
/// This many pictures at once, one after another within [`SHOWN_WITHIN`], say that a window
/// which kept the thread waiting is shown again: more than a surface holds, so more than a
/// window not shown can be given however long it was left alone.
const SHOWN_AFTER: u32 = 8;
const SHOWN_WITHIN: Duration = Duration::from_secs(2);

/// What becomes of a drawing of the window ([`SetUp::showing`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Showing {
    /// Shown as always.
    Now,
    /// Shown, and nothing else happens to the window until the picture is out.
    ThenRest,
    /// Not shown; the window is drawn again a frame on.
    Later,
    /// Not shown: the window is minimised, and drawn again once it is back.
    Minimised,
}

/// How long after it was shown a picture is out ([`Showing::ThenRest`]): two refreshes of the
/// window's display, given in thousandths of a hertz, and at most a tenth of a second.
pub(crate) fn out_after(refresh: Option<u32>) -> Duration {
    let one = refresh.filter(|rate| *rate > 0).map_or(FRAME, |rate| Duration::from_secs_f64(1000.0 / f64::from(rate)));
    (2 * one).min(Duration::from_millis(100))
}

/// A surface's settings, and whether the surface really has them.
pub(crate) struct SetUp {
    config: wgpu::SurfaceConfiguration,
    /// The longest side a surface may have (the device's largest texture).
    longest_side: u32,
    done: bool,
    /// Failures in a row: set-ups that did not work, and pictures the surface refused. Nought
    /// again once the surface answers as it should.
    failures: u32,
    /// When a set-up was last tried.
    tried: Option<Instant>,
    /// How many times in a row the surface kept the thread waiting for its next picture, and
    /// when it did first and last.
    waits: u32,
    waiting_since: Option<Instant>,
    waited_last: Option<Instant>,
    /// When it may next be asked for a picture; `None` when it may be asked at any time.
    ask_from: Option<Instant>,
    /// After it kept the thread waiting: how many pictures have come at once since, one after
    /// another, and when the first of them did.
    at_once: u32,
    at_once_since: Option<Instant>,
}

impl SetUp {
    /// Sets the surface up for the first time. `set_up` does it and says whether it worked.
    pub(crate) fn new(
        mut config: wgpu::SurfaceConfiguration,
        longest_side: u32,
        now: Instant,
        set_up: impl FnOnce(&wgpu::SurfaceConfiguration) -> bool,
    ) -> Self {
        let longest_side = longest_side.max(1);
        config.width = config.width.clamp(1, longest_side);
        config.height = config.height.clamp(1, longest_side);
        let done = set_up(&config);
        Self {
            config,
            longest_side,
            done,
            failures: u32::from(!done),
            tried: Some(now),
            waits: 0,
            waiting_since: None,
            waited_last: None,
            ask_from: None,
            at_once: 0,
            at_once_since: None,
        }
    }

    /// The settings asked for. The surface has them only while [`SetUp::drawable`].
    pub(crate) fn config(&self) -> &wgpu::SurfaceConfiguration {
        &self.config
    }

    /// The size in pixels a frame is drawn at.
    pub(crate) fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    /// True while the surface is set up at [`SetUp::size`]: only then is a frame drawn into it.
    pub(crate) fn drawable(&self) -> bool {
        self.done
    }

    /// The size the surface of a window of this size has: the window's, each side no longer
    /// than a surface may be. `None` for a minimised window, which reports nought: the last
    /// real size is kept until it comes back.
    fn wanted(&self, window: (u32, u32)) -> Option<(u32, u32)> {
        (window.0 > 0 && window.1 > 0).then(|| (window.0.min(self.longest_side), window.1.min(self.longest_side)))
    }

    /// True when the surface has to be set up before a window of this size is drawn: the window
    /// has another size, or the surface is not set up.
    pub(crate) fn behind(&self, window: (u32, u32)) -> bool {
        !self.done || self.wanted(window).is_some_and(|wanted| wanted != self.size())
    }

    /// True when the surface has the size a window of this size wants (whether or not its set-up
    /// worked), and for a minimised window.
    pub(crate) fn fits(&self, window: (u32, u32)) -> bool {
        self.wanted(window).is_none_or(|wanted| wanted == self.size())
    }

    /// Whether a drawing is shown, where a window is shown only pictures of its own size
    /// ([`shown_only_when_it_fits`]). `dragging` while a drag is held back and its last size is
    /// younger than [`SETTLE`]; `took_on` when this drawing set the surface up at a new size.
    ///
    /// Showing a picture only queues it: the driver copies it into the window a refresh or so
    /// later, on a thread of its own, when the window may have its next size already. So in
    /// mid-drag only the drawing that took a size on is shown, and the window's thread, which is
    /// the one that gives the window its next size, rests until that picture is out.
    pub(crate) fn showing(&self, window: (u32, u32), dragging: bool, took_on: bool) -> Showing {
        match self.wanted(window) {
            None => Showing::Minimised,
            Some(wanted) if wanted != self.size() => Showing::Later,
            Some(_) if !dragging => Showing::Now,
            Some(_) if took_on && self.done => Showing::ThenRest,
            Some(_) => Showing::Later,
        }
    }

    /// How long after the last try the next may be made.
    fn wait(&self, window: (u32, u32)) -> Duration {
        match self.failures {
            0 => Duration::ZERO,
            // A size not tried yet is tried a frame on, so a window being dragged follows.
            _ if self.wanted(window).is_some_and(|wanted| wanted != self.size()) => FRAME,
            failures => FRAME.saturating_mul(1 << (failures - 1).min(6)).min(LONGEST_WAIT),
        }
    }

    /// When the surface of a window of this size is next to be set up, if it is
    /// [`SetUp::behind`]: for setting the window's next drawing by. Never sooner than a frame
    /// from now, so whatever goes wrong the window is not laid out time after time.
    pub(crate) fn next_try(&self, window: (u32, u32), now: Instant) -> Option<Instant> {
        if !self.behind(window) {
            return None;
        }
        let due = self.tried.and_then(|tried| tried.checked_add(self.wait(window))).unwrap_or(now);
        Some(due.max(now + FRAME))
    }

    /// True when the surface is [`SetUp::behind`] a window of this size and a set-up may be
    /// tried now.
    pub(crate) fn due(&self, window: (u32, u32), now: Instant) -> bool {
        self.behind(window) && self.tried.is_none_or(|tried| now.saturating_duration_since(tried) >= self.wait(window))
    }

    /// Sets the surface up at its window's size if that is [`SetUp::due`], once. Says whether a
    /// frame laid out for the window's size can be drawn now.
    pub(crate) fn follow(
        &mut self,
        window: (u32, u32),
        now: Instant,
        set_up: impl FnOnce(&wgpu::SurfaceConfiguration) -> bool,
    ) -> bool {
        if !self.behind(window) {
            return true;
        }
        if !self.due(window, now) {
            return false;
        }
        if let Some(wanted) = self.wanted(window) {
            (self.config.width, self.config.height) = wanted;
        }
        self.tried = Some(now);
        self.done = set_up(&self.config);
        if !self.done {
            self.failures = self.failures.saturating_add(1);
        }
        self.done
    }

    /// The surface gave no picture and said why it must be set up again: its pictures no longer
    /// fit the window, the system took it away, or its set-up is not valid. It is set up again
    /// at a later drawing.
    pub(crate) fn refused(&mut self) {
        self.done = false;
        self.failures = self.failures.saturating_add(1);
    }

    /// The surface gave a picture, or said only that the window is covered: it is as it should
    /// be, and what went wrong before is over.
    pub(crate) fn answered(&mut self) {
        self.failures = 0;
    }

    /// True when the surface may be asked for its next picture now: always, but for a while
    /// after it [`SetUp::kept_waiting`].
    pub(crate) fn may_ask(&self, now: Instant) -> bool {
        self.ask_from.is_none_or(|from| now >= from)
    }

    /// When the surface is next asked for a picture, while it is being left alone: for setting
    /// the window's next drawing by.
    #[cfg(test)]
    pub(crate) fn next_ask(&self) -> Option<Instant> {
        self.ask_from
    }

    /// The same, when it is still to come at `now`. A time already past is not given: a
    /// drawing that doesn't ask the surface (it isn't set up, or the window is drawn off it)
    /// leaves that time as it was, and setting the window's next drawing by it would draw the
    /// window again at once, drawing after drawing.
    pub(crate) fn next_ask_after(&self, now: Instant) -> Option<Instant> {
        self.ask_from.filter(|from| *from > now)
    }

    /// The surface kept the window's thread waiting for its next picture (it gave none in the
    /// time it had, or one that was [`KEPT_WAITING`] in coming): the window isn't being shown.
    /// It is not asked again for a second, and each time in a row doubles that, up to half a
    /// minute.
    /// Returns how long it is left, when this is the first time in a row (to say so once).
    pub(crate) fn kept_waiting(&mut self, now: Instant) -> Option<Duration> {
        self.at_once = 0;
        self.waits = self.waits.saturating_add(1);
        let wait = ASK_AGAIN_AFTER.saturating_mul(1 << (self.waits - 1).min(6)).min(ASK_AGAIN_LONGEST);
        self.waited_last = Some(now);
        self.ask_from = now.checked_add(wait);
        let first = self.waiting_since.is_none();
        self.waiting_since.get_or_insert(now);
        first.then_some(wait)
    }

    /// The surface answered at once. After it kept the thread waiting that says little at
    /// first (a window that isn't shown is given a picture now and then, and a few at once
    /// after it was left alone): it is asked again at the next drawing, and [`SHOWN_AFTER`]
    /// answers at once, one after another within [`SHOWN_WITHIN`], say the window is shown.
    /// Returns then how long it had kept the thread waiting, time after time (to say once that
    /// it is over).
    pub(crate) fn came_at_once(&mut self, now: Instant) -> Option<Duration> {
        self.ask_from = None;
        if self.waits == 0 {
            return None;
        }
        match self.at_once_since {
            Some(since) if self.at_once > 0 && now.saturating_duration_since(since) <= SHOWN_WITHIN => {
                self.at_once += 1;
            }
            _ => (self.at_once, self.at_once_since) = (1, Some(now)),
        }
        if self.at_once < SHOWN_AFTER {
            return None;
        }
        (self.waits, self.at_once, self.at_once_since, self.waited_last) = (0, 0, None, None);
        self.waiting_since.take().map(|since| now.saturating_duration_since(since))
    }

    /// The window was told something that says it is in use or shown again (the pointer over
    /// it, a key, the keyboard given to it, a new size, uncovered): its surface is asked at the
    /// next drawing, though never sooner than a second after it last kept the thread waiting,
    /// so a pointer moving over a window that still gives nothing doesn't hold the thread
    /// drawing after drawing.
    pub(crate) fn stirred(&mut self) {
        let Some(last) = self.waited_last else { return };
        self.waits = self.waits.min(1);
        let soonest = last.checked_add(ASK_AGAIN_AFTER);
        self.ask_from = match (self.ask_from, soonest) {
            (Some(from), Some(soonest)) => Some(from.min(soonest)),
            (from, _) => from,
        };
    }
}

/// What a window's surface said when asked for its next picture, and how long it took to say
/// it, noted in `set_up` ([`SetUp::kept_waiting`], [`SetUp::came_at_once`]) and said in the
/// log when the window stops being shown and when it is shown again.
pub(crate) fn asked(set_up: &mut SetUp, timed_out: bool, took: Duration, now: Instant) {
    if timed_out || (cfg!(target_os = "linux") && took >= KEPT_WAITING) {
        if let Some(wait) = set_up.kept_waiting(now) {
            crate::applog::event(
                "window",
                &format!(
                    "The operator's window isn't being shown: its next picture {} {:.1} s. It is laid out as before, and its surface \
                     is asked for a picture again after {:.0} s, then less and less often (up to {:.0} s apart), or \
                     when the window is used.",
                    if timed_out { "had not come after" } else { "took" },
                    took.as_secs_f64(),
                    wait.as_secs_f64(),
                    ASK_AGAIN_LONGEST.as_secs_f64(),
                ),
            );
        }
    } else if let Some(lasted) = set_up.came_at_once(now) {
        crate::applog::event(
            "window",
            &format!(
                "The operator's window is shown again, {:.0} s after its pictures stopped coming.",
                lasted.as_secs_f64()
            ),
        );
    }
}

/// How long a drawing of the operator's window waits for the window's next picture, when it
/// asks for it: longer than a refresh of the slowest display (a television at 24 Hz refreshes
/// every 42 ms), so the wait paces a window that is drawn all the time to its display, as it
/// always did; and short enough that a key, `sp` or the phone remote is never kept long by a
/// picture that is late.
pub(crate) const WINDOW_WAIT: Duration = Duration::from_millis(50);

/// The operator's window's next picture as its thread gives it: what the surface said (`None`
/// when it isn't set up, see `output::next_texture`), and how long it took to say it.
pub(crate) type WindowPicture = (Option<wgpu::CurrentSurfaceTexture>, Duration);

/// The operator's window's surface, and its next picture.
pub(crate) type WindowPictures = Pictures<wgpu::Surface<'static>, WindowPicture>;

/// A window's pictures ([`NextPicture`]), for a window drawn on the thread that also sets its
/// surface up. It adds what that needs: a picture that came late can be looked for without
/// being taken, so it is let go only when the surface is set up at once, and drawn otherwise;
/// and how long the window, while it could be seen, has waited for one is known.
pub(crate) struct Pictures<S, P> {
    // Declared before `next`, so let go before the surface, as a picture must be (see
    // `NextPicture`).
    /// One that came while a drawing looked whether the surface may be set up, not yet drawn
    /// nor let go.
    kept: Option<P>,
    next: NextPicture<S, P>,
    /// The surface has answered once, if only that the window is covered (as a Mac may before the
    /// window is up): only that first answer is waited for as long as it takes.
    answered: bool,
    /// Nobody can see the window: a picture that doesn't come is not late.
    hidden: bool,
    /// Since when the window, seen, has waited for a picture a drawing didn't get in its wait.
    late_since: Option<Instant>,
    /// That wait has been said to be a long one ([`Pictures::still_late`]).
    still_said: bool,
    /// How long the first drawing waits for the window's first picture ([`FIRST_WAIT`], but
    /// for the tests).
    first_wait: Duration,
    /// When a picture the window's thread looks for itself was last looked for.
    looked: Option<Instant>,
    /// What a drawing took last had been asked for at a drawing before.
    from_before: bool,
    /// The window is to be drawn once more to ask afresh ([`Pictures::given_none`]).
    ask_afresh: bool,
}

impl<S: Send + Sync + 'static, P: Send + 'static> Pictures<S, P> {
    pub(crate) fn new(next: NextPicture<S, P>) -> Self {
        Pictures {
            kept: None,
            next,
            answered: false,
            hidden: false,
            late_since: None,
            still_said: false,
            first_wait: FIRST_WAIT,
            looked: None,
            from_before: false,
            ask_afresh: false,
        }
    }

    /// The surface the window is drawn on.
    pub(crate) fn surface(&self) -> &S {
        self.next.surface()
    }

    /// True while a picture asked for hasn't come, or has come on the window's own thread and
    /// was not looked for yet.
    pub(crate) fn waiting(&self) -> bool {
        self.kept.is_none() && self.next.waiting()
    }

    /// True while a picture is on its way on the window's own thread (a Mac's way): that thread
    /// may be waiting inside the window system with the surface in its hands, and nothing may
    /// be asked of the surface until the picture has been looked for and found
    /// ([`Pictures::look_for_late`]). Never true where the window's thread asks itself.
    pub(crate) fn on_its_way(&self) -> bool {
        self.next.on_a_thread() && self.waiting()
    }

    /// Looks, without waiting, whether the picture on its way on the window's own thread has
    /// come, and keeps it if so. The drawing its coming asked for does this before anything
    /// else: otherwise it would still take the picture for one on its way, and put its
    /// surface's set-up off once more.
    pub(crate) fn look_for_late(&mut self) {
        if self.on_its_way() {
            self.look();
        }
    }

    /// Sets the surface up for a window of this size when that is due ([`SetUp::follow`]), with
    /// `configure`, which says whether it worked. A picture that came late is of the set-up
    /// before, and the graphics library refuses a set-up while one is out: it is given to `gone`
    /// just before, which lets it go and says what is to be known of it.
    ///
    /// Not while a picture is on its way on the window's own thread ([`Followed::PutOff`]):
    /// nothing is asked of the surface then, the set-up counts as neither a try nor a failure,
    /// and it is made by the drawing the picture's coming asks for.
    pub(crate) fn follow<T>(
        &mut self,
        set_up: &mut SetUp,
        window: (u32, u32),
        now: Instant,
        gone: impl FnOnce(P) -> T,
        configure: impl FnOnce(&S, &wgpu::SurfaceConfiguration) -> bool,
    ) -> Followed<T> {
        if !set_up.behind(window) {
            return Followed::Done(None);
        }
        self.look_for_late();
        if self.on_its_way() {
            return Followed::PutOff;
        }
        if !set_up.due(window, now) {
            return Followed::NotDue;
        }
        let mut let_go = None;
        set_up.follow(window, now, |config| {
            let_go = self.let_go().map(gone);
            configure(self.surface(), config)
        });
        Followed::Done(let_go)
    }

    /// When the window is to be drawn again for its surface's next set-up
    /// ([`SetUp::next_try`]). Not at all while a picture is on its way on the window's own
    /// thread: its coming asks for the drawing that makes the set-up, and a clock would only
    /// have the window laid out a frame apart for as long as the picture is late.
    pub(crate) fn next_try(&self, set_up: &SetUp, window: (u32, u32), now: Instant) -> Option<Instant> {
        if self.on_its_way() {
            return None;
        }
        set_up.next_try(window, now)
    }

    /// The window, seen, has waited [`STILL_LATE`] or longer for the picture still to come: how
    /// long, once for each such picture, for the log. A drawing looks at it, so it is said by
    /// the first drawing after that time.
    pub(crate) fn still_late(&mut self, now: Instant) -> Option<Duration> {
        let late = now.saturating_duration_since(self.late_since?);
        if late < STILL_LATE || self.still_said || !self.waiting() {
            return None;
        }
        self.still_said = true;
        Some(late)
    }

    /// Notes whether anybody can see the window. The wait of one shown again begins then: what was
    /// asked before is forgotten, and so is an answer kept that is no picture (`picture` says which
    /// is one). Otherwise a window minimised while its picture was late showed the picture before
    /// for a second more when it came back, taken for one that isn't being shown.
    pub(crate) fn hidden(&mut self, hidden: bool, picture: impl FnOnce(&P) -> bool) {
        if hidden == self.hidden {
            return;
        }
        self.hidden = hidden;
        self.late_since = None;
        self.next.forget();
        if self.kept.as_ref().is_some_and(|kept| !picture(kept)) {
            self.kept = None;
        }
    }

    /// Looks, without waiting, for a picture asked for before, and keeps it. Says whether it
    /// has come.
    fn look(&mut self) -> bool {
        match self.next.take(Duration::ZERO) {
            Next::Came(came) => {
                self.kept = Some(came);
                true
            }
            Next::NotYet => false,
        }
    }

    /// For a picture this thread looks for itself, called each time the thread is about to
    /// wait: looks for it once every [`LOOK_AGAIN`]. Nothing is laid out for a look. Nobody
    /// looks for a window that can't be seen: it is asked for when it is next drawn.
    ///
    /// Nor for a picture on its way on the window's own thread: that thread says when it has
    /// come, and no clock runs for it.
    pub(crate) fn look_again(&mut self, now: Instant) -> LookedAgain {
        if !self.waiting() || self.hidden || self.next.on_a_thread() {
            return LookedAgain::NotNeeded;
        }
        let due = self.looked.and_then(|looked| looked.checked_add(LOOK_AGAIN)).filter(|due| *due > now);
        if let Some(due) = due {
            return LookedAgain::NotYet(due);
        }
        self.looked = Some(now);
        if self.look() { LookedAgain::Came } else { LookedAgain::NotYet(now + LOOK_AGAIN) }
    }

    /// The picture that came and was kept, to let go just before the surface is set up. One still
    /// to come is given up too, where the window's thread looks for it itself: it is of the
    /// set-up before. One on its way on a thread of its own can't be given up, so no set-up is
    /// made then ([`Pictures::follow`], which alone calls this).
    ///
    /// Only there. A picture let go with no set-up after it is not given back to the window
    /// system on every graphics backend, and a window that lost two or so that way was left with
    /// none to draw into until its size changed. A new size does not always bring a set-up (the
    /// same size again, as a window restored has; a drag held back).
    fn let_go(&mut self) -> Option<P> {
        self.next.forget();
        self.kept.take()
    }

    /// The window's next picture: the one kept, or asked for now unless one is asked for
    /// already. Waited for [`WINDOW_WAIT`] at most when it is asked for now, not at all when it
    /// was at a drawing before (it has the window drawn again when it comes), and as long as it
    /// takes when it is the first.
    ///
    /// Only the first drawing waits so. A first picture that doesn't come in that time, on a
    /// thread of the window's own, is on its way like any other from then on: otherwise every
    /// drawing after it would hold the window's thread that long again, with the keys behind it.
    pub(crate) fn take(&mut self, now: Instant) -> Next<P> {
        let wait = window_wait(self.waiting(), self.answered, self.first_wait);
        self.from_before = self.kept.is_some() || self.next.waiting();
        let came = match self.kept.take() {
            Some(kept) => Next::Came(kept),
            None => self.next.take(wait),
        };
        self.looked = Some(now);
        self.answered = true;
        match came {
            Next::Came(_) => {}
            Next::NotYet if !self.hidden && self.late_since.is_none() => {
                (self.late_since, self.still_said) = (Some(now), false);
            }
            Next::NotYet => {}
        }
        came
    }

    /// What the drawing took was no picture: the window was covered when it was asked for. Asked
    /// at a drawing before, that says nothing of now: a window shown again while the answer was
    /// on its way on its own thread took it, was not drawn, and had asked for no other drawing
    /// than the clock's, up to a minute later. So one more is due, which asks afresh; an answer
    /// to this drawing's own asking is of now, and brings none.
    pub(crate) fn given_none(&mut self) {
        self.ask_afresh = self.from_before && !self.hidden;
    }

    /// Whether that drawing is due, said once.
    pub(crate) fn asks_afresh(&mut self) -> bool {
        std::mem::take(&mut self.ask_afresh)
    }

    /// How long the window, seen, waited for the picture that has come, if a drawing didn't get
    /// it in its wait. Said once.
    pub(crate) fn was_late(&mut self, now: Instant) -> Option<Duration> {
        self.late_since.take().map(|since| now.saturating_duration_since(since))
    }
}

/// Whether what came for the window is a picture to draw into.
pub(crate) fn is_picture((came, _): &WindowPicture) -> bool {
    use wgpu::CurrentSurfaceTexture::{Suboptimal, Success};
    matches!(came, Some(Success(_) | Suboptimal(_)))
}

/// What came of [`Pictures::follow`]; `T` is what was said of a picture let go for the set-up.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Followed<T> {
    /// The surface is set up for the window's size, or the set-up was tried: with what was said
    /// of the picture that came late and was let go for it, if there was one.
    Done(Option<T>),
    /// It is not yet the set-up's turn after a failure: looked at again at the next drawing.
    NotDue,
    /// A picture is on its way on the window's own thread: the set-up waits for it.
    PutOff,
}

/// How long a window that can be seen waits for a picture before the log says so: long past
/// any halt seen (a second), so it tells of a picture that may never come.
const STILL_LATE: Duration = Duration::from_secs(5);

/// The log's line for [`Pictures::still_late`].
pub(crate) fn still_late_words(waited: Duration) -> String {
    format!(
        "The operator's window has waited {:.0} s for its next picture, which is still to come. It shows the \
         picture before; keys and commands are answered as ever.",
        waited.as_secs_f64()
    )
}

/// What came of [`Pictures::look_again`].
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum LookedAgain {
    /// No picture is looked for on this thread.
    NotNeeded,
    /// It came: the window is to be drawn.
    Came,
    /// Look again then.
    NotYet(Instant),
}

/// How often the window's thread looks for a picture that is late, where it looks itself.
const LOOK_AGAIN: Duration = Duration::from_millis(8);

/// How long after the first look for it a picture is said not to have come: as long as the
/// graphics library waits for one.
const GIVEN_UP_AFTER: Duration = Duration::from_secs(1);

/// The operator's window's pictures, asked for as this system has it ([`asks`]). `came` is
/// called on the window's own thread, where it has one, when a picture a drawing stopped waiting
/// for has come: it should only have the window drawn, and return. Without it nothing could
/// wake the window for such a picture, so each drawing then asks itself. How it asks goes by the
/// `adapter` that draws: one that takes a lost one's place makes these anew.
pub(crate) fn window_pictures(
    surface: wgpu::Surface<'static>,
    adapter: &wgpu::Adapter,
    came: Option<Box<dyn Fn() + Send>>,
) -> WindowPictures {
    let ask = |surface: &wgpu::Surface<'static>| {
        let asking = Instant::now();
        // Testing aids: SOFTPRESENTER_WINDOW_PICTURE_LATE (see `late_aid`) and
        // SOFTPRESENTER_WINDOW_NOT_SHOWN (see `not_shown_aid`).
        std::thread::sleep(late_aid());
        late_fence_aid();
        let got = if not_shown_aid() {
            std::thread::sleep(Duration::from_secs(1));
            Some(wgpu::CurrentSurfaceTexture::Timeout)
        } else {
            crate::output::next_texture(surface)
        };
        (got, asking.elapsed())
    };
    let surface = Arc::new(surface);
    let adapter = adapter.get_info();
    let warp = cfg!(windows) && warp(adapter.backend, adapter.device_type);
    let asks = asks(warp);
    if warp {
        let how = if asks == Asks::HereForAsLong { "as long as it takes, up to a second" } else { "as asked for" };
        let words = format!("DirectX 12 draws in software: the operator's window waits for its next picture {how}.");
        crate::applog::event("window", &words);
    }
    Pictures::new(match (asks, came) {
        (Asks::OnItsThread, Some(came)) => NextPicture::asking(surface, ask, came),
        (Asks::HereForAsLong, _) | (Asks::OnItsThread, None) => NextPicture::asked_here(surface, ask),
        (Asks::HereBriefly, _) => {
            let late = std::sync::Mutex::new(Duration::ZERO);
            NextPicture::looked_for_here(surface, move |surface, look| {
                let mut late = late.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                if look.first {
                    // The same testing aids, played by the same rules: no look waits longer than
                    // it may.
                    *late = if not_shown_aid() { Duration::MAX } else { late_aid() };
                    late_fence_aid();
                }
                look_here(look, *late, |patience| ask_with(patience, surface))
            })
        }
    })
}

/// How long the graphics library may wait for a window's next picture, and whether DirectX 12
/// then goes on with it all the same, as it does unasked (our copy's `wgpu_hal::patience`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Patience {
    most: Duration,
    go_on: bool,
}

/// Asks the surface for its next picture with this patience.
fn ask_with(patience: Patience, surface: &wgpu::Surface<'static>) -> Option<wgpu::CurrentSurfaceTexture> {
    #[cfg(any(windows, target_os = "linux"))]
    {
        let Patience { most, go_on } = patience;
        wgpu::hal::patience::with(wgpu::hal::patience::Patience { most, go_on }, || {
            crate::output::next_texture(surface)
        })
    }
    // Metal's wait can't be shortened: this way is only for the tests there.
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = patience;
        crate::output::next_texture(surface)
    }
}

/// One look for the window's next picture on the window's own thread: no longer than it may
/// wait, `None` when it hasn't come. The look that reaches [`GIVEN_UP_AFTER`] ends it, with a
/// timeout if there is none (on DirectX 12 with the picture, as unasked). `late` is how long a
/// testing aid keeps the picture back.
fn look_here(
    look: Look,
    late: Duration,
    ask: impl FnOnce(Patience) -> Option<wgpu::CurrentSurfaceTexture>,
) -> Option<WindowPicture> {
    let left = GIVEN_UP_AFTER.saturating_sub(look.since);
    let last = look.wait >= left;
    let wait = look.wait.min(left);
    let held = late.saturating_sub(look.since);
    let looking = Instant::now();
    if held > wait {
        std::thread::sleep(wait);
        return last.then(|| (Some(wgpu::CurrentSurfaceTexture::Timeout), look.since + looking.elapsed()));
    }
    std::thread::sleep(held);
    let got = ask(Patience { most: wait.saturating_sub(held), go_on: last });
    if !last && matches!(got, Some(wgpu::CurrentSurfaceTexture::Timeout)) {
        return None;
    }
    Some((got, look.since + looking.elapsed()))
}

/// Says in the log that the operator's window, seen, waited this long for its next picture, and
/// counts it in the reports as a frame that took that long, which is what it was to whoever
/// looked at the window (and what it was counted as while the window's thread did the waiting).
/// At most one line a second, the next saying how many more there were.
pub(crate) fn came_late(waited: Duration, now: Instant) {
    static SAID: std::sync::Mutex<crate::applog::Sparing> =
        std::sync::Mutex::new(crate::applog::Sparing::new(Duration::from_secs(1)));
    let paint = crate::repaints::PaintTimes { acquire: waited, ..Default::default() };
    let steps = crate::reports::drawing::Steps { paint, ..Default::default() };
    crate::reports::stats::ui_frame(waited, &steps);
    let Ok(mut said) = SAID.lock() else { return };
    if let Some(unsaid) = said.told(now) {
        crate::applog::event("window", &came_late_words(waited, unsaid));
    }
}

/// The log's line for [`came_late`]; `unsaid` is how many more came late since the last line.
fn came_late_words(waited: Duration, unsaid: u32) -> String {
    let more = if unsaid > 0 { format!(" ({unsaid} more late since the last such line)") } else { String::new() };
    format!(
        "The operator's window was given its next picture after {:.0} ms{more}. It showed the picture before \
         until then; nothing else waited for it.",
        waited.as_secs_f64() * 1000.0
    )
}

/// How long a drawing waits now for the window's next picture: [`WINDOW_WAIT`] for one it asks
/// for, not at all for one asked for at a drawing before (`waiting`), and as long as it takes
/// for a surface that has never `answered` (`first`), as the window is shown with its first
/// picture in it.
fn window_wait(waiting: bool, answered: bool, first: Duration) -> Duration {
    match (answered, waiting) {
        (false, _) => first,
        (true, false) => WINDOW_WAIT,
        (true, true) => Duration::ZERO,
    }
}

/// How long the first drawing waits for the window's first picture: longer than the graphics
/// library waits where it stops waiting at all (a second).
const FIRST_WAIT: Duration = Duration::from_secs(60);

/// How the operator's window's next picture is asked for, and how long a drawing waits for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asks {
    /// On a thread of the window's own, waited for [`WINDOW_WAIT`] at most by the drawing; the
    /// thread says when a later one has come.
    OnItsThread,
    /// On the window's thread, [`WINDOW_WAIT`] at most, looking again until it comes.
    HereBriefly,
    /// On the window's thread, for as long as it takes, up to a second: as it once was
    /// everywhere, with the keys, `sp` and the screens' next slide behind it.
    HereForAsLong,
}

/// Whether this is DirectX 12 drawing in software (Windows' WARP).
fn warp(backend: wgpu::Backend, kind: wgpu::DeviceType) -> bool {
    backend == wgpu::Backend::Dx12 && kind == wgpu::DeviceType::Cpu
}

/// How this copy asks: briefly on the window's thread, but on a Mac on a thread of the window's
/// own, and with [`warp`] for as long as it takes (see the top of this file).
/// SOFTPRESENTER_WINDOW_WAITS says otherwise, with no new build, to compare them on one computer:
/// `1` for as long as it takes, which is the way back; `brief`; or `thread`, to try a Mac's way
/// elsewhere.
fn asks(warp: bool) -> Asks {
    let told = std::env::var("SOFTPRESENTER_WINDOW_WAITS").ok();
    asks_as_told(told.as_deref(), cfg!(target_os = "macos"), warp)
}

fn asks_as_told(told: Option<&str>, mac: bool, warp: bool) -> Asks {
    match told.map(|told| told.trim().to_ascii_lowercase()).as_deref() {
        None | Some("") if warp => Asks::HereForAsLong,
        None | Some("") if mac => Asks::OnItsThread,
        Some("thread") => Asks::OnItsThread,
        None | Some("" | "brief") => Asks::HereBriefly,
        Some(_) => Asks::HereForAsLong,
    }
}

/// Testing aid: SOFTPRESENTER_WINDOW_PICTURE_LATE=<ms> or <ms>@<seconds> has the operator's
/// window's next picture come that many milliseconds late, every time it is asked for, or with
/// seconds only the first one asked for after each that many seconds: as when the window
/// system, the driver or a busy GPU keeps a window's picture back for a moment, time after
/// time, though the window is shown. It works in a quiet run. What is held is the asking
/// itself, wherever it is done. How long the one asked for now is held.
fn late_aid() -> Duration {
    static AID: LateAid = LateAid::new("SOFTPRESENTER_WINDOW_PICTURE_LATE");
    AID.now()
}

/// Testing aid: SOFTPRESENTER_LATE_FENCE=<ms> or <ms>@<seconds> has the same pictures late inside
/// the graphics library, on Windows only: through Vulkan the picture is taken and its fence hasn't
/// come, through DirectX 12 the wait for it hasn't ended. That is what a real late picture does to
/// the library, which the aid above never reaches.
fn late_fence_aid() {
    #[cfg(windows)]
    {
        static AID: LateAid = LateAid::new("SOFTPRESENTER_LATE_FENCE");
        let late = AID.now();
        if !late.is_zero() {
            wgpu::hal::patience::next_picture_late(late);
        }
    }
}

/// A testing aid that has pictures come late ([`late_picture`]), and when it last did.
struct LateAid {
    name: &'static str,
    asked: std::sync::OnceLock<Option<(Duration, Option<Duration>)>>,
    last: std::sync::Mutex<Option<Instant>>,
}

impl LateAid {
    const fn new(name: &'static str) -> Self {
        LateAid { name, asked: std::sync::OnceLock::new(), last: std::sync::Mutex::new(None) }
    }

    /// How late the picture asked for now is to be.
    fn now(&self) -> Duration {
        let asked = self.asked.get_or_init(|| late_picture(&crate::testing_aids::var(self.name)?));
        let Some((late, every)) = *asked else { return Duration::ZERO };
        if let Some(every) = every {
            let Ok(mut last) = self.last.lock() else { return Duration::ZERO };
            let now = Instant::now();
            // The first of them one such while after the start, not as the window opens.
            let since = *last.get_or_insert(now);
            if now.saturating_duration_since(since) < every {
                return Duration::ZERO;
            }
            *last = Some(now);
        }
        late
    }
}

/// What SOFTPRESENTER_WINDOW_PICTURE_LATE asks for: how late, and how far apart (`None` for
/// every picture). `None` for anything but milliseconds over nought, and seconds over nought.
fn late_picture(asked: &str) -> Option<(Duration, Option<Duration>)> {
    let (late, every) = match asked.split_once('@') {
        Some((late, every)) => (late, Some(every)),
        None => (asked, None),
    };
    let late = Duration::from_millis(late.trim().parse().ok()?);
    let every = match every {
        Some(every) => {
            Some(Duration::try_from_secs_f32(every.trim().parse().ok()?).ok().filter(|every| !every.is_zero())?)
        }
        None => None,
    };
    (!late.is_zero()).then_some((late, every))
}

/// Testing aid: SOFTPRESENTER_WINDOW_NOT_SHOWN=<seconds> has the operator's window's surface
/// give no picture from that many seconds after the start: each time it is asked it waits a
/// second and gives none, as a Linux Wayland desktop does for a window it shows nowhere.
/// True when this asking is one of those; whoever asks waits the second.
pub(crate) fn not_shown_aid() -> bool {
    static FROM: std::sync::OnceLock<Option<Instant>> = std::sync::OnceLock::new();
    let from = FROM.get_or_init(|| {
        let after = crate::testing_aids::var("SOFTPRESENTER_WINDOW_NOT_SHOWN")?.trim().parse::<f32>().ok()?;
        Instant::now().checked_add(Duration::try_from_secs_f32(after).ok()?)
    });
    from.is_some_and(|from| Instant::now() >= from)
}

/// Sets up the surface of a window drawn with the interface toolkit, saying whether that worked.
pub(crate) fn set_up(
    device: &wgpu::Device,
    surface: &wgpu::Surface<'static>,
    config: &wgpu::SurfaceConfiguration,
) -> bool {
    if race_aid_loses() {
        crate::applog::event("window", "Testing aid: a set-up of the operator's window's surface was lost");
        return false;
    }
    let done = crate::output::configure(device, surface, config);
    // Said only for a set-up that worked after the ones the aid lost, never for the first.
    if done
        && race_aid_asked() > 0
        && RACE_LOST.load(Ordering::Relaxed) >= race_aid_asked()
        && !RACE_OVER.swap(true, Ordering::Relaxed)
    {
        crate::applog::event(
            "window",
            &format!(
                "Testing aid: the operator's window's surface follows its window again, at {}x{}",
                config.width, config.height
            ),
        );
    }
    done
}

/// Testing aid: SOFTPRESENTER_SURFACE_RACE=<n> has the operator's window's surface start at half
/// its window's size, as on Windows where a new window takes its size a moment after it opens,
/// and loses the next n set-ups of that window's surface (they are not made, and are said to
/// have failed), as when the screens' thread hands the GPU work at that moment time after
/// time. Screens and Settings are left alone. How many were asked for.
pub(crate) fn race_aid_asked() -> u32 {
    static ASKED: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *ASKED.get_or_init(|| {
        crate::testing_aids::var("SOFTPRESENTER_SURFACE_RACE").and_then(|n| n.trim().parse().ok()).unwrap_or(0)
    })
}

/// Testing aid: the size the operator's window's surface starts at for
/// SOFTPRESENTER_SURFACE_RACE, half its window's, said in the log; the window's own size
/// without the aid.
pub(crate) fn race_aid_start(window: (u32, u32)) -> (u32, u32) {
    let asked = race_aid_asked();
    if asked == 0 {
        return window;
    }
    let half = ((window.0 / 2).max(1), (window.1 / 2).max(1));
    crate::applog::event(
        "window",
        &format!(
            "Testing aid: the operator's window's surface starts at {}x{}, half its window's {}x{}, and its next \
             {asked} set-ups are lost.",
            half.0, half.1, window.0, window.1
        ),
    );
    half
}

/// Testing aid: notes, for SOFTPRESENTER_RESIZE_AID, when a frame was last drawn into the
/// operator's window's surface and at what size (see `resize_testing_aid`).
pub(crate) fn resize_aid_drew(size: [u32; 2]) {
    static ASKED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ASKED.get_or_init(|| crate::testing_aids::var("SOFTPRESENTER_RESIZE_AID").is_some())
        && let Ok(mut drawn) = RESIZE_AID_DRAWN.lock()
    {
        *drawn = Some((Instant::now(), size));
    }
}

/// Testing aid: what [`resize_aid_drew`] noted last.
pub(crate) fn resize_aid_drawn() -> Option<(Instant, [u32; 2])> {
    RESIZE_AID_DRAWN.lock().ok().and_then(|drawn| *drawn)
}

static RESIZE_AID_DRAWN: std::sync::Mutex<Option<(Instant, [u32; 2])>> = std::sync::Mutex::new(None);

/// Testing aid: says once, for SOFTPRESENTER_SURFACE_RACE, that a frame was drawn into the
/// operator's window's surface after its lost set-ups, and at what size, so a test knows the
/// window was really drawn (a window covered by others is given no picture on a Mac).
pub(crate) fn race_aid_drew(size: [u32; 2]) {
    if race_aid_asked() > 0 && RACE_OVER.load(Ordering::Relaxed) && !RACE_DREW.swap(true, Ordering::Relaxed) {
        crate::applog::event(
            "window",
            &format!("Testing aid: the operator's window was drawn at {}x{} after its lost set-ups", size[0], size[1]),
        );
    }
}

static RACE_DREW: AtomicBool = AtomicBool::new(false);
static RACE_LOST: AtomicU32 = AtomicU32::new(0);
static RACE_OVER: AtomicBool = AtomicBool::new(false);
/// False until the surface's first set-up, at half the window's size, has been made: that one
/// is never lost.
static RACE_STARTED: AtomicBool = AtomicBool::new(false);

/// True when the testing aid loses this set-up of the operator's window's surface (see
/// [`race_aid_asked`]).
fn race_aid_loses() -> bool {
    let asked = race_aid_asked();
    if asked == 0 || !RACE_STARTED.swap(true, Ordering::Relaxed) {
        return false;
    }
    RACE_LOST.try_update(Ordering::Relaxed, Ordering::Relaxed, |lost| (lost < asked).then_some(lost + 1)).is_ok()
}

/// What `PresentMode::AutoVsync`, which every window asks for, becomes on a surface that offers
/// these modes: the graphics library takes the first of FifoRelaxed and Fifo that is offered
/// (wgpu-core 30, `device/surface_config.rs`, `validate_surface_configuration`), and does not
/// say which it took. `None` where neither is offered (the library says every surface offers
/// Fifo).
pub(crate) fn auto_vsync_becomes(offered: &[wgpu::PresentMode]) -> Option<wgpu::PresentMode> {
    [wgpu::PresentMode::FifoRelaxed, wgpu::PresentMode::Fifo].into_iter().find(|mode| offered.contains(mode))
}

/// Whether the windows are a Wayland desktop's, noted once as the app starts.
static WAYLAND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

/// Notes, as the app starts, whether its windows are a Wayland desktop's.
pub(crate) fn note_wayland(wayland: bool) {
    let _ = WAYLAND.set(wayland);
}

fn on_wayland() -> bool {
    WAYLAND.get().copied().unwrap_or(false)
}

/// The present mode a window's surface is set up with, of those it offers.
///
/// Everywhere but on a Wayland desktop that is `AutoVsync`: each picture waits for the display.
/// On Wayland the graphics drivers' shared code keeps that promise by waiting, when a picture
/// is shown, for the desktop to say it has drawn the one before (Mesa, `wsi_common_wayland.c`,
/// `wsi_wl_swapchain_queue_present`: with no limit of time, unless the desktop offers the
/// `fifo-v1` protocol). A desktop says so only for a window it shows. So the second picture
/// shown in a window that is shown nowhere (covered, on another workspace, its display asleep)
/// never returned, with the graphics library's queue held: the screens' thread stood still in
/// it, the window's thread behind it at its next drawing, and `sp` and Quit with them (seen on
/// a desktop that shows one window at a time, for as long as it was watched). `Mailbox` never
/// waits there: a newer picture takes the place of one the desktop hasn't drawn yet, and
/// nothing is torn (a Wayland desktop shows whole pictures only). What keeps a window from
/// being drawn faster than its display is then the app's own: a screen's window is given its
/// pictures one refresh of its own display apart (`output::next_picture`, `Pace`), and the operator's window
/// is drawn at most 60 times a second by its own timer, as it always was. What that costs: a timer
/// is not the display, so now and then a picture of a fade or a video is shown for two
/// refreshes or not at all, on every Wayland desktop, also one where vsync would not have
/// waited for ever. Only a surface that offers Mailbox is helped: with OpenGL the graphics
/// library offers Fifo alone, so there nothing changes.
pub(crate) fn present_mode(offered: &[wgpu::PresentMode]) -> wgpu::PresentMode {
    present_mode_on(on_wayland(), offered)
}

/// The present mode the operator's window is given.
///
/// On an Intel Mac its pictures never wait for the display. They are drawn through the same graphics
/// queue as the screens' windows, and a picture that waited there for the display's next refresh
/// held up what the screens drew behind it: on two Intel Macs a video's every picture then took
/// a refresh longer (20 ms each where 4 were enough), so a video at 60 pictures a second showed
/// 28 of them, and one at 30 lost one a second. macOS puts a window's pictures on the display
/// whole either way. What keeps the window from being drawn faster than its display is then
/// [`Paced`]. Elsewhere it is given what a screen's window is: an Apple silicon Mac and a Windows
/// computer, their windows waiting as ever, lost under one in a hundred of that video's pictures.
///
/// Testing aid: SOFTPRESENTER_WINDOW_UNSYNCED=0 has an Intel Mac's window wait for the display as it
/// used to, and 1 has another system's not wait where its surface offers that.
pub(crate) fn operator_present_mode(offered: &[wgpu::PresentMode]) -> wgpu::PresentMode {
    let asked = crate::testing_aids::var("SOFTPRESENTER_WINDOW_UNSYNCED").map(|asked| asked.trim() != "0");
    operator_present_mode_on(asked.unwrap_or(INTEL_MAC), on_wayland(), offered)
}

/// This is the app for Intel Macs.
pub(crate) const INTEL_MAC: bool = cfg!(all(target_os = "macos", target_arch = "x86_64"));

fn operator_present_mode_on(unsynced: bool, wayland: bool, offered: &[wgpu::PresentMode]) -> wgpu::PresentMode {
    if unsynced && offered.contains(&wgpu::PresentMode::Immediate) {
        wgpu::PresentMode::Immediate
    } else {
        present_mode_on(wayland, offered)
    }
}

/// Keeps a window whose pictures don't wait for the display from being drawn more often than
/// the display shows them. Whatever asks for a drawing (the pointer moving, a new picture in the
/// preview, a fade), it is made at once when the last one is a refresh old, and otherwise when
/// it will be.
#[derive(Default)]
pub(crate) struct Paced {
    /// When the last drawing was made, or was due where it came a little late: so that drawings
    /// asked for all the time come one a refresh, not one a refresh and a bit.
    drawn: Option<Instant>,
    /// The display's refresh, and when it was last looked at.
    refresh: Option<(Duration, Instant)>,
}

/// How long a display's refresh is taken to be the same: a window may be dragged to another.
const REFRESH_LOOKED_AT_EVERY: Duration = Duration::from_secs(2);

impl Paced {
    /// A drawing is asked for `now`: `None` when it is to be made now, which is noted as done,
    /// and otherwise when it is due. `millihertz` tells the refresh rate of the display the
    /// window is on, if the system knows it.
    pub(crate) fn wait(&mut self, now: Instant, millihertz: impl FnOnce() -> Option<u32>) -> Option<Instant> {
        let refresh = match self.refresh {
            Some((refresh, at)) if now.saturating_duration_since(at) < REFRESH_LOOKED_AT_EVERY => refresh,
            _ => {
                let refresh = millihertz()
                    .filter(|rate| *rate > 0)
                    .map_or(FRAME, |rate| Duration::from_secs_f64(1000.0 / f64::from(rate)));
                self.refresh = Some((refresh, now));
                refresh
            }
        };
        let due = self.drawn.map(|drawn| drawn + refresh);
        if let Some(due) = due.filter(|due| *due > now) {
            return Some(due);
        }
        self.drawn = Some(due.filter(|due| now.duration_since(*due) < refresh / 2).unwrap_or(now));
        None
    }

    /// The next drawing is made whenever it is asked for: a new size, which macOS waits for, or
    /// a key that waits for the window.
    pub(crate) fn at_once(&mut self) {
        self.drawn = None;
    }
}

/// How long nothing was shown in the window for its next picture to come after a rest.
const RESTED: Duration = Duration::from_millis(100);
/// How long after a picture that came after a rest the window is drawn once more.
const SECOND_AFTER: Duration = Duration::from_millis(33);

/// Has a picture of the operator's window that came after a rest followed by one more, on an Intel
/// Mac.
///
/// There a picture shown by itself each second (a clock, a countdown) could leave the graphics
/// queue the window shares with the screens standing, so that a slide shown just after it came up
/// to a second late: on a 2015 iMac 12 of 30 slides, and none of 51 with each such picture shown
/// twice, 33 ms apart. Why macOS does that isn't known. A key pressed between the two, or within
/// some 50 ms of the second, wasn't measured, and may still meet it.
#[derive(Default)]
pub(crate) struct Paired {
    /// When a picture was last shown.
    shown: Option<Instant>,
    /// When the second one is due, while it is owed.
    second: Option<Instant>,
}

impl Paired {
    /// [`Paired::drawn`], for a drawing whose picture may still be on its way (`waiting`, see
    /// [`Pictures::waiting`]), as one is that its window's own thread waits for: whether anything
    /// was shown is known only at the drawing its coming asks for.
    ///
    /// Until then all stays as it was. The second is still owed, and still known as the second
    /// however late it comes; and once it is due no clock asks for it, as each drawing would only
    /// find that the picture hasn't come and ask for the next at once.
    pub(crate) fn drawing_done(
        &mut self,
        here: bool,
        shown: bool,
        waiting: bool,
        began: Instant,
        now: Instant,
    ) -> Option<Instant> {
        if waiting && !shown {
            return self.second.filter(|due| *due > now);
        }
        self.drawn(here, shown, began, now)
    }

    /// A drawing of the window that began at `began` is done, and `shown` says whether its picture
    /// was handed to the window system. Says when the window is to be drawn once more, while that
    /// is owed. `here` is [`pairs_here`].
    ///
    /// The second is known by being owed, not by the time since the first: where a drawing takes
    /// longer than [`RESTED`], each would else ask for another without end. It is tried once, so a
    /// window that was covered meanwhile isn't drawn again and again.
    pub(crate) fn drawn(&mut self, here: bool, shown: bool, began: Instant, now: Instant) -> Option<Instant> {
        if !here {
            return None;
        }
        match self.second {
            Some(due) if began >= due || (shown && now >= due) => self.second = None,
            Some(_) => {}
            None => {
                let rested = self.shown.is_none_or(|last| now.saturating_duration_since(last) > RESTED);
                self.second = (shown && rested).then(|| now + SECOND_AFTER);
            }
        }
        if shown {
            self.shown = Some(now);
        }
        self.second
    }
}

/// Whether the operator's window's pictures are [`Paired`]: on an Intel Mac.
///
/// Testing aid: SOFTPRESENTER_LONE_PICTURE=1 leaves a picture after a rest alone there too.
pub(crate) fn pairs_here() -> bool {
    static HERE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *HERE.get_or_init(|| pairs_on(INTEL_MAC, crate::testing_aids::var("SOFTPRESENTER_LONE_PICTURE").as_deref()))
}

fn pairs_on(intel_mac: bool, lone_picture: Option<&str>) -> bool {
    intel_mac && lone_picture.is_none_or(|asked| asked.trim() != "1")
}

fn present_mode_on(wayland: bool, offered: &[wgpu::PresentMode]) -> wgpu::PresentMode {
    if wayland && offered.contains(&wgpu::PresentMode::Mailbox) {
        wgpu::PresentMode::Mailbox
    } else {
        wgpu::PresentMode::AutoVsync
    }
}

/// [`present_modes_words`] for the operator's window ([`operator_present_mode`]).
pub(crate) fn operator_modes_words(offered: &[wgpu::PresentMode], size: (u32, u32)) -> String {
    let whose = "the operator's window";
    operator_modes_words_on(operator_present_mode(offered) == wgpu::PresentMode::Immediate, whose, offered, size)
}

fn operator_modes_words_on(unsynced: bool, whose: &str, offered: &[wgpu::PresentMode], size: (u32, u32)) -> String {
    if !unsynced {
        return present_modes_words(whose, offered, size);
    }
    let modes = offered.iter().map(|mode| format!("{mode:?}")).collect::<Vec<_>>().join(", ");
    format!(
        "{whose}: the surface offers the present modes [{modes}]; Immediate is asked for, so that its pictures never \
         hold up the screens', and it is drawn at most once a refresh; the window is {} x {}",
        size.0, size.1
    )
}

/// The log's line for the present modes a window's surface offers, and the one it is given, at
/// the size the surface is set up for.
pub(crate) fn present_modes_words(whose: &str, offered: &[wgpu::PresentMode], size: (u32, u32)) -> String {
    present_modes_words_on(on_wayland(), whose, offered, size)
}

fn present_modes_words_on(wayland: bool, whose: &str, offered: &[wgpu::PresentMode], (w, h): (u32, u32)) -> String {
    let modes = offered.iter().map(|mode| format!("{mode:?}")).collect::<Vec<_>>().join(", ");
    let becomes = match auto_vsync_becomes(offered) {
        Some(mode) => format!("{mode:?}"),
        None => "nothing the surface offers".to_owned(),
    };
    let given = match (wayland, present_mode_on(wayland, offered)) {
        (true, wgpu::PresentMode::Mailbox) => {
            "this is a Wayland desktop, so Mailbox is asked for, which never waits for the desktop to draw a window \
             it may not be showing"
                .to_owned()
        }
        (true, _) => format!(
            "this is a Wayland desktop and Mailbox is not offered, so AutoVsync is asked for, which works out to \
             {becomes}: while the desktop shows this window nowhere, SoftPresenter may stand still until it is \
             shown again"
        ),
        (false, _) => format!("AutoVsync is asked for, which works out to {becomes}"),
    };
    format!("{whose}: the surface offers the present modes [{modes}]; {given}; the window is {w} x {h}")
}

/// An adapter as the log names it among those listed.
pub(crate) struct Listed<'a> {
    pub name: &'a str,
    pub backend: wgpu::Backend,
    pub kind: wgpu::DeviceType,
    /// Whether it can draw to the operator's window: one that can't is never tried.
    pub draws: bool,
    /// Its driver's name and what the driver says of itself (its version), either empty where
    /// the backend doesn't say.
    pub driver: &'a str,
    pub driver_info: &'a str,
    /// The maker's and the chip's numbers (PCI ids): two PCs whose adapters have one name can
    /// have different chips, and different drivers.
    pub vendor: u32,
    pub device: u32,
}

/// The most of an error's text the log's line for software graphics carries.
const WHY_LONGEST: usize = 300;

/// Why no real graphics drew, for the log's line about software graphics, where it is known:
/// none was listed, those listed can't draw to the window, or each was refused a device
/// (`refused`: what each said, cut to `WHY_LONGEST` characters in all). `None` where the
/// graphics library made the choice itself (`all` false): the others were never listed.
pub(crate) fn why_software(listed: &[Listed<'_>], refused: &[String], all: bool) -> Option<String> {
    if !all {
        return None;
    }
    let real = listed.iter().filter(|adapter| !software_graphics(adapter.name, adapter.kind));
    let (real, drawing) = (real.clone().count(), real.filter(|adapter| adapter.draws).count());
    Some(if real == 0 {
        "no other graphics adapter was listed".to_owned()
    } else if drawing == 0 {
        format!("none of the {real} other adapters listed can draw to the window")
    } else if refused.is_empty() {
        format!("{drawing} other adapters could draw to the window, and none said why it made no device")
    } else {
        let said = refused.join("; ");
        let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
        let cut: String = said.chars().take(WHY_LONGEST).collect();
        let more = if cut.len() < said.len() { "…" } else { "" };
        format!("the other adapters were refused a device: {cut}{more}")
    })
}

/// The log's line when the graphics chosen are software graphics.
pub(crate) fn software_words(name: &str, why: Option<&str>) -> String {
    let why = why.map(|why| format!(". Why: {why}")).unwrap_or_default();
    format!(
        "This computer draws with software graphics ({name}): no graphics card or chip does the drawing, so \
         everything is slower{why}"
    )
}

/// The log's line for the adapters the graphics were chosen among, in the order they were to be
/// tried, with the one chosen marked (`chosen`: its place in `listed`). `all` is false where
/// the graphics library made its own choice and the others were never listed (a Mac, Linux,
/// and any system when the person chose with `WGPU_BACKEND` and the like).
pub(crate) fn adapters_words(listed: &[Listed<'_>], chosen: Option<usize>, all: bool) -> String {
    let each = listed
        .iter()
        .enumerate()
        .map(|(at, adapter)| {
            let mark = if chosen == Some(at) {
                " <- chosen"
            } else if !adapter.draws {
                " (can't draw to the window)"
            } else {
                ""
            };
            let driver = [adapter.driver.trim(), adapter.driver_info.trim()]
                .into_iter()
                .filter(|said| !said.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            let driver = if driver.is_empty() { "no driver named".to_owned() } else { format!("driver {driver}") };
            format!(
                "{}. {} ({:?}, {:?}, {driver}, ids {:04x}:{:04x}){mark}",
                at + 1,
                adapter.name,
                adapter.backend,
                adapter.kind,
                adapter.vendor,
                adapter.device
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    if all {
        format!("adapters listed, in the order tried: {each}")
    } else {
        format!("the graphics library's own choice, the others not listed: {each}")
    }
}

/// True for graphics that work every picture out on the processor: any the graphics library
/// says are (`DeviceType::Cpu`), and those known by their names where OpenGL, which cannot
/// say, shows them as another kind (Windows' software graphics, Mesa's, SwiftShader).
pub(crate) fn software_graphics(name: &str, kind: wgpu::DeviceType) -> bool {
    sp_render::vello::util::runs_on_processor(name, kind)
}

/// How long a window has to keep its size for a drag to count as at rest.
pub(crate) const SETTLE: Duration = Duration::from_millis(120);
/// The longest a drag that is held back and never rests goes without a size taken on, where the
/// window is shown nothing meanwhile: so it doesn't look as if it had stopped.
const LONGEST_HELD: Duration = Duration::from_secs(2);

/// When a new size of the operator's window is taken on; `None` for at once, as it is unless the
/// drag is held back: because a set-up took long, or because the window is
/// [`shown_only_when_it_fits`], where every drag is. Held back, that is once the size, which came
/// at `changed`, has kept for [`SETTLE`]. `waiting_since`, given only for such a window, is when the surface was first behind since its last
/// set-up ended: [`LONGEST_HELD`] after that a size is taken on all the same.
///
/// No more often: each set-up is another chance for a driver to hold the window's thread (on an
/// Intel UHD 770 with Vulkan, 1 in 40 took half a second or a whole one).
pub(crate) fn taken_on_at(held_back: bool, changed: Instant, waiting_since: Option<Instant>) -> Option<Instant> {
    let rests = changed + SETTLE;
    held_back.then(|| waiting_since.map_or(rests, |since| rests.min(since + LONGEST_HELD)))
}

/// Whether the operator's window is shown nothing while its surface has another size than it, and
/// every drag held back from its first size on, so that it never shows a picture of a size it no
/// longer has: with Vulkan on Windows, where a driver may still copy such a picture into the
/// window on a thread of its own as the size changes again.
pub(crate) fn shown_only_when_it_fits(backend: wgpu::Backend) -> bool {
    cfg!(windows) && backend == wgpu::Backend::Vulkan
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How the set-ups of a window go.
    #[derive(Clone, Copy)]
    struct Way {
        /// How long each takes, in milliseconds.
        took: u64,
        /// The window is shown only pictures of its own size.
        only_when_it_fits: bool,
        /// Drawings come every 4 ms, not only with a new size and when the rule asks for one.
        drawn_all_the_time: bool,
    }

    const SLOW: Way = Way { took: 20, only_when_it_fits: true, drawn_all_the_time: true };

    /// Gives a window whose surface has the size 0 these sizes, each with its time (in
    /// milliseconds), and goes by the rule for a long time after. Returns its set-ups: when each
    /// was made, and at which size.
    fn set_ups(sizes: &[(u64, u32)], way: Way) -> Vec<(u64, u32)> {
        let start = Instant::now();
        let ms = |ms| start + Duration::from_millis(ms);
        let (mut has, mut made) = (0, Vec::new());
        let (mut held_back, mut waiting, mut heard, mut wake) = (false, None, 0, None);
        let (mut now, end) = (0, sizes.last().expect("a size").0 + 10_000);
        while now < end {
            let told = sizes.iter().filter(|(at, _)| *at <= now).count();
            let comes = told > heard || wake.is_some_and(|at| at <= ms(now));
            if told > 0 && (comes || way.drawn_all_the_time) {
                let (changed, size) = sizes[told - 1];
                let pending = told > heard || waiting.is_some();
                (heard, wake) = (told, None);
                held_back |= pending && way.only_when_it_fits;
                if pending {
                    let since = *waiting.get_or_insert(ms(now));
                    let at = taken_on_at(held_back, ms(changed), way.only_when_it_fits.then_some(since));
                    if at.is_none_or(|at| at <= ms(now)) {
                        waiting = None;
                        if size != has {
                            made.push((now, size));
                            has = size;
                            now += way.took;
                            held_back = way.took > 8;
                        }
                    } else {
                        wake = at;
                    }
                }
            }
            now += if way.drawn_all_the_time { 4 } else { 1 };
        }
        assert_eq!(has, sizes[sizes.len() - 1].1, "the last size is always taken on");
        made
    }

    /// A new size every 16 ms, for this long.
    fn drag(lasts: u64) -> Vec<(u64, u32)> {
        (0..=lasts / 16).map(|n| (n * 16, n as u32 + 1)).collect()
    }

    #[test]
    fn one_new_size_is_taken_on_once_soon_after_it_came() {
        // Maximised, put back, snapped to a side, moved to another display.
        for took in [20, 45, 500, 1000] {
            let made = set_ups(&[(0, 7), (5000, 9)], Way { took, ..SLOW });
            assert_eq!(made.iter().map(|(_, size)| *size).collect::<Vec<_>>(), [7, 9], "{took} ms: {made:?}");
            assert!((120..=124).contains(&made[0].0) && (5120..=5124).contains(&made[1].0), "{took} ms: {made:?}");
        }
    }

    #[test]
    fn a_drag_has_one_set_up_once_it_rests() {
        for lasts in [16, 400, 1800] {
            let (sizes, made) = (drag(lasts), set_ups(&drag(lasts), SLOW));
            let (rests, last) = sizes[sizes.len() - 1];
            assert_eq!(made.len(), 1, "{lasts} ms: {made:?}");
            assert!(made[0].1 == last && (rests + 120..=rests + 124).contains(&made[0].0), "{lasts} ms: {made:?}");
        }
        // Where pictures of another size may be shown: the first size as well, as ever.
        assert_eq!(set_ups(&drag(1800), Way { only_when_it_fits: false, ..SLOW }).len(), 2);
    }

    #[test]
    fn a_size_that_never_rests_is_taken_on_every_two_seconds_from_the_last_ones_end() {
        for took in [20, 500, 1000] {
            let made = set_ups(&drag(20_000), Way { took, ..SLOW });
            assert!((2000..=2004).contains(&made[0].0), "{took} ms: {made:?}");
            // (The last one comes as the size rests.)
            let (_, during) = made.split_last().expect("some");
            assert!(during.len() >= 6 && made.len() <= 11, "{took} ms: {made:?}");
            assert!(during.windows(2).all(|two| two[1].0 >= two[0].0 + took + 2000), "{took} ms: {made:?}");
        }
    }

    #[test]
    fn a_size_that_comes_back_to_the_surfaces_own_is_not_set_up() {
        let made = set_ups(&[(0, 5), (16, 6), (32, 0)], SLOW);
        assert!(made.is_empty(), "{made:?}");
    }

    #[test]
    fn the_last_size_is_taken_on_with_nothing_else_to_wake_the_window() {
        let still = Way { drawn_all_the_time: false, ..SLOW };
        assert_eq!(set_ups(&[(0, 7)], still), [(120, 7)]);
        assert_eq!(set_ups(&drag(160), still), [(280, 11)]);
    }

    #[test]
    fn a_drag_is_followed_live_only_where_pictures_of_another_size_may_be_shown() {
        // However quick its set-ups are: one of them says nothing of the next.
        let quick = Way { took: 2, ..SLOW };
        assert_eq!(set_ups(&drag(1600), quick).len(), 1);
        let live = Way { only_when_it_fits: false, ..quick };
        assert!(set_ups(&drag(1600), live).len() > 80);
        assert_eq!(set_ups(&[(0, 7)], live), [(0, 7)], "one size, at once");
    }

    #[test]
    fn a_window_fits_its_surface_only_at_its_own_size() {
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: wgpu::TextureFormat::Bgra8Unorm,
            width: 800,
            height: 600,
            present_mode: wgpu::PresentMode::Fifo,
            color_space: wgpu::SurfaceColorSpace::Auto,
            desired_maximum_frame_latency: 2,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![],
        };
        let set_up = SetUp::new(config, 1000, Instant::now(), |_| true);
        assert!(set_up.fits((800, 600)) && !set_up.fits((800, 601)) && !set_up.fits((1200, 600)));
        assert!(set_up.fits((0, 0)), "minimised: nothing to wait for");
    }

    #[test]
    fn a_picture_is_out_after_two_refreshes_of_its_own_display() {
        let ms = |refresh| out_after(refresh).as_secs_f64() * 1000.0;
        assert!((ms(Some(60_000)) - 33.3).abs() < 0.1);
        assert!((ms(Some(30_000)) - 66.7).abs() < 0.1);
        assert!((ms(Some(144_000)) - 13.9).abs() < 0.1);
        assert_eq!(ms(Some(10_000)), 100.0, "no longer than a tenth of a second");
        assert!((ms(None) - 33.3).abs() < 0.1 && ms(Some(0)) == ms(None), "not said: as at 60");
    }

    #[test]
    fn in_mid_drag_only_the_drawing_that_took_a_size_on_is_shown() {
        let mut set_up = SetUp::new(config(800, 600), 8192, Instant::now(), |_| true);
        let (own, other) = ((800, 600), (801, 600));
        // (dragging, took a size on)
        for dragging in [false, true] {
            for took_on in [false, true] {
                assert_eq!(set_up.showing(other, dragging, took_on), Showing::Later, "never at another size");
                assert_eq!(set_up.showing((0, 0), dragging, took_on), Showing::Minimised);
            }
        }
        assert_eq!(set_up.showing(own, true, false), Showing::Later, "its next size may be on its way");
        assert_eq!(set_up.showing(own, true, true), Showing::ThenRest);
        assert_eq!(set_up.showing(own, false, false), Showing::Now);
        assert_eq!(set_up.showing(own, false, true), Showing::Now, "a size that has rested");
        // A set-up that was lost has nothing to show.
        set_up.refused();
        assert_eq!(set_up.showing(own, true, true), Showing::Later);
    }

    #[test]
    fn a_drawing_waits_for_the_picture_it_asks_for_and_only_looks_for_one_asked_before() {
        assert_eq!(window_wait(false, true, FIRST_WAIT), WINDOW_WAIT);
        assert_eq!(window_wait(true, true, FIRST_WAIT), Duration::ZERO);
        // Longer than a refresh of the slowest display, so a shown window is paced as before.
        assert!(WINDOW_WAIT > Duration::from_millis(42));
        // The first past the second the graphics library waits at most where it stops at all.
        assert!(window_wait(false, false, FIRST_WAIT) > Duration::from_secs(1));
        assert_eq!(window_wait(true, false, FIRST_WAIT), FIRST_WAIT);
    }

    /// A drawing waits for as long as it takes only where DirectX 12 draws in software, or where
    /// that is asked for: a Mac asks on a thread of the window's own, the others look briefly on
    /// the window's thread.
    #[test]
    fn no_window_waits_for_its_picture_as_long_as_it_takes_but_in_software_or_asked_to() {
        for unsaid in [None, Some(""), Some(" ")] {
            assert_eq!(asks_as_told(unsaid, true, false), Asks::OnItsThread);
            assert_eq!(asks_as_told(unsaid, false, false), Asks::HereBriefly);
            assert_eq!(asks_as_told(unsaid, false, true), Asks::HereForAsLong);
        }
        for (mac, warp) in [(true, false), (false, false), (false, true)] {
            assert_eq!(asks_as_told(Some("1"), mac, warp), Asks::HereForAsLong, "the way back");
            assert_eq!(asks_as_told(Some("on"), mac, warp), Asks::HereForAsLong);
            assert_eq!(asks_as_told(Some("Brief"), mac, warp), Asks::HereBriefly);
            assert_eq!(asks_as_told(Some(" Thread "), mac, warp), Asks::OnItsThread);
        }
        use wgpu::{Backend, DeviceType};
        assert!(warp(Backend::Dx12, DeviceType::Cpu));
        assert!(!warp(Backend::Dx12, DeviceType::IntegratedGpu) && !warp(Backend::Dx12, DeviceType::DiscreteGpu));
        assert!(!warp(Backend::Vulkan, DeviceType::Cpu), "Linux in software looks briefly");
    }

    /// Pictures asked for on a thread of the window's own, as a Mac's are: numbered, each coming
    /// only when the test lets it (by the first of the two channels), with the thread's word
    /// that one came late (by the second). The thread ends when the test has gone, whatever it
    /// was waiting for, so no test of these can leave it standing.
    fn on_a_thread() -> (Pictures<(), u32>, std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<()>) {
        let (let_come, held_back) = std::sync::mpsc::channel::<()>();
        let held_back = std::sync::Mutex::new(held_back);
        let count = AtomicU32::new(0);
        let (tell, told) = std::sync::mpsc::channel::<()>();
        let ask = move |(): &()| {
            let _ = held_back.lock().unwrap_or_else(std::sync::PoisonError::into_inner).recv();
            count.fetch_add(1, Ordering::SeqCst) + 1
        };
        let next = NextPicture::asking(Arc::new(()), ask, move || {
            let _ = tell.send(());
        });
        (Pictures::new(next), let_come, told)
    }

    /// How long a test waits for the window's thread to say something before it fails.
    const TOLD_WITHIN: Duration = Duration::from_secs(5);

    /// A Mac's way: a picture that is late holds the drawing that asked for it a short while,
    /// once; no clock looks for it again; and its coming has the window drawn, once.
    #[test]
    fn a_picture_late_on_the_windows_own_thread_holds_one_drawing_briefly_and_wakes_the_window_once() {
        let (mut pictures, let_come, told) = on_a_thread();
        assert!(!pictures.on_its_way());
        let_come.send(()).unwrap();
        assert!(matches!(pictures.take(Instant::now()), Next::Came(1)), "the first is waited for");
        // The next one is late.
        let asked = Instant::now();
        assert!(matches!(pictures.take(asked), Next::NotYet));
        let held = asked.elapsed();
        assert!(held >= WINDOW_WAIT && held < WINDOW_WAIT * 10, "the drawing that asked was held {held:?}");
        assert!(pictures.waiting() && pictures.on_its_way());
        assert_eq!(pictures.look_again(Instant::now()), LookedAgain::NotNeeded, "no clock runs for it");
        // The drawings after it don't wait at all.
        let again = Instant::now();
        assert!(matches!(pictures.take(again), Next::NotYet));
        // (Wide, for a busy computer: the picture is held for as long as the test likes.)
        assert!(again.elapsed() < WINDOW_WAIT * 10, "a later drawing was held {:?}", again.elapsed());
        assert_eq!(pictures.look_again(Instant::now()), LookedAgain::NotNeeded);
        assert!(told.try_recv().is_err(), "nothing to tell of yet");
        // It comes: the window is told, and until it has looked the picture counts as on its way.
        let_come.send(()).unwrap();
        told.recv_timeout(TOLD_WITHIN).expect("told that the picture has come");
        assert!(pictures.on_its_way());
        pictures.look_for_late();
        assert!(!pictures.on_its_way() && !pictures.waiting());
        assert!(matches!(pictures.take(Instant::now()), Next::Came(2)), "the picture that came, not another");
        assert!(pictures.was_late(Instant::now()).is_some_and(|late| late >= WINDOW_WAIT));
        assert!(told.recv_timeout(Duration::from_millis(100)).is_err(), "told once");
    }

    /// A Mac's window covered while its picture is on its way and shown again before "covered" has
    /// come: that answer is of before, and the one drawing it brings is followed by another, which
    /// asks afresh. An answer to a drawing's own asking brings none, nor does any while the window
    /// can't be seen.
    #[test]
    fn a_window_shown_again_before_its_old_answer_came_is_drawn_once_more() {
        let (mut pictures, let_come, told) = on_a_thread();
        let_come.send(()).unwrap();
        assert!(matches!(pictures.take(Instant::now()), Next::Came(1)));
        pictures.given_none();
        assert!(!pictures.asks_afresh(), "asked for by this very drawing");
        for hidden in [false, true] {
            assert!(matches!(pictures.take(Instant::now()), Next::NotYet));
            pictures.hidden(true, |_| false);
            pictures.hidden(hidden, |_| false);
            let_come.send(()).unwrap();
            told.recv_timeout(TOLD_WITHIN).expect("told that it has come");
            assert!(matches!(pictures.take(Instant::now()), Next::Came(_)));
            pictures.given_none();
            assert_eq!(pictures.asks_afresh(), !hidden);
            assert!(!pictures.asks_afresh(), "once");
        }
    }

    /// A Mac's window given a new size while its picture is late, and then told nothing more.
    /// The set-up is put off, as the window's thread has the surface: nothing is asked of the
    /// surface, it counts as no try, and no clock asks for a drawing. The one drawing the
    /// picture's coming asks for then lets the picture go, sets the surface up, and the window
    /// has its size. (Put off again at that drawing, with no clock running, the window stayed at
    /// its old size until something else had it drawn.)
    #[test]
    fn a_new_size_while_a_picture_is_on_its_way_is_taken_on_by_the_drawing_its_coming_asks_for() {
        let (mut pictures, let_come, told) = on_a_thread();
        let start = Instant::now();
        let surface = std::cell::RefCell::new(Surface { real: None, tries: 0 });
        let mut set_up = SetUp::new(config(800, 600), 8192, start, surface.borrow_mut().set_up(true));
        let_come.send(()).unwrap();
        assert!(matches!(pictures.take(start), Next::Came(1)));
        assert!(matches!(pictures.take(start), Next::NotYet));
        // What is done at a drawing, in the order it was done.
        let done = std::cell::RefCell::new(Vec::new());
        let follow = |pictures: &mut Pictures<(), u32>, set_up: &mut SetUp, size, now, works: bool| {
            let gone = |picture: u32| {
                done.borrow_mut().push("let go");
                picture
            };
            pictures.follow(set_up, size, now, gone, |_, config| {
                done.borrow_mut().push("set up");
                surface.borrow_mut().set_up(works)(config)
            })
        };
        // The new size: put off.
        const NEW: (u32, u32) = (1000, 700);
        assert_eq!(follow(&mut pictures, &mut set_up, NEW, start, true), Followed::PutOff);
        assert!(done.borrow().is_empty(), "nothing was asked of the surface: {:?}", done.borrow());
        assert_eq!((set_up.size(), set_up.drawable()), ((800, 600), true));
        assert!(set_up.due(NEW, start), "put off, not tried: it is due as soon as the picture has come");
        assert_eq!(pictures.next_try(&set_up, NEW, start), None, "a set-up put off asks for no drawing");
        assert!(set_up.next_try(NEW, start).is_some(), "which the set-up's own clock would, every frame");
        // The picture comes, and the window is told nothing else: the one drawing that asks for.
        let_come.send(()).unwrap();
        told.recv_timeout(TOLD_WITHIN).expect("told that the picture has come");
        let drawing = start + FRAME;
        assert_eq!(follow(&mut pictures, &mut set_up, NEW, drawing, true), Followed::Done(Some(2)));
        assert_eq!(*done.borrow(), ["let go", "set up"], "the picture of the size before goes first");
        assert_eq!((set_up.size(), surface.borrow().real), (NEW, Some(NEW)));
        assert!(!pictures.on_its_way() && !pictures.waiting());
        assert_eq!(pictures.next_try(&set_up, NEW, drawing), None, "nothing is left to do");
        // With nothing on its way a set-up that is lost is tried again by the clock, as ever.
        const NEXT: (u32, u32) = (1200, 800);
        assert_eq!(follow(&mut pictures, &mut set_up, NEXT, drawing, false), Followed::Done(None));
        assert_eq!(pictures.next_try(&set_up, NEXT, drawing), set_up.next_try(NEXT, drawing));
        assert!(pictures.next_try(&set_up, NEXT, drawing).is_some());
        assert_eq!(follow(&mut pictures, &mut set_up, NEXT, drawing + SECOND, true), Followed::Done(None));
        assert_eq!(set_up.size(), NEXT);
        // And a window at its surface's size has nothing put off, whatever is on its way.
        assert!(matches!(pictures.take(drawing), Next::NotYet));
        assert_eq!(follow(&mut pictures, &mut set_up, NEXT, drawing + SECOND, true), Followed::Done(None));
    }

    /// A window whose first picture never comes holds its thread once, at the first drawing, and
    /// not again: from the second drawing on that picture is on its way like any other, and its
    /// coming has the window drawn. (Each drawing waited the whole first wait anew, a minute at
    /// a time, with the keys behind it.)
    #[test]
    fn a_first_picture_that_does_not_come_holds_only_the_first_drawing() {
        const FIRST: Duration = Duration::from_secs(2);
        let (mut pictures, let_come, told) = on_a_thread();
        pictures.first_wait = FIRST;
        let first = Instant::now();
        assert!(matches!(pictures.take(first), Next::NotYet));
        assert!(first.elapsed() >= FIRST, "the first drawing waits for the window's first picture");
        assert!(pictures.on_its_way());
        // The second drawing, and the third: not held that long again (half of it, to be wide).
        for _ in 0..2 {
            let drawing = Instant::now();
            assert!(matches!(pictures.take(drawing), Next::NotYet));
            assert!(drawing.elapsed() < FIRST / 2, "a later drawing was held {:?}", drawing.elapsed());
        }
        let_come.send(()).unwrap();
        told.recv_timeout(TOLD_WITHIN).expect("told that the first picture has come");
        assert!(matches!(pictures.take(Instant::now()), Next::Came(1)));
    }

    /// A window that goes (at quit) with a picture still on its way on its own thread goes at
    /// once: that thread is never waited for, however long the window system keeps it.
    #[test]
    fn a_window_goes_at_once_with_a_picture_on_its_way_on_its_own_thread() {
        let (mut pictures, let_come, _told) = on_a_thread();
        let_come.send(()).unwrap();
        assert!(matches!(pictures.take(Instant::now()), Next::Came(1)));
        assert!(matches!(pictures.take(Instant::now()), Next::NotYet));
        let going = Instant::now();
        drop(pictures);
        assert!(going.elapsed() < Duration::from_millis(500), "going waited {:?} for the thread", going.elapsed());
        // (The picture never came: the thread ends as the test lets go of its end.)
    }

    /// A picture a window that is seen has waited five seconds for is said in the log, once.
    #[test]
    fn a_picture_that_stays_out_for_seconds_is_said_once() {
        let (mut pictures, let_come, _told) = on_a_thread();
        let start = Instant::now();
        assert_eq!(pictures.still_late(start + STILL_LATE), None, "none was asked for");
        let_come.send(()).unwrap();
        assert!(matches!(pictures.take(start), Next::Came(1)));
        assert!(matches!(pictures.take(start), Next::NotYet));
        assert_eq!(pictures.still_late(start + STILL_LATE - Duration::from_millis(1)), None);
        assert_eq!(pictures.still_late(start + STILL_LATE), Some(STILL_LATE));
        assert_eq!(pictures.still_late(start + STILL_LATE * 2), None, "once");
        assert_eq!(
            still_late_words(Duration::from_millis(5200)),
            "The operator's window has waited 5 s for its next picture, which is still to come. It shows the \
             picture before; keys and commands are answered as ever."
        );
    }

    /// Pictures looked for on this thread, each ready `late` after the first look for it, and
    /// numbered.
    fn looked_for(late: Duration) -> Pictures<(), u32> {
        let count = AtomicU32::new(0);
        Pictures::new(NextPicture::looked_for_here(Arc::new(()), move |(): &(), look: Look| {
            let left = late.saturating_sub(look.since);
            std::thread::sleep(left.min(look.wait));
            (left <= look.wait).then(|| count.fetch_add(1, Ordering::SeqCst) + 1)
        }))
    }

    /// Where the window's thread looks for the picture itself, one that is late holds it a short
    /// while too, once, and it is found between the thread's other work, with nothing on its way
    /// on another thread meanwhile.
    #[test]
    fn a_late_picture_looked_for_on_the_windows_thread_holds_it_a_short_while_too() {
        const LATE: Duration = Duration::from_millis(400);
        let mut pictures = looked_for(LATE);
        assert_eq!(pictures.look_again(Instant::now()), LookedAgain::NotNeeded, "none was asked for");
        assert!(matches!(pictures.take(Instant::now()), Next::Came(1)), "the first is waited for");
        let asked = Instant::now();
        assert!(matches!(pictures.take(asked), Next::NotYet));
        assert!(asked.elapsed() < LATE / 2, "the drawing that asked was held {:?}", asked.elapsed());
        let (mut looks, mut longest) = (0, Duration::ZERO);
        loop {
            let looking = Instant::now();
            let said = pictures.look_again(looking);
            longest = longest.max(looking.elapsed());
            match said {
                LookedAgain::Came => break,
                LookedAgain::NotYet(at) => {
                    assert!(at > looking && at <= looking + LOOK_AGAIN);
                    std::thread::sleep(at.saturating_duration_since(Instant::now()));
                }
                LookedAgain::NotNeeded => panic!("it is still to come"),
            }
            looks += 1;
            assert!(asked.elapsed() < Duration::from_secs(10), "it came");
        }
        assert!(asked.elapsed() >= LATE);
        // (Wide, for a busy computer: a look that waited for the picture took most of `LATE`.)
        assert!(looks > 1 && longest < LATE / 2, "{looks} looks, the longest {longest:?}");
        assert!(matches!(pictures.take(Instant::now()), Next::Came(2)), "kept until the window is drawn");
        assert!(pictures.was_late(Instant::now()).is_some_and(|late| late >= LATE));
        // One nobody can see is not looked for, and a set-up doesn't wait for one.
        assert!(matches!(pictures.take(Instant::now()), Next::NotYet));
        pictures.hidden(true, |_| true);
        assert_eq!(pictures.look_again(Instant::now()), LookedAgain::NotNeeded);
        pictures.hidden(false, |_| true);
        assert!(!pictures.waiting() && pictures.let_go().is_none());
    }

    /// Hidden while its picture is late, a window begins anew when it is shown: the time it was
    /// hidden doesn't count as waiting, and "none came" from before isn't taken for an answer.
    /// Before, the first drawing after it was given up at once, and the old picture stayed.
    #[test]
    fn a_window_shown_again_asks_for_its_picture_anew() {
        const LATE: Duration = Duration::from_millis(300);
        let first_looks = Arc::new(AtomicU32::new(0));
        let look = {
            let first_looks = first_looks.clone();
            move |(): &(), look: Look| {
                first_looks.fetch_add(u32::from(look.first), Ordering::SeqCst);
                (look.since >= LATE || look.wait >= LATE).then_some(false)
            }
        };
        let mut pictures = Pictures::new(NextPicture::looked_for_here(Arc::new(()), look));
        let is_one = |came: &bool| *came;
        assert!(matches!(pictures.take(Instant::now()), Next::Came(false)));
        assert!(matches!(pictures.take(Instant::now()), Next::NotYet));
        pictures.hidden(true, is_one);
        std::thread::sleep(LATE);
        pictures.hidden(false, is_one);
        assert!(matches!(pictures.take(Instant::now()), Next::NotYet), "a new asking, not the end of the old one");
        assert_eq!(first_looks.load(Ordering::SeqCst), 3);
        // Kept, and not a picture: dropped as the window is hidden. One that is, stays.
        for (picture, kept) in [(false, false), (true, true)] {
            pictures.kept = Some(picture);
            pictures.hidden(true, is_one);
            assert_eq!(pictures.kept.is_some(), kept);
            pictures.hidden(false, is_one);
            pictures.kept = None;
        }
    }

    /// A computer whose every picture takes longer than a drawing waits still has every one of
    /// them drawn: the window is slow, never frozen. Ten pictures 130 ms late come in about the
    /// time ten such pictures take, and none is skipped.
    #[test]
    fn a_slow_computers_window_is_given_every_picture() {
        const LATE: Duration = Duration::from_millis(130);
        let mut pictures = looked_for(LATE);
        let began = Instant::now();
        for wanted in 1..=10 {
            loop {
                match pictures.take(Instant::now()) {
                    Next::Came(came) => {
                        assert_eq!(came, wanted);
                        break;
                    }
                    Next::NotYet => {
                        while let LookedAgain::NotYet(at) = pictures.look_again(Instant::now()) {
                            std::thread::sleep(at.saturating_duration_since(Instant::now()));
                        }
                    }
                }
            }
        }
        let took = began.elapsed();
        assert!(took >= LATE * 10 && took < LATE * 20, "ten pictures took {took:?}");
    }

    /// What one look asks of the graphics library, and what it makes of the answer.
    #[test]
    fn a_look_waits_no_longer_than_it_may_and_the_last_ends_it() {
        let timeout = || Some(wgpu::CurrentSurfaceTexture::Timeout);
        let ms = Duration::from_millis;
        let look = |since: u64, wait: u64| Look { first: since == 0, since: ms(since), wait: ms(wait) };
        let asked = std::cell::Cell::new(None);
        let ask = |patience| {
            asked.set(Some(patience));
            timeout()
        };
        assert!(look_here(look(0, 50), ms(0), ask).is_none(), "not yet");
        assert_eq!(asked.take(), Some(Patience { most: ms(50), go_on: false }));
        assert!(look_here(look(400, 0), ms(0), ask).is_none());
        assert_eq!(asked.take(), Some(Patience { most: ms(0), go_on: false }));
        // A second after the first look, and for a window's first picture, it ends as it did.
        let (got, took) = look_here(look(1000, 0), ms(0), ask).expect("given up");
        assert!(matches!(got, Some(wgpu::CurrentSurfaceTexture::Timeout)) && took >= ms(1000));
        assert_eq!(asked.take(), Some(Patience { most: ms(0), go_on: true }));
        assert!(look_here(look(0, 60_000), ms(0), ask).is_some());
        assert_eq!(asked.take(), Some(Patience { most: ms(1000), go_on: true }));
        // Anything else it says is passed on at once: no picture is waited for that won't come.
        let covered = look_here(look(0, 50), ms(0), |_| Some(wgpu::CurrentSurfaceTexture::Occluded));
        assert!(matches!(covered, Some((Some(wgpu::CurrentSurfaceTexture::Occluded), _))));
        // Held back by the testing aid: not asked before its time.
        assert!(look_here(look(0, 20), ms(600), ask).is_none() && asked.take().is_none());
        assert!(look_here(look(990, 20), Duration::MAX, ask).is_some() && asked.take().is_none());
    }

    /// Asked for where the drawing is: on the same thread, waited for to the end however late,
    /// and never left on its way, so that nothing about the window can change meanwhile.
    #[test]
    fn a_picture_asked_for_by_the_drawing_itself_is_never_left_on_its_way() {
        const LATE: Duration = Duration::from_millis(3 * WINDOW_WAIT.as_millis() as u64);
        let ask = |(): &()| {
            std::thread::sleep(LATE);
            std::thread::current().id()
        };
        let mut pictures = Pictures::new(NextPicture::asked_here(Arc::new(()), ask));
        for _ in 0..3 {
            let drawing = Instant::now();
            let Next::Came(on) = pictures.take(drawing) else { panic!("waited for to the end") };
            assert_eq!(on, std::thread::current().id());
            assert!(drawing.elapsed() >= LATE);
            assert!(!pictures.waiting());
            assert_eq!(pictures.was_late(Instant::now()), None, "the drawing's own time says it");
        }
    }

    #[test]
    fn a_late_picture_is_let_go_only_before_a_set_up_and_drawn_otherwise() {
        let mut pictures = looked_for(Duration::from_millis(150));
        let come = |pictures: &mut Pictures<(), u32>| {
            while let LookedAgain::NotYet(at) = pictures.look_again(Instant::now()) {
                std::thread::sleep(at.saturating_duration_since(Instant::now()));
            }
        };
        assert!(matches!(pictures.take(Instant::now()), Next::Came(1)));
        assert!(matches!(pictures.take(Instant::now()), Next::NotYet));
        assert!(pictures.waiting());
        come(&mut pictures);
        assert!(!pictures.waiting());
        assert!(matches!(pictures.take(Instant::now()), Next::Came(2)), "the kept picture, not another");
        // And one that came before a set-up: let go by the set-up, once, and asked for anew.
        assert!(matches!(pictures.take(Instant::now()), Next::NotYet));
        come(&mut pictures);
        assert_eq!(pictures.let_go(), Some(3));
        assert!(pictures.let_go().is_none() && !pictures.waiting());
        assert!(matches!(pictures.take(Instant::now()), Next::NotYet));
    }

    #[test]
    fn a_picture_kept_and_never_drawn_goes_before_its_surface() {
        use std::sync::atomic::AtomicBool;
        struct Surface(Arc<AtomicBool>);
        impl Drop for Surface {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        struct Picture(Arc<AtomicBool>, Arc<AtomicU32>);
        impl Drop for Picture {
            fn drop(&mut self) {
                self.1.fetch_add(if self.0.load(Ordering::SeqCst) { 100 } else { 1 }, Ordering::SeqCst);
            }
        }
        let (gone, let_go) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU32::new(0)));
        let ask = {
            let let_go = let_go.clone();
            move |surface: &Surface| Picture(surface.0.clone(), let_go.clone())
        };
        let next = NextPicture::asked_here(Arc::new(Surface(gone.clone())), ask);
        let mut pictures = Pictures::new(next);
        let Next::Came(picture) = pictures.take(Instant::now()) else { panic!("asked for here") };
        pictures.kept = Some(picture);
        drop(pictures);
        assert_eq!(let_go.load(Ordering::SeqCst), 1, "let go once, while its surface was there");
        assert!(gone.load(Ordering::SeqCst));
    }

    #[test]
    fn a_picture_that_came_late_is_said_with_how_long_it_took() {
        assert_eq!(
            came_late_words(Duration::from_millis(612), 0),
            "The operator's window was given its next picture after 612 ms. It showed the picture before until \
             then; nothing else waited for it."
        );
        assert!(came_late_words(Duration::from_millis(80), 3).contains("after 80 ms (3 more late since the last"));
    }

    #[test]
    fn the_late_picture_aid_takes_milliseconds_and_how_far_apart() {
        let (ms, s) = (Duration::from_millis, Duration::from_secs);
        assert_eq!(late_picture("600"), Some((ms(600), None)));
        assert_eq!(late_picture(" 250 @ 5 "), Some((ms(250), Some(s(5)))));
        assert_eq!(late_picture("250@0.5"), Some((ms(250), Some(ms(500)))));
        for wrong in ["", "0", "late", "250@", "250@0", "250@-1", "-5"] {
            assert_eq!(late_picture(wrong), None, "{wrong:?}");
        }
    }

    #[test]
    fn auto_vsync_becomes_relaxed_vsync_wherever_it_is_offered() {
        use wgpu::PresentMode::{Fifo, FifoRelaxed, Immediate, Mailbox};
        // Vulkan on a driver that offers the relaxed mode: that is what the windows get.
        assert_eq!(auto_vsync_becomes(&[Fifo, FifoRelaxed, Mailbox, Immediate]), Some(FifoRelaxed));
        // DirectX 12 and Metal have no relaxed mode.
        assert_eq!(auto_vsync_becomes(&[Mailbox, Fifo, Immediate]), Some(Fifo));
        assert_eq!(auto_vsync_becomes(&[Fifo]), Some(Fifo));
        assert_eq!(auto_vsync_becomes(&[Immediate]), None);
        // On a Wayland desktop a window is given Mailbox where it is offered, and nowhere else.
        assert_eq!(present_mode_on(true, &[Mailbox, Fifo]), Mailbox);
        assert_eq!(present_mode_on(true, &[Fifo]), wgpu::PresentMode::AutoVsync);
        assert_eq!(present_mode_on(false, &[Mailbox, Fifo, Immediate]), wgpu::PresentMode::AutoVsync);
        assert_eq!(
            present_modes_words_on(true, "the window of \"Main\"", &[Mailbox, Fifo], (1920, 1080)),
            "the window of \"Main\": the surface offers the present modes [Mailbox, Fifo]; this is a Wayland desktop, \
             so Mailbox is asked for, which never waits for the desktop to draw a window it may not be showing; the \
             window is 1920 x 1080"
        );
        assert_eq!(
            present_modes_words_on(true, "the window of \"Main\"", &[Fifo], (1920, 1080)),
            "the window of \"Main\": the surface offers the present modes [Fifo]; this is a Wayland desktop and \
             Mailbox is not offered, so AutoVsync is asked for, which works out to Fifo: while the desktop shows this \
             window nowhere, SoftPresenter may stand still until it is shown again; the window is 1920 x 1080"
        );
        assert_eq!(
            present_modes_words("the operator's window", &[Fifo, FifoRelaxed, Immediate], (1440, 900)),
            "the operator's window: the surface offers the present modes [Fifo, FifoRelaxed, Immediate]; AutoVsync \
             is asked for, which works out to FifoRelaxed; the window is 1440 x 900"
        );
        assert_eq!(
            present_modes_words("the window of \"Main\"", &[], (1920, 1080)),
            "the window of \"Main\": the surface offers the present modes []; AutoVsync is asked for, which works out to nothing the \
             surface offers; the window is 1920 x 1080"
        );
    }

    /// An Intel Mac's operator window never waits for the display in the queue it shares with the
    /// screens; where that isn't offered, and on every other computer, it is given what a screen's
    /// is.
    #[test]
    fn an_intel_macs_operator_window_never_waits_for_the_display() {
        use wgpu::PresentMode::{AutoVsync, Fifo, Immediate, Mailbox};
        assert_eq!(operator_present_mode_on(true, false, &[Fifo, Immediate]), Immediate);
        assert_eq!(operator_present_mode_on(true, false, &[Fifo]), AutoVsync);
        assert_eq!(operator_present_mode_on(false, false, &[Fifo, Immediate]), AutoVsync);
        assert_eq!(operator_present_mode_on(false, true, &[Mailbox, Fifo, Immediate]), Mailbox);
        assert_eq!(
            operator_present_mode(&[Fifo, Immediate]) == Immediate,
            cfg!(all(target_os = "macos", target_arch = "x86_64"))
        );
        assert_eq!(
            operator_modes_words_on(true, "the operator's window", &[Fifo, Immediate], (1440, 900)),
            "the operator's window: the surface offers the present modes [Fifo, Immediate]; Immediate is asked for, \
             so that its pictures never hold up the screens', and it is drawn at most once a refresh; the window is \
             1440 x 900"
        );
    }

    /// A pointer that moves a thousand times a second has the window drawn as often as its
    /// display shows it, at 60 and at 120 a second, and every request is answered in the end.
    #[test]
    fn a_window_that_waits_for_nothing_is_drawn_once_a_refresh() {
        for (millihertz, most) in [(Some(60_000), 60), (Some(120_000), 120), (Some(24_000), 24), (None, 60)] {
            let start = Instant::now();
            let mut paced = Paced::default();
            let mut drawn = Vec::new();
            for ms in 0..1000 {
                let now = start + Duration::from_millis(ms);
                match paced.wait(now, || millihertz) {
                    None => drawn.push(now),
                    Some(due) => assert!(due > now && due <= now + Duration::from_millis(42), "a drawing is owed"),
                }
            }
            let count = drawn.len();
            assert!(count <= most + 1 && count + 1 >= most, "{count} drawings in a second at {millihertz:?}");
        }
    }

    /// A drawing asked for after a rest is made at once, the display is looked at again after a
    /// while (the window may be on another), and a new size is never kept waiting.
    #[test]
    fn a_drawing_after_a_rest_or_for_a_new_size_is_made_at_once() {
        let start = Instant::now();
        let ms = |ms: u64| start + Duration::from_millis(ms);
        let mut paced = Paced::default();
        assert_eq!(paced.wait(ms(0), || Some(50_000)), None);
        assert_eq!(paced.wait(ms(5), || panic!("looked at just now")), Some(ms(20)));
        paced.at_once();
        assert_eq!(paced.wait(ms(6), || None), None, "a new size");
        assert_eq!(paced.wait(ms(500), || None), None, "after a rest");
        assert_eq!(paced.wait(ms(501), || None), Some(ms(520)));
        assert_eq!(paced.wait(ms(3000), || Some(100_000)), None);
        assert_eq!(paced.wait(ms(3001), || None), Some(ms(3010)), "on another display now");
    }

    /// A picture after a rest is followed by one more 33 ms later, and that one by none, each time;
    /// pictures that come without a rest by none.
    #[test]
    fn a_picture_after_a_rest_is_followed_by_one_more_and_no_third() {
        let start = Instant::now();
        let ms = |ms: u64| start + Duration::from_millis(ms);
        let mut paired = Paired::default();
        for second in [0, 1000, 2000] {
            assert_eq!(paired.drawn(true, true, ms(second), ms(second + 3)), Some(ms(second + 36)));
            assert_eq!(paired.drawn(true, true, ms(second + 36), ms(second + 39)), None, "no third");
        }
        // A video in the preview, 30 pictures a second: only its first came after a rest.
        assert_eq!(paired.drawn(true, true, ms(3000), ms(3000)), Some(ms(3033)));
        for picture in 1..30 {
            assert_eq!(paired.drawn(true, true, ms(3000 + 34 * picture), ms(3000 + 34 * picture)), None);
        }
    }

    /// The second is kept through a drawing in between, whether that shows a picture or not.
    #[test]
    fn a_drawing_in_between_leaves_the_second_picture_owed() {
        let start = Instant::now();
        let ms = |ms: u64| start + Duration::from_millis(ms);
        for shown in [true, false] {
            let mut paired = Paired::default();
            assert_eq!(paired.drawn(true, true, ms(0), ms(0)), Some(ms(33)));
            assert_eq!(paired.drawn(true, shown, ms(16), ms(17)), Some(ms(33)));
            assert_eq!(paired.drawn(true, true, ms(33), ms(35)), None);
        }
        // One that showed nothing, begun before the second was due and done after.
        let mut paired = Paired::default();
        paired.drawn(true, true, ms(0), ms(0));
        assert_eq!(paired.drawn(true, false, ms(30), ms(40)), Some(ms(33)));
    }

    /// Only a picture really shown is followed by another, and a second that can't be shown (the
    /// window was covered) isn't tried time after time.
    #[test]
    fn a_drawing_that_shows_nothing_owes_nothing() {
        let start = Instant::now();
        let ms = |ms: u64| start + Duration::from_millis(ms);
        let mut paired = Paired::default();
        assert_eq!(paired.drawn(true, false, ms(0), ms(1)), None);
        assert_eq!(paired.drawn(true, true, ms(1000), ms(1001)), Some(ms(1034)));
        assert_eq!(paired.drawn(true, false, ms(1034), ms(1035)), None);
        assert_eq!(paired.drawn(true, false, ms(2000), ms(2001)), None);
    }

    /// Where each drawing takes longer than a rest, the second still asks for no third.
    #[test]
    fn a_slow_computers_second_picture_is_not_taken_for_a_first() {
        let start = Instant::now();
        let ms = |ms: u64| start + Duration::from_millis(ms);
        let mut paired = Paired::default();
        let due = paired.drawn(true, true, ms(0), ms(250));
        assert_eq!(due, Some(ms(283)));
        assert_eq!(paired.drawn(true, true, ms(283), ms(533)), None);
    }

    /// A picture that comes late from the window's own thread, first or second, is one of the two
    /// all the same: the 33 ms count from when the first was shown, the second is the second
    /// however late it is, and no clock asks for it while it is on its way.
    #[test]
    fn a_picture_that_comes_late_from_the_windows_thread_is_still_the_first_or_the_second() {
        let start = Instant::now();
        let ms = |ms: u64| start + Duration::from_millis(ms);
        let (mut pictures, let_come, told) = on_a_thread();
        let come = || {
            let_come.send(()).unwrap();
            told.recv_timeout(TOLD_WITHIN).expect("told that the picture has come");
        };
        let mut paired = Paired::default();
        // A drawing begun and done then: whether it showed a picture, and when the next is due.
        let mut draw = |began: u64, done: u64| {
            let shown = matches!(pictures.take(Instant::now()), Next::Came(_));
            (shown, paired.drawing_done(true, shown, pictures.waiting(), ms(began), ms(done)))
        };
        let_come.send(()).unwrap();
        assert_eq!(draw(0, 3), (true, Some(ms(36))), "the window's very first");
        // The second hasn't come: it is asked for by no clock, whatever else has the window drawn.
        assert_eq!(draw(36, 86), (false, None));
        assert_eq!(draw(120, 121), (false, None));
        come();
        assert_eq!(draw(400, 401), (true, None), "no third, though it came after more than a rest");
        // The first after a rest is late: nothing is owed until it is shown.
        assert_eq!(draw(1000, 1050), (false, None));
        come();
        assert_eq!(draw(1200, 1203), (true, Some(ms(1236))));
        // A drawing in between finds none: the second stays owed, until its time by the clock.
        assert_eq!(draw(1210, 1220), (false, Some(ms(1236))));
        assert_eq!(draw(1230, 1240), (false, None));
        come();
        assert_eq!(draw(1250, 1252), (true, None), "the second");
        // The next rest has its two again.
        assert_eq!(draw(2000, 2050), (false, None));
        come();
        assert_eq!(draw(2060, 2063), (true, Some(ms(2096))));
    }

    /// No other computer's window is drawn once more, nor an Intel Mac's with the testing aid.
    #[test]
    fn only_an_intel_macs_window_is_drawn_once_more() {
        assert!(pairs_on(true, None) && pairs_on(true, Some("0")));
        assert!(!pairs_on(true, Some("1")));
        assert!(!pairs_on(false, None) && !pairs_on(false, Some("0")));
        assert_eq!(pairs_here(), INTEL_MAC);
        let start = Instant::now();
        let mut paired = Paired::default();
        for second in 0..5 {
            let now = start + Duration::from_secs(second);
            assert_eq!(paired.drawn(false, true, now, now), None);
        }
    }

    fn listed<'a>(name: &'a str, backend: wgpu::Backend, kind: wgpu::DeviceType, draws: bool) -> Listed<'a> {
        Listed { name, backend, kind, draws, driver: "", driver_info: "", vendor: 0, device: 0 }
    }

    #[test]
    fn the_adapters_listed_are_said_in_order_with_the_one_chosen_marked() {
        use wgpu::{Backend, DeviceType};
        let uhd = |backend, driver, driver_info| Listed {
            driver,
            driver_info,
            vendor: 0x8086,
            device: 0x4680,
            ..listed("Intel(R) UHD Graphics 770", backend, DeviceType::IntegratedGpu, true)
        };
        let all = [
            Listed {
                vendor: 0x10de,
                device: 0x128b,
                ..listed("NVIDIA GeForce GT 710", Backend::Vulkan, DeviceType::DiscreteGpu, false)
            },
            uhd(Backend::Vulkan, "Intel Corporation", "101.5590"),
            uhd(Backend::Dx12, " 32.0.101.5590", ""),
            Listed {
                vendor: 0x1414,
                device: 0x8c,
                ..listed("Microsoft Basic Render Driver", Backend::Dx12, DeviceType::Cpu, true)
            },
        ];
        assert_eq!(
            adapters_words(&all, Some(1), true),
            "adapters listed, in the order tried: 1. NVIDIA GeForce GT 710 (Vulkan, DiscreteGpu, no driver named, \
             ids 10de:128b) (can't draw to the window); 2. Intel(R) UHD Graphics 770 (Vulkan, IntegratedGpu, driver \
             Intel Corporation 101.5590, ids 8086:4680) <- chosen; 3. Intel(R) UHD Graphics 770 (Dx12, \
             IntegratedGpu, driver 32.0.101.5590, ids 8086:4680); 4. Microsoft Basic Render Driver (Dx12, Cpu, no \
             driver named, ids 1414:008c)"
        );
        assert_eq!(
            adapters_words(&all[1..2], Some(0), false),
            "the graphics library's own choice, the others not listed: 1. Intel(R) UHD Graphics 770 (Vulkan, \
             IntegratedGpu, driver Intel Corporation 101.5590, ids 8086:4680) <- chosen"
        );
        assert_eq!(adapters_words(&[], None, true), "adapters listed, in the order tried: ");
    }

    #[test]
    fn the_software_graphics_line_says_why_no_real_graphics_drew_where_that_is_known() {
        use wgpu::{Backend, DeviceType};
        let warp = || listed("Microsoft Basic Render Driver", Backend::Dx12, DeviceType::Cpu, true);
        // Nothing else was listed (a virtual machine, a PC with no graphics driver).
        assert_eq!(why_software(&[warp()], &[], true).as_deref(), Some("no other graphics adapter was listed"));
        // Software graphics under another name through OpenGL are not "other graphics".
        let through_opengl = listed("D3D12 (Microsoft Basic Render Driver)", Backend::Gl, DeviceType::Other, true);
        assert_eq!(
            why_software(&[warp(), through_opengl], &[], true).as_deref(),
            Some("no other graphics adapter was listed")
        );
        let hd = |draws| listed("Intel(R) HD Graphics 4000", Backend::Gl, DeviceType::IntegratedGpu, draws);
        assert_eq!(
            why_software(&[hd(false), warp()], &[], true).as_deref(),
            Some("none of the 1 other adapters listed can draw to the window")
        );
        // Refused: what each said, on one line.
        let refused = ["Intel(R) HD Graphics 4000: Limit 'max_compute_workgroups_per_dimension'\n value 65535 is better than allowed 0".to_owned()];
        assert_eq!(
            why_software(&[hd(true), warp()], &refused, true).as_deref(),
            Some(
                "the other adapters were refused a device: Intel(R) HD Graphics 4000: Limit \
                 'max_compute_workgroups_per_dimension' value 65535 is better than allowed 0"
            )
        );
        // A long error is cut.
        let long = ["x".repeat(1000)];
        let said = why_software(&[hd(true), warp()], &long, true).unwrap();
        assert!(said.ends_with(&format!("{}…", "x".repeat(WHY_LONGEST))), "{said}");
        assert!(why_software(&[hd(true), warp()], &[], true).unwrap().contains("none said why"));
        // The graphics library's own choice: the others were never listed, so nothing is known.
        assert_eq!(why_software(&[warp()], &refused, false), None);
        assert_eq!(
            software_words("llvmpipe", None),
            "This computer draws with software graphics (llvmpipe): no graphics card or chip does the drawing, so \
             everything is slower"
        );
        assert_eq!(
            software_words("Microsoft Basic Render Driver", Some("no other graphics adapter was listed")),
            "This computer draws with software graphics (Microsoft Basic Render Driver): no graphics card or chip \
             does the drawing, so everything is slower. Why: no other graphics adapter was listed"
        );
    }

    #[test]
    fn software_graphics_are_known_by_kind_and_by_name() {
        use wgpu::DeviceType;
        assert!(software_graphics("Microsoft Basic Render Driver", DeviceType::Cpu));
        assert!(software_graphics("Some Future Device", DeviceType::Cpu));
        // OpenGL can't say: these come out as another kind.
        assert!(software_graphics("D3D12 (Microsoft Basic Render Driver)", DeviceType::Other));
        assert!(software_graphics("llvmpipe (LLVM 15.0.7, 256 bits)", DeviceType::Other));
        assert!(software_graphics("softpipe", DeviceType::Other));
        assert!(software_graphics("SwiftShader Device (Subzero)", DeviceType::Other));
        assert!(!software_graphics("Intel(R) UHD Graphics 770", DeviceType::IntegratedGpu));
        assert!(!software_graphics("AMD Radeon R9 M395", DeviceType::DiscreteGpu));
        assert!(!software_graphics("Apple M4 Pro", DeviceType::IntegratedGpu));
    }

    fn config(w: u32, h: u32) -> wgpu::SurfaceConfiguration {
        wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: wgpu::TextureFormat::Bgra8Unorm,
            width: w,
            height: h,
            present_mode: wgpu::PresentMode::AutoVsync,
            color_space: wgpu::SurfaceColorSpace::Auto,
            desired_maximum_frame_latency: 2,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![],
        }
    }

    /// A stand-in for the surface: the size it really has, which only a set-up that works
    /// changes.
    struct Surface {
        real: Option<(u32, u32)>,
        tries: u32,
    }

    impl Surface {
        fn set_up(&mut self, works: bool) -> impl FnOnce(&wgpu::SurfaceConfiguration) -> bool + '_ {
            move |config| {
                self.tries += 1;
                if works {
                    self.real = Some((config.width, config.height));
                }
                works
            }
        }
    }

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn a_lost_set_up_is_not_drawn_into_and_is_tried_again_until_it_works() {
        // As on Windows' check: the window opened at 752 × 480 and took 960 × 632 a moment later.
        let start = Instant::now();
        let mut surface = Surface { real: None, tries: 0 };
        let mut set_up = SetUp::new(config(752, 480), 8192, start, surface.set_up(true));
        assert!(set_up.drawable());
        assert!(!set_up.behind((752, 480)));
        assert_eq!(set_up.next_try((752, 480), start), None);
        assert!(set_up.behind((960, 632)));
        // The set-up at the new size is lost: the surface is still 752 × 480, so nothing may be
        // drawn for 960 × 632.
        assert!(!set_up.follow((960, 632), start, surface.set_up(false)));
        assert_eq!(surface.real, Some((752, 480)));
        assert!(!set_up.drawable());
        // The window has the size asked for, and the surface is still behind it: it is tried
        // again (this is what was missing), a frame later and no sooner.
        assert!(set_up.behind((960, 632)));
        assert!(!set_up.follow((960, 632), start + FRAME / 2, surface.set_up(true)));
        assert_eq!(surface.tries, 2, "not tried within the frame");
        assert_eq!(set_up.next_try((960, 632), start), Some(start + FRAME));
        assert!(set_up.follow((960, 632), start + FRAME, surface.set_up(true)));
        assert!(set_up.drawable());
        assert_eq!((set_up.size(), surface.real), ((960, 632), Some((960, 632))));
        // Nothing more to do: the surface is not set up again for a frame at the same size.
        let tries = surface.tries;
        assert!(set_up.follow((960, 632), start + SECOND, surface.set_up(true)));
        assert_eq!(surface.tries, tries);
    }

    #[test]
    fn whenever_a_frame_may_be_drawn_the_surface_has_the_size_it_is_drawn_at() {
        // Sizes and outcomes in every order a short run of them can come in: windows growing,
        // shrinking, minimised (nought), larger than a surface may be and the same again, each
        // set-up working or lost.
        let sizes = [(752, 480), (960, 632), (640, 400), (0, 0), (960, 632), (9000, 500)];
        let start = Instant::now();
        for first_works in [true, false] {
            for outcomes in 0..(1u32 << 7) {
                let mut surface = Surface { real: None, tries: 0 };
                let mut set_up = SetUp::new(config(752, 480), 8192, start, surface.set_up(first_works));
                for step in 0..7 {
                    let window = sizes[(step + outcomes as usize) % sizes.len()];
                    let works = outcomes & (1 << step) != 0;
                    // Long enough after the step before that a try is always due.
                    let now = start + SECOND * (step as u32 + 1) * 2;
                    let follows = set_up.follow(window, now, surface.set_up(works));
                    if set_up.drawable() {
                        assert_eq!(Some(set_up.size()), surface.real, "step {step} of {outcomes:#b}");
                    }
                    if follows {
                        assert!(set_up.drawable());
                        if window != (0, 0) {
                            let fits = (window.0.min(8192), window.1.min(8192));
                            assert_eq!(set_up.size(), fits, "step {step} of {outcomes:#b}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_set_up_that_keeps_failing_is_tried_less_and_less_often_up_to_once_a_second() {
        let start = Instant::now();
        let mut surface = Surface { real: None, tries: 0 };
        let mut set_up = SetUp::new(config(960, 632), 8192, start, surface.set_up(false));
        // Looked at every millisecond for ten seconds, as a window drawn flat out would.
        let mut tried_at = Vec::new();
        for ms in 1..=10_000 {
            let now = start + Duration::from_millis(ms);
            let before = surface.tries;
            set_up.follow((960, 632), now, surface.set_up(false));
            if surface.tries > before {
                tried_at.push(ms);
            }
            // The next drawing is never asked for sooner than a frame on.
            assert!(set_up.next_try((960, 632), now).is_some_and(|at| at >= now + FRAME));
        }
        assert_eq!(&tried_at[..7], &[17, 51, 118, 252, 519, 1053, 2053], "each wait twice the one before");
        assert!(tried_at.len() <= 16, "about one a second after that: {tried_at:?}");
        assert!(tried_at.windows(2).all(|pair| pair[1] - pair[0] >= 16), "never within a frame: {tried_at:?}");
        // A new size is tried a frame after the last try, however long the wait had grown: a
        // window being dragged is followed.
        let last = start + Duration::from_millis(*tried_at.last().unwrap());
        let now = last + SECOND;
        assert!(set_up.follow((960, 632), now, surface.set_up(false)) || !set_up.drawable());
        assert!(!set_up.due((960, 632), now + SECOND / 2), "the same size waits its second");
        assert!(!set_up.due((1000, 700), now + FRAME / 2));
        assert!(set_up.due((1000, 700), now + FRAME));
        // Once it works and the surface gives a picture, the count begins again.
        assert!(set_up.follow((1000, 700), now + SECOND, surface.set_up(true)));
        set_up.answered();
        assert!(set_up.due((1100, 700), now + SECOND), "a healthy surface follows its window at once");
    }

    #[test]
    fn a_surface_that_refuses_every_picture_backs_off_though_its_set_ups_seem_to_work() {
        // A graphics device that was lost: every set-up says it worked (the graphics library
        // keeps that error back), and the surface then gives no picture.
        let start = Instant::now();
        let mut surface = Surface { real: None, tries: 0 };
        let mut set_up = SetUp::new(config(960, 632), 8192, start, surface.set_up(true));
        set_up.answered();
        let mut tried_at = Vec::new();
        for ms in 1..=10_000 {
            let now = start + Duration::from_millis(ms);
            let before = surface.tries;
            if set_up.follow((960, 632), now, surface.set_up(true)) {
                // Drawn: the surface is asked for its picture and refuses.
                set_up.refused();
            }
            if surface.tries > before {
                tried_at.push(ms);
            }
            assert!(set_up.next_try((960, 632), now).is_some_and(|at| at >= now + FRAME));
        }
        assert!(tried_at.len() <= 18, "{tried_at:?}");
        assert!(tried_at[tried_at.len() - 2..].windows(2).all(|pair| pair[1] - pair[0] >= 1000), "{tried_at:?}");
    }

    #[test]
    fn a_window_larger_than_a_surface_may_be_is_drawn_at_the_largest_size() {
        let start = Instant::now();
        let mut surface = Surface { real: None, tries: 0 };
        let mut set_up = SetUp::new(config(960, 632), 8192, start, surface.set_up(true));
        assert!(set_up.follow((11_520, 2160), start, surface.set_up(true)));
        assert_eq!((set_up.size(), surface.real), ((8192, 2160), Some((8192, 2160))));
        // It has what it can have: not behind its window, and not set up again.
        assert!(!set_up.behind((11_520, 2160)));
        assert_eq!(surface.tries, 2);
        // A minimised window keeps the size it had.
        set_up.refused();
        assert!(set_up.follow((0, 0), start + SECOND, surface.set_up(true)));
        assert_eq!(set_up.size(), (8192, 2160));
    }

    #[test]
    fn a_slow_picture_only_backs_off_on_linux_but_a_timeout_does_everywhere() {
        let start = Instant::now();
        let mut set_up = SetUp::new(config(800, 600), 8192, start, |_| true);
        let now = start + KEPT_WAITING;
        asked(&mut set_up, false, KEPT_WAITING, now);
        assert_eq!(set_up.may_ask(now), !cfg!(target_os = "linux"));

        let mut set_up = SetUp::new(config(800, 600), 8192, start, |_| true);
        asked(&mut set_up, true, FRAME, now);
        assert_eq!(set_up.next_ask(), Some(now + ASK_AGAIN_AFTER));
    }

    #[test]
    fn a_surface_that_kept_the_thread_waiting_is_asked_less_and_less_often() {
        let start = Instant::now();
        let mut set_up = SetUp::new(config(800, 600), 8192, start, |_| true);
        assert!(set_up.may_ask(start));
        assert_eq!(set_up.next_ask(), None);
        // It is asked whenever it may be, and keeps the thread a second each time.
        let second = Duration::from_secs(1);
        let (mut now, mut asked_at) = (start, Vec::new());
        while now < start + Duration::from_secs(600) {
            if set_up.may_ask(now) {
                asked_at.push(now.duration_since(start).as_secs());
                now += second;
                let first = set_up.kept_waiting(now);
                assert_eq!(first.is_some(), asked_at.len() == 1, "said the first time only");
                assert!(!set_up.may_ask(now));
                assert!(set_up.next_ask().is_some_and(|at| at > now));
            } else {
                now += Duration::from_millis(100);
            }
        }
        // After one second, two, four … and then every half minute: the second each asking
        // takes comes on top.
        assert_eq!(asked_at[..9], [0, 2, 5, 10, 19, 36, 67, 98, 129]);
        // In ten minutes the thread waited twenty-four seconds, not six hundred.
        assert_eq!(asked_at.len(), 24);
        // A picture at once has it asked again straight away, and eight of them, a frame
        // apart, end it, and say how long it lasted.
        for _ in 1..SHOWN_AFTER {
            assert_eq!(set_up.came_at_once(now), None);
            assert!(set_up.may_ask(now));
            now += FRAME;
        }
        let lasted = set_up.came_at_once(now);
        assert!(lasted.is_some_and(|lasted| lasted >= Duration::from_secs(590)), "{lasted:?}");
        assert!(set_up.may_ask(now));
        assert_eq!(set_up.next_ask(), None);
        assert_eq!(set_up.came_at_once(now), None, "said once");
        // And the next time it happens it begins from a second again.
        assert_eq!(set_up.kept_waiting(now), Some(second));
        // The window's next drawing is set by a time still to come, never by one already
        // past (which a drawing that doesn't ask leaves as it was).
        assert_eq!(set_up.next_ask_after(now), Some(now + second));
        assert_eq!(set_up.next_ask_after(now + second), None);
        assert_eq!(set_up.next_ask_after(now + Duration::from_secs(5)), None);
    }

    #[test]
    fn a_picture_a_second_for_a_window_not_shown_does_not_bring_the_waits_back() {
        // The surface has three pictures, and the desktop gives one back a second, as X windows
        // nothing shows get theirs on a Wayland desktop: asked with one back it answers at
        // once, and with none it waits for the next. The window is drawn every 16 ms.
        let start = Instant::now();
        let mut set_up = SetUp::new(config(800, 600), 8192, start, |_| true);
        let second = Duration::from_secs(1);
        let (mut now, mut waited, mut said_shown, mut drawn) = (start, Duration::ZERO, 0, 0);
        // When each picture the surface was given back, or will be, is there.
        let mut back = std::collections::VecDeque::from([start, start, start]);
        let mut last_back = start;
        while now < start + Duration::from_secs(600) {
            if set_up.may_ask(now) {
                let ready = back.pop_front().expect("three pictures");
                if ready > now {
                    waited += ready - now;
                    now = ready;
                    set_up.kept_waiting(now);
                } else {
                    said_shown += u32::from(set_up.came_at_once(now).is_some());
                }
                // Drawn into and handed over: back a second after the one before it.
                drawn += 1;
                last_back = last_back.max(now) + second;
                back.push_back(last_back);
            }
            now += Duration::from_millis(16);
        }
        // Asked at every drawing, as before, the thread waited nearly all of the ten minutes.
        assert!(waited <= Duration::from_secs(30), "the thread waited {waited:?} in ten minutes");
        assert_eq!(said_shown, 0, "a few pictures at once are not a window shown again");
        // The window was still given a picture now and then, to be up to date when it is shown.
        assert!(drawn >= 30, "{drawn} pictures in ten minutes");
        // Shown again, the desktop gives every picture back at once: said after the eighth.
        now = set_up.next_ask().map_or(now, |at| at.max(now));
        for _ in 1..SHOWN_AFTER {
            assert_eq!(set_up.came_at_once(now), None);
            now += FRAME;
        }
        assert!(set_up.came_at_once(now).is_some());
        assert_eq!(set_up.next_ask(), None);
        // A shown window that is drawn seldom is never held back, whatever the count says.
        set_up.kept_waiting(now);
        now = set_up.next_ask().expect("left alone");
        for _ in 0..20 {
            assert_eq!(set_up.came_at_once(now), None, "pictures three seconds apart");
            assert!(set_up.may_ask(now));
            now += Duration::from_secs(3);
        }
    }

    #[test]
    fn a_window_that_is_used_has_its_surface_asked_within_a_second() {
        let start = Instant::now();
        let mut set_up = SetUp::new(config(800, 600), 8192, start, |_| true);
        // A window that is shown is not held back by being used.
        set_up.stirred();
        assert!(set_up.may_ask(start));
        // Left alone for half a minute after it kept the thread waiting time after time…
        let mut now = start;
        for _ in 0..8 {
            now += Duration::from_secs(1);
            set_up.kept_waiting(now);
            now = set_up.next_ask().expect("left alone");
        }
        now += Duration::from_secs(1);
        set_up.kept_waiting(now);
        assert_eq!(set_up.next_ask(), Some(now + Duration::from_secs(30)));
        // …the pointer moves over it: asked a second after the last time, not thirty.
        set_up.stirred();
        assert!(!set_up.may_ask(now + Duration::from_millis(900)));
        assert!(set_up.may_ask(now + Duration::from_secs(1)));
        // Still nothing, and the pointer goes on moving: once a second at most, then less often
        // again when it stops.
        now += Duration::from_secs(2);
        set_up.kept_waiting(now);
        set_up.stirred();
        assert_eq!(set_up.next_ask(), Some(now + Duration::from_secs(1)));
        now += Duration::from_secs(2);
        set_up.kept_waiting(now);
        assert_eq!(set_up.next_ask(), Some(now + Duration::from_secs(2)));
    }
}
