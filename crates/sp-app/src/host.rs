//! What the app asks of the loop that runs it, and how other threads wake that loop.
//!
//! The window library's event loop runs the app wherever there is a window system. A box that
//! draws its screens with no window system (`screens_only`, on the display hardware's planes)
//! can't start that loop at all, and runs the same passes from a loop of its own. So the app's
//! passes take a [`Host`] where they took the window library's loop, and its threads wake the
//! loop through a [`LoopWaker`] where they held the window library's proxy.
//!
//! Both pass straight through to the window library: `ActiveEventLoop` is a `Host` whose
//! methods are its own, and a `LoopWaker` made of a proxy sends through it.

use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};

use crate::AppEvent;

/// The loop a pass of the app runs in.
pub(crate) trait Host {
    /// Ends the loop once the pass under way returns.
    fn exit(&self);
    /// How long the loop sleeps after this pass, unless something wakes it first. Kept until
    /// it is set again: a pass may return without setting it (one woken for nothing, on
    /// Linux), and the loop then sleeps on to the time set before.
    fn set_control_flow(&self, flow: ControlFlow);
    /// The window library's loop, where it runs the app: what lists the displays and opens
    /// windows. `None` where there is no window system: the app then sees no displays and
    /// opens no window through it, so such a loop brings its own displays and says in the log
    /// where each screen went.
    fn windows(&self) -> Option<&ActiveEventLoop>;
}

impl Host for ActiveEventLoop {
    fn exit(&self) {
        ActiveEventLoop::exit(self);
    }

    fn set_control_flow(&self, flow: ControlFlow) {
        ActiveEventLoop::set_control_flow(self, flow);
    }

    fn windows(&self) -> Option<&ActiveEventLoop> {
        Some(self)
    }
}

/// Wakes the app's loop from another thread with something for it.
#[derive(Clone)]
pub(crate) enum LoopWaker {
    /// Through the window library's loop.
    Windows(EventLoopProxy<AppEvent>),
    /// Into the app's own loop, where there is no window system (`planes`).
    #[cfg(target_os = "linux")]
    Channel(std::sync::mpsc::Sender<AppEvent>),
}

impl LoopWaker {
    /// Hands the loop an event and wakes it. An error when the loop has ended.
    pub(crate) fn send_event(&self, event: AppEvent) -> Result<(), ()> {
        match self {
            LoopWaker::Windows(proxy) => proxy.send_event(event).map_err(|_| ()),
            #[cfg(target_os = "linux")]
            LoopWaker::Channel(wake) => wake.send(event).map_err(|_| ()),
        }
    }
}
