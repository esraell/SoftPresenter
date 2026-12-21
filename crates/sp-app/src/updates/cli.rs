//! `update install|agree|cancel|daily`: the Updates row's own keys (Settings › About), from the
//! command line, at the computer only (`update` is closed to remote pages, Stream Deck keys and
//! assistants). Each is carried out as its key is (`draw_row_of`), and only while the row offers
//! that key: the row's words are worked out for the state the checks are in now (`view`), so
//! the command and the key can't drift apart. `agree`, `cancel` and `daily` are carried out by plan
//! and apply (`commands::updates`): [`App::update_key_plan`](crate::App::update_key_plan) says
//! what the key would do, and nothing is asked of the updater before it is carried out.
//! Whether a version ready can be put in is known only as it is tried, so `install` has no plan.
//! Update and Restart is refused, saying so, while anything is on the screens: the window's key
//! asks then (Clear and Restart, or Cancel), and a command neither asks nor clears the screens.

use super::{Act, Build, CHECKS, DEV_VERSION, Restart, View, fetch, staged, status, view};
use crate::commands::updates::Planned;
use crate::control::Reply;
use crate::i18n::t;
use crate::on_screen::OnScreen;

/// The keys the row offers in a state, each with whether it can be pressed: its key, and the
/// quiet one under it.
pub(super) fn offered(shown: &View) -> Vec<(Act, bool)> {
    shown.key.iter().chain(&shown.quiet).map(|key| (key.act.clone(), key.enabled)).collect()
}

/// Whether the row offers this key (`None`: it doesn't), and whether it can be pressed.
fn offers(shown: &View, act: &Act) -> Option<bool> {
    offered(shown).into_iter().find(|(key, _)| key == act).map(|(_, enabled)| enabled)
}

/// What a state a testing aid shows says when one of its keys is asked for: nothing is done.
pub(crate) const STAGED: &str = "A testing aid shows this state (SOFTPRESENTER_UPDATES_SHOW): nothing was done.";

/// What the key these words name would do, from the row as it is `shown`.
fn key_plan(words: &[String], shown: impl Fn() -> View, staged: bool) -> Result<Planned, String> {
    let word = |at: usize| words.get(at).map(|w| w.to_lowercase()).unwrap_or_default();
    match (word(0).as_str(), words.len()) {
        ("agree", 1) => agree_plan(&shown(), true, staged),
        ("agree", 2) => match word(1).as_str() {
            "on" | "yes" => agree_plan(&shown(), true, staged),
            "off" | "no" => agree_plan(&shown(), false, staged),
            _ => Err("update agree [on|off]".to_owned()),
        },
        ("cancel", 1) => cancel_plan(&shown(), staged),
        ("daily", 2) => match word(1).as_str() {
            // A development build has no such switch (its own updater looks for newer builds).
            "on" | "off" if DEV_VERSION.is_some() => {
                Err("A development build has no daily check: its updater looks for newer builds.".to_owned())
            }
            on @ ("on" | "off") => Ok(Planned::Daily(on == "on")),
            _ => Err("update daily on|off".to_owned()),
        },
        ("daily", _) => Err("update daily on|off".to_owned()),
        _ => Err(super::USAGE.to_owned()),
    }
}

/// Update When I Quit (`yes`), or Don't Update, with the row as `shown` (`staged`: by a testing
/// aid): the public updater's yes to the version ready, or that yes taken back. Neither restarts
/// anything.
fn agree_plan(shown: &View, yes: bool, staged: bool) -> Result<Planned, String> {
    let (act, already) = if yes { (Act::Agree, Act::Disagree) } else { (Act::Disagree, Act::Agree) };
    match offers(shown, &act) {
        Some(true) if staged => Ok(Planned::Staged),
        Some(true) => Ok(Planned::Agree { yes, said_already: false }),
        // Said already: the other key is the one offered.
        _ if offers(shown, &already).is_some() => Ok(Planned::Agree { yes, said_already: true }),
        _ => Err(format!("No new version is waiting for a yes. {}", shown.sentence)),
    }
}

/// Cancel, with the row as `shown` (`staged`: by a testing aid).
fn cancel_plan(shown: &View, staged: bool) -> Result<Planned, String> {
    match offers(shown, &Act::Cancel) {
        None => Err(format!("Nothing is downloading. {}", shown.sentence)),
        Some(true) if staged => Ok(Planned::Staged),
        Some(open) => Ok(Planned::Cancel { asked_already: !open }),
    }
}

/// Whether Update and Restart may be carried out with the row as `shown` and `up` on the screens,
/// or its refusal. The row's key asks while anything is on the screens; a command is refused then,
/// and nothing is cleared.
fn may_install(shown: &View, up: OnScreen) -> Result<(), String> {
    match offers(shown, &Act::Install) {
        None => Err(format!("No new version is ready to put in. {}", shown.sentence)),
        Some(_) if !up.is_empty() => Err(format!(
            "{}: SoftPresenter can't restart now. {}",
            t("settings.updates.waits", "Something is on screen"),
            t("settings.updates.clear_first", "Clear the screens first, then press Update and Restart again.")
        )),
        Some(false) => Err(format!("SoftPresenter can't put it in now. {}", shown.sentence)),
        Some(true) => Ok(()),
    }
}

/// What `update install` answers. It is only asked for: the window's loop puts the version in at
/// its next pass, and doesn't when something went on screen meanwhile or the download isn't as it
/// should be. So nothing more is promised.
fn install_asked(shown: &View) -> String {
    let asked = t(
        "settings.updates.install_asked",
        "Update and Restart was asked for. SoftPresenter restarts in a moment, if the screens are still clear and the download passes its checks. If not, nothing is changed.",
    );
    format!("{} {asked}", shown.sentence)
}

impl crate::App {
    /// The row's words now, as the window would draw them for `build`.
    fn update_row(&self, build: Build) -> View {
        let form = self.running.as_ref().map(|r| r.home_state.clock.known().clone()).unwrap_or_default();
        view(&status(), &form, build)
    }

    /// What `update agree [on|off]|cancel|daily on|off` would do now (`words`: those after
    /// `update`), or its refusal. Nothing is changed, and nothing asked of the updater.
    pub(crate) fn update_key_plan(&self, words: &[String]) -> Result<Planned, String> {
        key_plan(words, || self.update_row(Build::now()), staged().is_some())
    }

    /// Does what the key was planned to do, as pressing it does.
    pub(crate) fn update_key(&mut self, planned: Planned) -> Result<Reply, String> {
        Ok(match planned {
            Planned::Staged => Reply::done(STAGED),
            Planned::Agree { yes, said_already } => {
                if !said_already {
                    fetch::agree(yes);
                }
                Reply::done(self.update_row(Build::now()).sentence)
            }
            // The download under way stops, and what came down is deleted.
            Planned::Cancel { asked_already: true } => {
                Reply::done("Cancel was asked already: the download stops in a moment.")
            }
            Planned::Cancel { asked_already: false } => {
                CHECKS.ask_cancel();
                Reply::done("Cancelling the download: what came down is deleted.")
            }
            // Check once a day, as Settings › About's switch.
            Planned::Daily(on) => {
                let running = self.running.as_mut().ok_or("The app isn't ready.")?;
                running.home_state.updates_daily = on;
                running.home_window.request_redraw();
                Reply::done(if on {
                    "SoftPresenter checks for a newer version once a day, never while anything is on the screens."
                } else {
                    "SoftPresenter checks for a newer version only when asked."
                })
            }
        })
    }

    /// Update and Restart: the version ready goes in and SoftPresenter starts again, as the key
    /// does (the window's loop puts it in at its next pass, if the screens are still clear then:
    /// `restart_now`). Never while anything is on the screens: refused, saying so, and nothing is
    /// cleared.
    pub(super) fn update_install(&mut self) -> Result<Reply, String> {
        // What is on the screens this moment, with what a testing aid's state shows on them; and
        // the row as it is before it asks anything.
        let now = self.on_screen();
        let up = staged().map_or(now, |staged| OnScreen::from_bits(now.bits() | staged.up.bits()));
        let shown = self.update_row(Build { up, asking: false, ..Build::now() });
        may_install(&shown, up)?;
        if staged().is_some() {
            return Ok(Reply::done(STAGED));
        }
        let running = self.running.as_mut().ok_or("The app isn't ready.")?;
        running.home_state.restart_asked = Some(Restart::Pressed);
        running.home_window.request_redraw();
        crate::applog::event("update", "Update and Restart asked from the command line");
        Ok(Reply::done(install_asked(&shown)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updates::{Fetch, Status};

    fn row(fetch: Fetch, build: Build) -> View {
        let status = Status { fetch: Some(fetch), ..Status::default() };
        view(&status, &crate::clock::TimeForm::default(), build)
    }

    fn acts(shown: &View) -> Vec<(Act, bool)> {
        offered(shown)
    }

    #[test]
    fn the_keys_a_command_may_press_are_the_ones_the_row_draws() {
        let keys = Build { keys: true, ..Build::default() };
        let version = || "0.9.1".to_owned();
        // A development build's version ready: Update and Restart, and Check Now quietly.
        let ready = row(Fetch::Ready { version: version() }, keys);
        assert_eq!(acts(&ready), [(Act::Install, true), (Act::Check, true)]);
        assert_eq!(may_install(&ready, OnScreen::NOTHING), Ok(()));
        let asked = install_asked(&ready);
        assert!(asked.starts_with(&ready.sentence) && asked.contains(" if the screens are still clear "), "{asked}");
        // Something on screen: the key is never greyed, and pressing it asks; the command is
        // refused, and so it is while the row asks.
        let up = OnScreen::NOTHING.with(crate::on_screen::Up::Song);
        let live = row(Fetch::Ready { version: version() }, Build { up, ..keys });
        assert_eq!(acts(&live), [(Act::Install, true), (Act::Check, true)]);
        assert!(may_install(&live, up).is_err_and(|said| said.starts_with("Something is on screen: ")));
        let asking = row(Fetch::Ready { version: version() }, Build { up, asking: true, ..keys });
        assert_eq!(acts(&asking), [(Act::ClearAndInstall, true), (Act::KeepScreens, true)]);
        assert!(may_install(&asking, up).is_err());
        // The public updater's: Update When I Quit first; then Update and Restart, Don't Update.
        let asks = Build { asks: true, ..keys };
        assert_eq!(offers(&row(Fetch::Ready { version: version() }, asks), &Act::Agree), Some(true));
        assert_eq!(offers(&row(Fetch::Ready { version: version() }, asks), &Act::Install), None);
        let agreed = row(Fetch::Agreed { version: version() }, asks);
        assert_eq!(acts(&agreed), [(Act::Install, true), (Act::Disagree, true)]);
        // Coming down: Cancel, greyed once asked.
        let down = || Fetch::Downloading { version: version(), done: 1, total: 10 };
        assert_eq!(offers(&row(down(), keys), &Act::Cancel), Some(true));
        assert_eq!(offers(&row(down(), Build { cancelling: true, ..keys }), &Act::Cancel), Some(false));
        assert_eq!(offers(&row(down(), keys), &Act::Install), None);
        // A version that goes in at quit with no key of the updater's: nothing to put in now.
        let quit = row(Fetch::Ready { version: version() }, Build::default());
        assert_eq!(acts(&quit), [(Act::Check, true)]);
        // No check made: Check Now only.
        let never = view(&Status::default(), &crate::clock::TimeForm::default(), keys);
        assert_eq!(acts(&never), [(Act::Check, true)]);
    }

    #[test]
    fn a_key_is_planned_as_the_row_offers_it() {
        let asks = Build { keys: true, asks: true, ..Build::default() };
        let version = || "0.9.1".to_owned();
        let said = |yes, said_already| Ok(Planned::Agree { yes, said_already });
        let ready = row(Fetch::Ready { version: version() }, asks);
        assert_eq!(agree_plan(&ready, true, false), said(true, false));
        assert_eq!(agree_plan(&ready, false, false), said(false, true), "no yes to take back");
        assert_eq!(agree_plan(&ready, true, true), Ok(Planned::Staged), "a testing aid's row");
        let agreed = row(Fetch::Agreed { version: version() }, asks);
        assert_eq!(agree_plan(&agreed, true, false), said(true, true));
        assert_eq!(agree_plan(&agreed, false, false), said(false, false));
        assert!(cancel_plan(&agreed, false).is_err_and(|said| said.starts_with("Nothing is downloading.")));
        let down = |cancelling| {
            row(Fetch::Downloading { version: version(), done: 1, total: 10 }, Build { cancelling, ..asks })
        };
        assert_eq!(cancel_plan(&down(false), false), Ok(Planned::Cancel { asked_already: false }));
        assert_eq!(cancel_plan(&down(true), false), Ok(Planned::Cancel { asked_already: true }));
        assert!(agree_plan(&down(false), true, false).is_err());
    }

    /// With a version ready, or agreed to, `on`, `yes` and the bare word say yes, and `off` and
    /// `no` take it back: each is the row's, sent and tried alike, and plans the same.
    #[test]
    fn yes_and_no_are_on_and_off() {
        let asks = Build { keys: true, asks: true, ..Build::default() };
        let version = || "0.9.1".to_owned();
        for (fetch, agreed) in
            [(Fetch::Ready { version: version() }, false), (Fetch::Agreed { version: version() }, true)]
        {
            for (said, yes) in
                [("", true), ("on", true), ("yes", true), ("YES", true), ("off", false), ("no", false), ("No", false)]
            {
                let sent: Vec<String> =
                    ["update", "agree", said].into_iter().filter(|word| !word.is_empty()).map(str::to_owned).collect();
                let parsed = crate::commands::perform::planned(&sent).unwrap_or_else(|| panic!("{said}: no row"));
                assert_eq!(parsed.spec.id, "update.agree", "{said}");
                assert_eq!(
                    key_plan(&parsed.words[1..], || row(fetch.clone(), asks), false),
                    Ok(Planned::Agree { yes, said_already: yes == agreed }),
                    "{said}, agreed: {agreed}"
                );
            }
        }
    }
}
