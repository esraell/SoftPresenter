//! A painter readied for video with a device the app knows is lost: by itself, as the flag is the
//! whole program's. It needs a GPU.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use sp_render::vello::util::RenderContext;
use sp_render::{Painter, set_device_lost};

/// The graphics library refuses nothing asked of a lost device: it gives back things that can't
/// be used, and each use of one is an error for whoever listens to the device.
#[test]
fn a_painter_is_not_readied_for_video_with_a_lost_device() {
    let mut context = RenderContext::new();
    pollster::block_on(context.device(None)).expect("these tests need a GPU");
    let (device, queue) = (&context.devices[0].device, &context.devices[0].queue);
    let errors = Arc::new(AtomicUsize::new(0));
    let heard = errors.clone();
    device.on_uncaptured_error(Arc::new(move |_| {
        heard.fetch_add(1, Ordering::Relaxed);
    }));
    let mut painter = Painter::new(device).expect("painter");
    // As the testing aid of the app loses it.
    device.destroy();
    set_device_lost(true);
    let readied = painter.prepare_video(device, queue, 1920, 1080);
    assert!(readied.is_err_and(|why| why.worth_trying_again()), "another device takes its place");
    assert_eq!(errors.load(Ordering::Relaxed), 0, "nothing was asked of the lost one");
}
