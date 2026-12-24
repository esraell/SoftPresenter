//! What a lost graphics device does to what draws: by itself, as the flag is the whole program's.

use std::panic::catch_unwind;

use sp_render::{device_lost, drawing, lost_from_now_on, panic_is_the_loss, set_device_lost, unless_lost};

#[test]
fn a_panic_is_only_a_picture_not_drawn_while_the_device_is_lost() {
    assert_eq!(unless_lost(|| 1), Some(1));
    let panicked = catch_unwind(|| unless_lost(|| -> i32 { panic!("a fault of ours") }));
    assert!(panicked.is_err(), "a fault goes on as it would have");
    assert!(!panic_is_the_loss());
    let met = unless_lost(|| -> i32 {
        set_device_lost(true);
        assert!(panic_is_the_loss());
        panic!("the graphics library's")
    });
    assert_eq!(met, None);
    assert!(!panic_is_the_loss(), "nothing is caught out here");
    assert_eq!(unless_lost(|| 1), None, "nothing is drawn until another device is there");
    set_device_lost(false);
    assert_eq!(unless_lost(|| 1), Some(1));

    // A driver held the drawing until another device was there: still no fault of the drawing.
    let met = unless_lost(|| -> i32 {
        set_device_lost(true);
        set_device_lost(true);
        assert!(device_lost(), "said twice of one loss");
        set_device_lost(false);
        assert!(!device_lost());
        assert!(panic_is_the_loss());
        drawing(|| assert!(panic_is_the_loss(), "a drawing within it has the same device"));
        panic!("the graphics library's")
    });
    assert_eq!(met, None);
    drawing(|| assert!(!panic_is_the_loss(), "a drawing begun with the new device"));

    // What listens for a device's errors knows of its own device's loss, and of no other's.
    let first = lost_from_now_on();
    assert!(!first());
    set_device_lost(true);
    assert!(first());
    set_device_lost(false);
    let second = lost_from_now_on();
    assert!(first() && !second(), "the first stays lost, and the second is there");
}
