//! What the operator is told when a configured DeckLink output cannot play.

use std::mem::{Discriminant, discriminant};

use sp_decklink::{State, Why};

use crate::i18n::tf;

/// The last settled state, kept per screen. Remember whether a failure followed playback
/// even if the diagnosis changes while the output is down.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Playing,
    Waiting { kind: Discriminant<Why>, was_playing: bool },
}

impl Status {
    pub fn was_playing(self) -> bool {
        match self {
            Self::Playing => true,
            Self::Waiting { was_playing, .. } => was_playing,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    Trouble,
    Again,
}

/// Decide what to say from the last settled state and the current output state. An attempt
/// in progress leaves the last state in place, so it cannot repeat a notice on its own.
pub fn transition(previous: Option<Status>, state: &State) -> (Option<Status>, Option<Notice>) {
    match state {
        State::Starting => (previous, None),
        State::Waiting(Why::Unsupported) => (None, None),
        State::Playing(_) => {
            (Some(Status::Playing), matches!(previous, Some(Status::Waiting { .. })).then_some(Notice::Again))
        }
        State::Waiting(why) => {
            let now = Some(Status::Waiting {
                kind: discriminant(why),
                was_playing: previous.is_some_and(Status::was_playing),
            });
            (now, (previous != now).then_some(Notice::Trouble))
        }
    }
}

pub fn again_words(screen: &str) -> String {
    tf("notices.decklink.again", "{screen} (DeckLink) is going out again.", &[("screen", screen)])
}

pub fn failure_words(screen: &str, why: &Why, was_playing: bool) -> String {
    match why {
        Why::NotInstalled => tf(
            "notices.decklink.not_installed",
            "{screen} (DeckLink) isn't going out: Blackmagic Desktop Video isn't installed. Install it from Blackmagic Design's website.",
            &[("screen", screen)],
        ),
        Why::TooOld(version) => tf(
            "notices.decklink.too_old",
            "{screen} (DeckLink) isn't going out: Desktop Video {version} is installed, and SoftPresenter needs 16.0 or later. Install the latest from Blackmagic Design's website. Then restart SoftPresenter.",
            &[("screen", screen), ("version", version)],
        ),
        Why::NoDevices { device } if was_playing => tf(
            "notices.decklink.stopped_no_devices",
            "{screen} (DeckLink) stopped: this computer no longer sees {device}. Check its power and cable. If it's in an external box, try switching the box off and on. {screen} starts by itself once the device is seen.",
            &[("screen", screen), ("device", device)],
        ),
        Why::NoDevices { .. } => tf(
            "notices.decklink.no_devices",
            "{screen} (DeckLink) isn't going out: this computer doesn't see any DeckLink device. Check its power and cable. If it's in an external box, try switching the box off and on. {screen} starts by itself once the device is seen.",
            &[("screen", screen)],
        ),
        Why::NotSeen { device, .. } if was_playing => tf(
            "notices.decklink.stopped_not_seen",
            "{screen} (DeckLink) stopped: this computer no longer sees {device}. Check that device, or choose another for {screen} in Settings › Screens.",
            &[("screen", screen), ("device", device)],
        ),
        Why::NotSeen { device, others } => tf(
            "notices.decklink.not_seen",
            "{screen} (DeckLink) isn't going out: {device} isn't seen (this computer sees {others}). Check that device, or choose another for {screen} in Settings › Screens.",
            &[("screen", screen), ("device", device), ("others", &others.join(", "))],
        ),
        Why::InUse { device, .. } => tf(
            "notices.decklink.in_use",
            "{screen} (DeckLink) isn't going out: {device} is in use by another program. Stop that program's output, and {screen} starts by itself.",
            &[("screen", screen), ("device", device)],
        ),
        Why::Profile(device) => tf(
            "notices.decklink.profile",
            "{screen} (DeckLink) isn't going out: {device} can't play out in its card's present profile. Change the profile in Blackmagic Desktop Video Setup, or choose another output for {screen} in Settings › Screens.",
            &[("screen", screen), ("device", device)],
        ),
        Why::NoFormat { device, mode } => tf(
            "notices.decklink.no_format",
            "{screen} (DeckLink) isn't going out: {device} has no format {mode}. Choose another format for {screen} in Settings › Screens.",
            &[("screen", screen), ("device", device), ("mode", mode)],
        ),
        Why::CantKey { device, mode: Some(mode), .. } => tf(
            "notices.decklink.cant_key_mode",
            "{screen} (DeckLink) isn't going out: {device} can't key in {mode}. Turn keying off for {screen} in Settings › Screens, or choose a format it can key in.",
            &[("screen", screen), ("device", device), ("mode", mode)],
        ),
        Why::CantKey { device, mode: None, .. } => tf(
            "notices.decklink.cant_key_profile",
            "{screen} (DeckLink) isn't going out: {device} can't key in its card's present profile. Turn keying off for {screen} in Settings › Screens, or choose a format it can key in.",
            &[("screen", screen), ("device", device)],
        ),
        Why::Stopped(said) | Why::Driver(said) => tf(
            "notices.decklink.stopped",
            "{screen} (DeckLink) stopped: {said} Trying again.",
            &[("screen", screen), ("said", said)],
        ),
        Why::Unsupported => crate::screens::decklink_driver_words(&sp_decklink::Driver::Unsupported),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Language, with_language};

    #[test]
    fn decklink_notices_use_the_approved_english_words() {
        let no_devices = Why::NoDevices { device: "Card 1".to_owned() };
        let not_seen =
            Why::NotSeen { device: "Card 1".to_owned(), others: vec!["Card 2".to_owned(), "Card 3".to_owned()] };
        let keying = sp_decklink::Keying::External;
        let cases = [
            (
                Why::NotInstalled,
                false,
                "Lyrics (DeckLink) isn't going out: Blackmagic Desktop Video isn't installed. Install it from Blackmagic Design's website.",
            ),
            (
                Why::TooOld("15.3.1".to_owned()),
                false,
                "Lyrics (DeckLink) isn't going out: Desktop Video 15.3.1 is installed, and SoftPresenter needs 16.0 or later. Install the latest from Blackmagic Design's website. Then restart SoftPresenter.",
            ),
            (
                no_devices.clone(),
                false,
                "Lyrics (DeckLink) isn't going out: this computer doesn't see any DeckLink device. Check its power and cable. If it's in an external box, try switching the box off and on. Lyrics starts by itself once the device is seen.",
            ),
            (
                not_seen.clone(),
                false,
                "Lyrics (DeckLink) isn't going out: Card 1 isn't seen (this computer sees Card 2, Card 3). Check that device, or choose another for Lyrics in Settings › Screens.",
            ),
            (
                Why::InUse { device: "Card 1".to_owned(), said: "it is in use by another program".to_owned() },
                false,
                "Lyrics (DeckLink) isn't going out: Card 1 is in use by another program. Stop that program's output, and Lyrics starts by itself.",
            ),
            (
                Why::Profile("Card 1".to_owned()),
                false,
                "Lyrics (DeckLink) isn't going out: Card 1 can't play out in its card's present profile. Change the profile in Blackmagic Desktop Video Setup, or choose another output for Lyrics in Settings › Screens.",
            ),
            (
                Why::NoFormat { device: "Card 1".to_owned(), mode: "1080i50".to_owned() },
                false,
                "Lyrics (DeckLink) isn't going out: Card 1 has no format 1080i50. Choose another format for Lyrics in Settings › Screens.",
            ),
            (
                Why::CantKey { device: "Card 1".to_owned(), mode: Some("1080i50".to_owned()), keying },
                false,
                "Lyrics (DeckLink) isn't going out: Card 1 can't key in 1080i50. Turn keying off for Lyrics in Settings › Screens, or choose a format it can key in.",
            ),
            (
                Why::CantKey { device: "Card 1".to_owned(), mode: None, keying },
                false,
                "Lyrics (DeckLink) isn't going out: Card 1 can't key in its card's present profile. Turn keying off for Lyrics in Settings › Screens, or choose a format it can key in.",
            ),
            (
                no_devices,
                true,
                "Lyrics (DeckLink) stopped: this computer no longer sees Card 1. Check its power and cable. If it's in an external box, try switching the box off and on. Lyrics starts by itself once the device is seen.",
            ),
            (
                not_seen,
                true,
                "Lyrics (DeckLink) stopped: this computer no longer sees Card 1. Check that device, or choose another for Lyrics in Settings › Screens.",
            ),
            (
                Why::Stopped("Card 1 stopped taking frames.".to_owned()),
                true,
                "Lyrics (DeckLink) stopped: Card 1 stopped taking frames. Trying again.",
            ),
            (
                Why::Driver("The DeckLink driver could not list its devices.".to_owned()),
                false,
                "Lyrics (DeckLink) stopped: The DeckLink driver could not list its devices. Trying again.",
            ),
            (Why::Unsupported, false, "DeckLink output isn't available on this kind of computer yet."),
        ];
        with_language(Language::English, || {
            for (why, was_playing, english) in cases {
                assert_eq!(failure_words("Lyrics", &why, was_playing), english);
            }
            assert_eq!(again_words("Lyrics"), "Lyrics (DeckLink) is going out again.");
        });
    }

    #[test]
    fn decklink_notices_say_each_failure_kind_once_until_it_plays_again() {
        let (previous, notice) = transition(None, &State::Starting);
        assert!(previous.is_none());
        assert_eq!(notice, None);
        let (mut previous, notice) = transition(
            previous,
            &State::Waiting(Why::NotSeen { device: "Card 1".to_owned(), others: vec!["Card 2".to_owned()] }),
        );
        assert_eq!(notice, Some(Notice::Trouble));
        assert!(!previous.unwrap().was_playing());

        for attempt in 0..30 {
            let (opening, notice) = transition(previous, &State::Starting);
            assert_eq!(notice, None);
            let (next, notice) = transition(
                opening,
                &State::Waiting(Why::NotSeen {
                    device: "Card 1".to_owned(),
                    others: vec![format!("Other card {attempt}")],
                }),
            );
            assert_eq!(notice, None, "retry {attempt}");
            previous = next;
        }

        let (previous, notice) = transition(previous, &State::Waiting(Why::NoDevices { device: "Card 1".to_owned() }));
        assert_eq!(notice, Some(Notice::Trouble));
        assert!(!previous.unwrap().was_playing());

        let playing = State::Playing("1080i50".to_owned());
        let (previous, notice) = transition(previous, &playing);
        assert_eq!(notice, Some(Notice::Again));
        assert_eq!(transition(previous, &playing).1, None);
        assert_eq!(transition(None, &playing).1, None, "no earlier trouble");
        assert_eq!(transition(None, &State::Waiting(Why::Unsupported)).1, None);

        let (previous, notice) = transition(previous, &State::Waiting(Why::Stopped("The card stopped.".to_owned())));
        assert_eq!(notice, Some(Notice::Trouble));
        let (previous, notice) = transition(previous, &State::Waiting(Why::NoDevices { device: "Card 1".to_owned() }));
        assert_eq!(notice, Some(Notice::Trouble));
        assert!(previous.unwrap().was_playing(), "the card disappeared after playing");
    }

    #[test]
    fn each_output_can_report_the_same_words() {
        use crate::notices::{Kind, Notices};

        let failure = State::Waiting(Why::NotInstalled);
        let mut notices = Notices::default();
        for _ in 0..2 {
            let (_, notice) = transition(None, &failure);
            assert_eq!(notice, Some(Notice::Trouble));
            notices.decklink_transition(Kind::Trouble, failure_words("Lyrics", &Why::NotInstalled, false));
        }
        assert_eq!(notices.entries().count(), 2);
    }
}
