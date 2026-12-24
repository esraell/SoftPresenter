//! A graphics device that is lost: the driver was restarted, updated or stopped answering, a
//! laptop changed cards, or the card was taken away. Nothing can be drawn with it any more, and
//! everything made with it (every texture, every window's surface) goes with it.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use sp_render::wgpu;

/// Says it in the log when this device is lost. The graphics library calls this once, on the
/// thread whose work found out, and keeps the errors that follow to itself.
pub fn watch(device: &wgpu::Device) {
    device.set_device_lost_callback(|reason, message| {
        if reason != wgpu::DeviceLostReason::Destroyed {
            lost(&message);
        }
    });
}

fn lost(message: &str) {
    crate::applog::problem(
        "gpu",
        &format!(
            "The graphics device was lost ({message}). Nothing can be drawn until SoftPresenter is started again."
        ),
    );
}

/// Whose work finds out that the device is lost, for the testing aid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The operator's window, as it is drawn.
    Window,
    /// The screens' thread, as a drawing of every screen begins.
    Screens,
}

/// How many new slides have been put on the screens (counted by their thread).
static SLIDES: AtomicUsize = AtomicUsize::new(0);

pub fn new_slide() {
    SLIDES.fetch_add(1, Ordering::Relaxed);
}

/// Testing aid: SOFTPRESENTER_LOSE_GPU=<place>@<slides> (several with `;` between) really loses
/// the graphics device, on the window's thread (`window`) or the screens' (`screens`), in its
/// first drawing after that many new slides have been put on screen. The device is destroyed,
/// and the loss told at once on that thread, as the graphics library tells one it finds; on
/// DirectX 12 the system itself is asked to remove the device (`ID3D12Device5::RemoveDevice`),
/// and the graphics library finds out by itself, as it does when a driver restarts. No driver
/// is reset and no other program notices.
fn asked(asked: &str) -> Option<Vec<(Place, usize)>> {
    let one = |one: &str| {
        let (place, slides) = one.trim().split_once('@')?;
        let place = match place.trim() {
            "window" => Place::Window,
            "screens" => Place::Screens,
            _ => return None,
        };
        Some((place, slides.trim().parse().ok()?))
    };
    asked.split(';').map(one).collect()
}

/// Loses the device here if the testing aid asks for it now.
pub fn aid(device: &wgpu::Device, place: Place) {
    static LEFT: std::sync::OnceLock<Option<Arc<Mutex<Vec<(Place, usize)>>>>> = std::sync::OnceLock::new();
    let left = LEFT.get_or_init(|| {
        let asked = asked(&crate::testing_aids::var("SOFTPRESENTER_LOSE_GPU")?)?;
        Some(Arc::new(Mutex::new(asked)))
    });
    let Some(left) = left else { return };
    {
        let mut left = left.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let slides = SLIDES.load(Ordering::Relaxed);
        let Some(at) = left.iter().position(|(whose, after)| *whose == place && *after <= slides) else { return };
        left.remove(at);
    }
    crate::applog::event("gpu", &format!("Testing aid: the graphics device is lost here ({place:?})"));
    #[cfg(windows)]
    if device.adapter_info().backend == wgpu::Backend::Dx12 {
        wgpu::hal::dx12::remove_device_at_next_submit();
        return;
    }
    device.destroy();
    lost("Testing aid");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_testing_aid_says_where_and_after_how_many_slides() {
        assert_eq!(asked("window@0"), Some(vec![(Place::Window, 0)]));
        assert_eq!(asked("screens@2; window@3"), Some(vec![(Place::Screens, 2), (Place::Window, 3)]));
        for bad in ["", "window", "screens@", "screens@x", "stage@1", "screens@1;"] {
            assert_eq!(asked(bad), None, "{bad:?}");
        }
    }
}
