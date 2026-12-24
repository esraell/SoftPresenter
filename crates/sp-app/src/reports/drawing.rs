//! What a report says of how the window and the screens are drawn: the step a slow drawing of the
//! operator's window spent longest in, why a screen's window was not given a picture, and the
//! graphics (how a window's pictures wait for the display, and how many adapters of each type).
//! Every one is a code from a fixed list, or a number.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use std::time::Duration;

use serde::Serialize;
use sp_render::wgpu;

use super::check;
use super::stats::Count;
use crate::repaints::PaintTimes;

// ---------------------------------------------------------------------------------------------
// The steps of a drawing of the operator's window

/// The codes of the steps, as a slow frame's `step` says them; `other` is the time no step covers.
pub const STEPS: [&str; 8] = ["set_up", "layout", "tessellate", "upload", "acquire", "submit", "present", "other"];

/// Where one drawing of the operator's window spent its time. Filled as it is drawn, on the
/// window's own stack; looked at only when the drawing was slow (`stats::ui_frame`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Steps {
    /// Setting the window's surface up again (a new size, or a set-up that was lost), which waits
    /// for what the GPU is doing.
    pub set_up: Duration,
    /// Laying the window out, with the thumbnails painted meanwhile.
    pub layout: Duration,
    pub paint: PaintTimes,
}

impl Steps {
    /// The code of the step that took longest of a drawing that took `took` in all, and its time.
    pub fn slowest(&self, took: Duration) -> (&'static str, Duration) {
        let paint = &self.paint;
        let steps =
            [self.set_up, self.layout, paint.tessellate, paint.upload, paint.acquire, paint.submit, paint.present];
        let other = took.saturating_sub(steps.iter().sum());
        let mut slowest = (STEPS[STEPS.len() - 1], other);
        for (code, spent) in STEPS.into_iter().zip(steps) {
            if spent > slowest.1 {
                slowest = (code, spent);
            }
        }
        slowest
    }
}

// ---------------------------------------------------------------------------------------------
// Why a picture did not reach a screen's window

/// Why a screen's window was not given a picture this time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotShown {
    /// The window's next picture did not come in the short while the screens' thread waits.
    Late,
    /// The graphics library gave up waiting for it (after a second).
    TimedOut,
    /// The system says the window is covered or hidden.
    Covered,
    /// The window's surface was not set up, or was lost or outdated.
    SetUp,
}

impl NotShown {
    /// What a surface that gave no picture says of itself.
    pub fn of(given: &wgpu::CurrentSurfaceTexture) -> NotShown {
        match given {
            wgpu::CurrentSurfaceTexture::Timeout => NotShown::TimedOut,
            wgpu::CurrentSurfaceTexture::Occluded => NotShown::Covered,
            _ => NotShown::SetUp,
        }
    }

    pub fn count(self) -> Count {
        match self {
            NotShown::Late => Count::NotShownLate,
            NotShown::TimedOut => Count::NotShownTimedOut,
            NotShown::Covered => Count::NotShownCovered,
            NotShown::SetUp => Count::NotShownSetUp,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The graphics

/// The codes of the present modes (how a window's pictures wait for its display).
pub const PRESENT_MODES: [&str; 5] = ["fifo", "fifo_relaxed", "mailbox", "immediate", "other"];

/// Whose window a present mode is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    Operator,
    Screen,
}

/// The place in [`PRESENT_MODES`] of the mode each kind of window was last given, plus one;
/// nought before any was.
static OPERATOR_MODE: AtomicU8 = AtomicU8::new(0);
static SCREEN_MODE: AtomicU8 = AtomicU8::new(0);
static ADAPTERS: OnceLock<Adapters> = OnceLock::new();

fn mode_place(mode: Option<wgpu::PresentMode>) -> u8 {
    match mode {
        Some(wgpu::PresentMode::Fifo) => 0,
        Some(wgpu::PresentMode::FifoRelaxed) => 1,
        Some(wgpu::PresentMode::Mailbox) => 2,
        Some(wgpu::PresentMode::Immediate) => 3,
        _ => 4,
    }
}

/// The present mode a window's pictures wait by, of a surface that offers these and is set up with
/// `given`. The graphics library works out `AutoVsync` by itself (`None` when it finds none it
/// knows); any other mode is taken as it is.
fn works_out_to(given: wgpu::PresentMode, offered: &[wgpu::PresentMode]) -> Option<wgpu::PresentMode> {
    match given {
        wgpu::PresentMode::AutoVsync => crate::surface_setup::auto_vsync_becomes(offered),
        given => Some(given),
    }
}

/// A window's surface, which offers these present modes, is set up with `given`: the mode in its
/// configuration, whoever chose it.
pub fn present_mode(whose: Whose, given: wgpu::PresentMode, offered: &[wgpu::PresentMode]) {
    let mode = works_out_to(given, offered);
    let kept = match whose {
        Whose::Operator => &OPERATOR_MODE,
        Whose::Screen => &SCREEN_MODE,
    };
    kept.store(mode_place(mode) + 1, Relaxed);
}

/// The adapters the graphics were chosen among, once they have been.
pub fn adapters_listed(listed: &[(wgpu::AdapterInfo, bool)]) {
    let _ = ADAPTERS.set(Adapters::of(listed.iter().map(|(info, _)| (info.backend, info.device_type))));
}

/// How many graphics adapters of each type there are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Adapters {
    pub integrated: u32,
    pub discrete: u32,
    #[serde(rename = "virtual")]
    pub virtual_: u32,
    pub cpu: u32,
    pub other: u32,
}

impl Adapters {
    /// Counts them by type. A card is listed once by each graphics library that can drive it
    /// (Vulkan and DirectX 12), so a type's count is the most any one library lists.
    fn of(listed: impl Iterator<Item = (wgpu::Backend, wgpu::DeviceType)>) -> Adapters {
        let mut by_backend: Vec<(wgpu::Backend, [u32; 5])> = Vec::new();
        for (backend, kind) in listed {
            let at = match kind {
                wgpu::DeviceType::IntegratedGpu => 0,
                wgpu::DeviceType::DiscreteGpu => 1,
                wgpu::DeviceType::VirtualGpu => 2,
                wgpu::DeviceType::Cpu => 3,
                wgpu::DeviceType::Other => 4,
            };
            match by_backend.iter_mut().find(|(have, _)| *have == backend) {
                Some((_, counts)) => counts[at] += 1,
                None => {
                    let mut counts = [0; 5];
                    counts[at] = 1;
                    by_backend.push((backend, counts));
                }
            }
        }
        let most = |at: usize| by_backend.iter().map(|(_, counts)| counts[at]).max().unwrap_or(0).min(check::ADAPTERS);
        Adapters { integrated: most(0), discrete: most(1), virtual_: most(2), cpu: most(3), other: most(4) }
    }
}

/// How the windows are drawn, as a report says it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Drawing {
    /// The present mode of the operator's window, and of the screen's window last set up.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_present: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen_present: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adapters: Option<Adapters>,
}

/// How the windows are drawn now; nothing before the graphics have been chosen.
pub fn now() -> Option<Drawing> {
    let mode =
        |kept: &AtomicU8| usize::from(kept.load(Relaxed)).checked_sub(1).and_then(|at| PRESENT_MODES.get(at)).copied();
    let drawing = Drawing {
        window_present: mode(&OPERATOR_MODE),
        screen_present: mode(&SCREEN_MODE),
        adapters: ADAPTERS.get().copied(),
    };
    (drawing != Drawing::default()).then_some(drawing)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_that_two_graphics_libraries_list_is_counted_once() {
        use wgpu::{Backend, DeviceType};
        let laptop = [
            (Backend::Vulkan, DeviceType::DiscreteGpu),
            (Backend::Vulkan, DeviceType::IntegratedGpu),
            (Backend::Dx12, DeviceType::DiscreteGpu),
            (Backend::Dx12, DeviceType::IntegratedGpu),
            (Backend::Dx12, DeviceType::Cpu),
        ];
        let counted = Adapters::of(laptop.into_iter());
        assert_eq!(counted, Adapters { integrated: 1, discrete: 1, cpu: 1, ..Adapters::default() });
        // Two cards that one library lists are two.
        let two = [(Backend::Vulkan, DeviceType::DiscreteGpu); 2];
        assert_eq!(Adapters::of(two.into_iter()).discrete, 2);
        // Never more than the format takes.
        let many = [(Backend::Vulkan, DeviceType::VirtualGpu); 40];
        assert_eq!(Adapters::of(many.into_iter()).virtual_, check::ADAPTERS);
    }

    #[test]
    fn every_present_mode_has_its_code() {
        use wgpu::PresentMode::{Fifo, FifoRelaxed, Immediate, Mailbox};
        for (mode, code) in [
            (Some(Fifo), "fifo"),
            (Some(FifoRelaxed), "fifo_relaxed"),
            (Some(Mailbox), "mailbox"),
            (Some(Immediate), "immediate"),
            (None, "other"),
        ] {
            assert_eq!(PRESENT_MODES[usize::from(mode_place(mode))], code);
        }
    }

    /// A Wayland desktop's windows are given Mailbox, not what `AutoVsync` would have become.
    #[test]
    fn the_present_mode_said_is_the_one_the_window_was_given() {
        use wgpu::PresentMode::{AutoVsync, Fifo, FifoRelaxed, Immediate, Mailbox};
        let offered = [Fifo, FifoRelaxed, Mailbox, Immediate];
        assert_eq!(works_out_to(Mailbox, &offered), Some(Mailbox));
        assert_eq!(works_out_to(Immediate, &offered), Some(Immediate));
        assert_eq!(works_out_to(AutoVsync, &offered), Some(FifoRelaxed));
        assert_eq!(works_out_to(AutoVsync, &[Mailbox, Fifo]), Some(Fifo));
        assert_eq!(works_out_to(AutoVsync, &[]), None);
    }

    #[test]
    fn a_window_given_no_picture_says_why() {
        use wgpu::CurrentSurfaceTexture::{Lost, Occluded, Outdated, Timeout, Validation};
        assert_eq!(NotShown::of(&Timeout), NotShown::TimedOut);
        assert_eq!(NotShown::of(&Occluded), NotShown::Covered);
        for given in [Lost, Outdated, Validation] {
            assert_eq!(NotShown::of(&given), NotShown::SetUp);
        }
    }
}
