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
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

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

/// The graphics card's displays, and the screens shown on them.
pub(crate) struct Planes {
    card: sp_kms::Card,
    found: Found,
    /// Says when a display is plugged in or out, for as long as it is kept.
    _watch: Option<sp_kms::Watch>,
    /// The screens shown now, each with the display it was given.
    shown: Vec<(Uuid, sp_kms::Display)>,
    /// A display that could not be taken for a screen: said once while it lasts.
    trouble: applog::Lasting,
    /// The screens set to a window of their own, as last said: none is opened here.
    windowed: String,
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
            trouble: applog::Lasting::default(),
            windowed: String::new(),
        })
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

    /// Brings the displays in line with the screens that fill one (`wanted`: each screen, its
    /// name and its display's place in the list): a screen whose display has gone or changed,
    /// or that fills none any more, is let go; one with none yet is given its display. True
    /// when one was let go: its display is free once the screens' thread has let it go, so
    /// the caller looks again in a moment.
    pub(crate) fn sync(&mut self, wanted: &[(Uuid, &str, usize)], output: &OutputHandle) -> bool {
        let found = self.found.lock().unwrap_or_else(PoisonError::into_inner);
        let mut let_go = false;
        self.shown.retain(|(id, on)| {
            let keep = wanted.iter().any(|(screen, _, index)| screen == id && found.0.get(*index) == Some(on));
            if !keep {
                output.send(OutputMsg::RemoveSurface(*id));
                applog::event("screens", &format!("{} is let go", on.name));
                let_go = true;
            }
            keep
        });
        for (id, name, index) in wanted {
            let Some(display) = found.0.get(*index) else { continue };
            if self.shown.iter().any(|(screen, _)| screen == id) {
                continue;
            }
            match sp_kms::Screen::open(&self.card, display) {
                Ok(screen) => {
                    media::note_screen(display.w, display.h);
                    applog::event(
                        "screens",
                        &format!(
                            "{name}: on {} through its planes, {} x {} at {} Hz",
                            display.name, display.w, display.h, display.refresh
                        ),
                    );
                    output.send(OutputMsg::AddPlanes { id: *id, name: (*name).to_owned(), screen: Box::new(screen) });
                    self.shown.push((*id, display.clone()));
                    if let Some(more) = self.trouble.over() {
                        applog::event("screens", &format!("The display was taken, after {more} more tries"));
                    }
                }
                Err(e) => {
                    let message = format!("{name}: {} could not be taken: {e}", display.name);
                    if self.trouble.is_news(&message) {
                        applog::problem("screens", &message);
                    }
                }
            }
        }
        let_go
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
