//! The notice that the screens are drawn in software, with no graphics card or chip, and so
//! slowly: once per start, in the operator's list of notices alone. Closed there (Don't Show Again,
//! or Clear All), it stays away on this computer until other graphics draw
//! ([`crate::service::Prefs::slow_screens_closed`]). Settings › Screens and "Ready for the
//! service?" go on saying it, with what to install.

use crate::notices::Notices;
use crate::outside::Waiting;

/// What was said of it in this run.
#[derive(Debug, Default)]
pub struct Said {
    /// The graphics the notice in the list is about.
    of: Option<String>,
}

impl Said {
    /// Follows the graphics that draw, each time the app wakes: `software` is their name where
    /// they draw in software, and `closed` those it was closed for, as the settings keep it.
    pub fn follow(&mut self, software: Option<&str>, closed: &mut Option<String>, notices: &mut Notices) {
        // Said, and gone from the list: closed, whichever way.
        if self.of.is_some() && !notices.asks_about(Waiting::SlowScreens) {
            *closed = self.of.take();
        }
        // Closed for other graphics than draw now, a card or chip among them: that is over.
        if closed.as_deref() != software {
            *closed = None;
        }
        if self.of.as_deref() != software && self.of.take().is_some() {
            notices.settle(Waiting::SlowScreens);
        }
        if let Some(name) = software
            && self.of.is_none()
            && closed.is_none()
        {
            notices.slow_screens();
            self.of = Some(name.to_owned());
        }
    }
}

impl crate::App {
    /// Says it where it is owed: not in a quiet copy or one that saves a picture, nor in one
    /// that runs its screens only (a Room box), nor before the setup is out of the way.
    pub(crate) fn slow_screens_tick(&mut self) {
        if self.quiet() || crate::screens_only::on() {
            return;
        }
        let Some(running) = self.running.as_mut() else { return };
        let state = &mut running.home_state;
        if state.setup.is_some() {
            return;
        }
        let software = state.drawn_in_software.map(|_| self.media_check.graphics.as_str());
        state.slow_screens.follow(software, &mut state.slow_screens_closed, &mut state.notices);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notices::{Kind, NOT_AGAIN, SCREENS_SETTINGS};
    use crate::service::Prefs;

    const WARP: Option<&str> = Some("Microsoft Basic Render Driver");
    const MESA: Option<&str> = Some("llvmpipe (LLVM 19.1.7, 256 bits)");

    fn stands(notices: &Notices) -> usize {
        notices.entries().filter(|entry| entry.about == Some(Waiting::SlowScreens)).count()
    }

    /// The next start: only what the settings keep is left, read as they are written.
    fn next_start(closed: &Option<String>) -> (Said, Option<String>, Notices) {
        let kept = Prefs { slow_screens_closed: closed.clone(), ..Prefs::default() };
        let read: Prefs = serde_json::from_str(&serde_json::to_string(&kept).unwrap()).unwrap();
        (Said::default(), read.slow_screens_closed, Notices::default())
    }

    #[test]
    fn closed_it_stays_away_with_the_same_graphics_and_is_back_with_others() {
        let (mut said, mut closed, mut notices) = next_start(&None);
        for _ in 0..3 {
            said.follow(WARP, &mut closed, &mut notices);
        }
        assert_eq!((stands(&notices), closed.as_deref()), (1, None), "once, however often the app wakes");
        // Read and left there: not closed, so the next start says it again.
        notices.mark_seen();
        said.follow(WARP, &mut closed, &mut notices);
        assert_eq!((stands(&notices), closed.as_deref()), (1, None));
        let (mut said, mut closed, mut notices) = next_start(&closed);
        said.follow(WARP, &mut closed, &mut notices);
        assert_eq!(stands(&notices), 1);

        // Closed: away for the rest of this run, and at the next start with the same graphics.
        notices.settle(Waiting::SlowScreens);
        for _ in 0..3 {
            said.follow(WARP, &mut closed, &mut notices);
        }
        assert_eq!((stands(&notices), closed.as_deref()), (0, WARP));
        let (mut said, mut closed, mut notices) = next_start(&closed);
        said.follow(WARP, &mut closed, &mut notices);
        assert_eq!((stands(&notices), closed.as_deref()), (0, WARP), "the same graphics: quiet");

        // Other graphics, in software too: back.
        said.follow(MESA, &mut closed, &mut notices);
        assert_eq!((stands(&notices), closed.as_deref()), (1, None), "other graphics: back");
        // A graphics card draws: nothing is said, and what was closed before counts no more.
        said.follow(None, &mut closed, &mut notices);
        assert_eq!((stands(&notices), closed.as_deref()), (0, None));
        let (mut said, mut closed, mut notices) = next_start(&WARP.map(str::to_owned));
        said.follow(None, &mut closed, &mut notices);
        said.follow(WARP, &mut closed, &mut notices);
        assert_eq!(stands(&notices), 1, "the driver was there, and is gone again");
    }

    #[test]
    fn clear_all_closes_it_and_other_notices_never_push_it_out() {
        let (mut said, mut closed, mut notices) = next_start(&None);
        said.follow(WARP, &mut closed, &mut notices);
        for at in 0..2 * crate::notices::KEPT {
            notices.info(format!("Song {at} is in"));
        }
        said.follow(WARP, &mut closed, &mut notices);
        assert_eq!((stands(&notices), closed.as_deref()), (1, None));
        notices.clear_all();
        said.follow(WARP, &mut closed, &mut notices);
        assert_eq!((stands(&notices), closed.as_deref()), (0, WARP));
    }

    #[test]
    fn it_leads_to_the_screens_settings_and_a_page_is_told_without_its_keys() {
        let mut notices = Notices::default();
        notices.slow_screens();
        let entry = notices.entries().next().unwrap().clone();
        assert_eq!(entry.kind, Kind::Warning);
        assert_eq!(notices.answer(entry.id, SCREENS_SETTINGS), Some((Waiting::SlowScreens, true)));
        assert_eq!(notices.answer(entry.id, NOT_AGAIN), Some((Waiting::SlowScreens, false)));
        let page = entry.for_elsewhere();
        assert!(page.actions.is_empty() && page.text == entry.text);
    }

    /// Settings with nothing closed are written as before, and an older version leaves the field
    /// out as it leaves out any it doesn't know.
    #[test]
    fn the_settings_say_nothing_of_it_until_it_is_closed() {
        let written = |closed: Option<&str>| {
            let prefs = Prefs { slow_screens_closed: closed.map(str::to_owned), ..Prefs::default() };
            serde_json::to_value(&prefs).unwrap()
        };
        assert!(written(None).get("slow_screens_closed").is_none());
        let mut newer = written(WARP);
        assert_eq!(newer["slow_screens_closed"], "Microsoft Basic Render Driver");
        newer["a_field_of_a_later_version"] = serde_json::json!({"of": ["any", "kind"]});
        assert!(serde_json::from_value::<Prefs>(newer).is_ok());
    }
}
