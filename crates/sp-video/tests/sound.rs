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
