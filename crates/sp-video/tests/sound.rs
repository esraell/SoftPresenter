//! The sound's parts as the app itself is built with them (the crate's own tests are built with
//! what only tests need).

use sp_video::sound::{catching_up, while_catching_up};

/// A video's sound that begins while an output lets go of what it missed begins after that, on
/// every system: were this always false on one, the video's start would not be heard there.
#[test]
fn a_video_can_tell_that_missed_sound_is_being_let_go() {
    assert!(!catching_up());
    assert!(while_catching_up(catching_up));
    assert!(!catching_up());
}

/// With only keys on displays no card is wanted, and that is no error: a video that begins then
/// has its output, and is heard once a fill is on a display. (Nothing is opened here.)
#[cfg(target_os = "linux")]
#[test]
fn an_output_asked_for_while_only_keys_are_on_displays_waits_for_a_fill() {
    use sp_video::sound::{Output, follow_display, sound_way};
    follow_display(None, true);
    if let Some(named) = sound_way().named_by {
        eprintln!("skipped: this computer's settings name its sound card ({named})");
        return;
    }
    let output = Output::open().expect("no error");
    assert!(output.gone().is_some(), "nothing is heard");
    assert!(output.withheld(), "on purpose");
}
