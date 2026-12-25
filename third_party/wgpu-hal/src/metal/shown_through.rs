//! SoftPresenter: the queue a window's pictures are shown through.
//!
//! The published crate shows every picture through the queue all drawing goes to. On an Intel Mac
//! with AMD graphics (iMac of 2015, Radeon R9 M395, macOS 12.7.6) one picture shown by itself, a
//! second or so from the ones around it, could leave that queue standing: what was handed to it
//! next was taken on by the system up to 1.1 s later, though the graphics had nothing to do and
//! took on work from any other queue at once. The clock in the operator's window, drawn once a
//! second, held up the audience's slides so. The figures are in `PROVENANCE.md`.
//!
//! So on Intel Macs each surface shows its pictures through a queue of its own, which carries
//! nothing else. The graphics themselves keep the order, by an event: the drawing's queue signals
//! it behind the picture's work, and the surface's queue shows the picture once it is signalled.
//! No thread waits. Each picture has a higher number than the one before, and a wait ends at its
//! number or any higher: should a signal be lost with work the graphics gave up, the next picture's
//! frees both, and with no next one the system ends the wait itself (after 5 s on a Mac mini of
//! 2014), while the drawing's queue works on. Everywhere else a picture is shown as in the
//! published crate.

use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_metal::{MTLCommandBuffer, MTLCommandQueue, MTLDevice as _, MTLEvent};
use parking_lot::Mutex;

/// This is a build for Intel Macs.
const INTEL_MAC: bool = cfg!(all(target_os = "macos", target_arch = "x86_64"));

/// A surface's own queue, made with its first picture and let go with the surface.
#[derive(Debug, Default)]
pub(super) struct ShownThrough(Mutex<Option<Own>>);

#[derive(Debug)]
struct Own {
    /// The queue whose drawings are shown: for another one (another device) this is made anew.
    drawing: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    drawn: Retained<ProtocolObject<dyn MTLEvent>>,
    /// The number the event was last signalled with, one for each picture.
    pictures: u64,
}

impl Own {
    fn new(drawing: &Retained<ProtocolObject<dyn MTLCommandQueue>>) -> Option<Self> {
        let device = drawing.device();
        Some(Self {
            drawing: drawing.clone(),
            queue: device.newCommandQueue()?,
            drawn: device.newEvent()?,
            pictures: 0,
        })
    }
}

impl ShownThrough {
    /// The command buffer that shows the picture last drawn on `drawing`. When no queue or event
    /// can be had, it is one of `drawing` itself, as in the published crate.
    pub(super) fn command_buffer(
        &self,
        drawing: &Retained<ProtocolObject<dyn MTLCommandQueue>>,
    ) -> Retained<ProtocolObject<dyn MTLCommandBuffer>> {
        let own = INTEL_MAC.then(|| self.behind(drawing)).flatten();
        own.unwrap_or_else(|| drawing.commandBuffer().unwrap())
    }

    /// One of the surface's own queue, which waits for all that `drawing` was handed until now.
    fn behind(
        &self,
        drawing: &Retained<ProtocolObject<dyn MTLCommandQueue>>,
    ) -> Option<Retained<ProtocolObject<dyn MTLCommandBuffer>>> {
        let mut own = self.0.lock();
        if own.as_ref().is_none_or(|own| own.drawing != *drawing) {
            *own = Own::new(drawing);
        }
        let own = own.as_mut()?;
        let (drawn, shown) = (drawing.commandBuffer()?, own.queue.commandBuffer()?);
        own.pictures += 1;
        drawn.encodeSignalEvent_value(&own.drawn, own.pictures);
        drawn.commit();
        shown.encodeWaitForEvent_value(&own.drawn, own.pictures);
        Some(shown)
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use objc2_metal::{MTLCommandBufferStatus, MTLCreateSystemDefaultDevice};

    /// Pictures come out behind their drawings, one number after the other, and another device's
    /// queue has a queue of its own made.
    #[test]
    fn a_picture_is_shown_behind_its_drawing_from_another_queue() {
        let Some(device) = MTLCreateSystemDefaultDevice() else { return };
        let (one, other) = (device.newCommandQueue().unwrap(), device.newCommandQueue().unwrap());
        let shown_through = ShownThrough::default();
        for (drawing, pictures) in [(&one, 1), (&one, 2), (&other, 1)] {
            let shown = shown_through.behind(drawing).unwrap();
            let own = shown_through.0.lock();
            let own = own.as_ref().unwrap();
            assert_eq!(own.pictures, pictures);
            assert!(own.drawing == *drawing && own.queue != *drawing);
            assert!(shown.commandQueue() == own.queue);
            shown.commit();
            shown.waitUntilCompleted();
            assert_eq!(shown.status(), MTLCommandBufferStatus::Completed);
        }
    }

    /// A signal lost with the work before it holds a picture up only until the next one.
    #[test]
    fn a_lost_signal_is_made_good_by_the_next_picture() {
        let Some(device) = MTLCreateSystemDefaultDevice() else { return };
        let drawing = device.newCommandQueue().unwrap();
        let shown_through = ShownThrough::default();
        shown_through.behind(&drawing).unwrap().commit();
        // As if this picture's number had never been signalled.
        let held = {
            let mut own = shown_through.0.lock();
            let own = own.as_mut().unwrap();
            own.pictures += 1;
            let held = own.queue.commandBuffer().unwrap();
            held.encodeWaitForEvent_value(&own.drawn, own.pictures);
            held
        };
        held.commit();
        let next = shown_through.behind(&drawing).unwrap();
        next.commit();
        next.waitUntilCompleted();
        assert_eq!(held.status(), MTLCommandBufferStatus::Completed);
        assert_eq!(next.status(), MTLCommandBufferStatus::Completed);
    }
}
