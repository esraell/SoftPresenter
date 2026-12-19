//! `update install|agree|cancel|daily`: the Updates row's own keys (Settings › About), from the
//! command line, at the computer only (`update` is closed to remote pages, Stream Deck keys and
//! assistants). Each is carried out as its key is (`draw_row_of`), and only while the row offers
//! that key: the row's words are worked out for the state the checks are in now (`view`), so
//! the command and the key can't drift apart. Update and Restart is refused, never carried out
//! silently, while anything is on the screens.

use super::{Act, Build, CHECKS, DEV_VERSION, View, fetch, staged, status, view};
use crate::control::Reply;
use crate::i18n::t;

/// The keys the row offers in a state, each with whether it can be pressed: its key, and the
/// quiet one under it while that line isn't saying why the key is greyed (as the row draws them).
pub(super) fn offered(shown: &View) -> Vec<(Act, bool)> {
    let mut keys: Vec<(Act, bool)> = shown.key.iter().map(|key| (key.act.clone(), key.enabled)).collect();
    if shown.under_key.is_empty() {
        keys.extend(shown.quiet.iter().map(|key| (key.act.clone(), key.enabled)));
    }
    keys
}

/// Whether the row offers this key (`None`: it doesn't), and whether it can be pressed.
fn offers(shown: &View, act: &Act) -> Option<bool> {
    offered(shown).into_iter().find(|(key, _)| key == act).map(|(_, enabled)| enabled)
}

/// What a state a testing aid shows says when one of its keys is asked for: nothing is done.
const STAGED: &str = "A testing aid shows this state (SOFTPRESENTER_UPDATES_SHOW): nothing was done.";

impl crate::App {
    /// The row's words now, as the window would draw them; `on_screen` adds what the window
    /// knows of the screens this moment to what the updater says.
    fn update_row(&self, on_screen: bool) -> View {
        let form = self.running.as_ref().map(|r| r.home_state.clock.known().clone()).unwrap_or_default();
        let build = Build::now();
        view(&status(), &form, Build { waits: build.waits || on_screen, ..build })
    }

    /// `update install|agree [on|off]|cancel|daily on|off`; `None` for any other word.
    pub(super) fn ctl_update_keys(&mut self, args: &[String]) -> Option<Result<Reply, String>> {
        let word = |at: usize| args.get(at).map(|w| w.to_lowercase()).unwrap_or_default();
        Some(match (word(1).as_str(), args.len()) {
            ("install", 2) => self.update_install(),
            ("agree", 2) => self.update_agree(true),
            ("agree", 3) => match word(2).as_str() {
                "on" | "yes" => self.update_agree(true),
                "off" | "no" => self.update_agree(false),
                _ => Err("update agree [on|off]".to_owned()),
            },
            ("cancel", 2) => self.update_cancel(),
            ("daily", 3) => match word(2).as_str() {
                "on" => self.update_daily(true),
                "off" => self.update_daily(false),
                _ => Err("update daily on|off".to_owned()),
            },
            ("daily", _) => Err("update daily on|off".to_owned()),
            _ => return None,
        })
    }

    /// Update and Restart: the version ready goes in and SoftPresenter starts again, as the key
    /// does (the updater's own doing, on the window's next pass). Never while anything is on
    /// the screens: refused, saying so, and nothing is cleared.
    fn update_install(&mut self) -> Result<Reply, String> {
        let on_screen = self.screens_in_use();
        let shown = self.update_row(on_screen);
        match offers(&shown, &Act::Install) {
            None => Err(format!("No new version is ready to put in. {}", shown.sentence)),
            // Something on the screens refuses it whether the row greys its key or asks there:
            // a command never clears the screens.
            Some(_) if on_screen || Build::now().waits => Err(format!(
                "{}: SoftPresenter can't restart now. {}",
                t("settings.updates.waits", "Something is on screen"),
                t("settings.updates.clear_first", "Clear the screens first, then press Update and Restart again.")
            )),
            Some(false) => Err(format!("SoftPresenter can't put it in now. {}", shown.sentence)),
            Some(true) if staged().is_some() => Ok(Reply::done(STAGED)),
            Some(true) => {
                if let Some((install, _)) = CHECKS.install.get() {
                    install();
                }
                crate::applog::event("update", "Update and Restart asked from the command line");
                Ok(Reply::done(format!("{} SoftPresenter puts it in and starts again.", shown.sentence)))
            }
        }
    }

    /// Update When I Quit (`yes`), or Don't Update: the public updater's yes to the version
    /// ready, or that yes taken back. Neither restarts anything.
    fn update_agree(&mut self, yes: bool) -> Result<Reply, String> {
        let shown = self.update_row(false);
        let (act, already) = if yes { (Act::Agree, Act::Disagree) } else { (Act::Disagree, Act::Agree) };
        match offers(&shown, &act) {
            Some(true) if staged().is_some() => Ok(Reply::done(STAGED)),
            Some(true) => {
                fetch::agree(yes);
                Ok(Reply::done(self.update_row(false).sentence))
            }
            // Said already: the other key is the one offered.
            _ if offers(&shown, &already).is_some() => Ok(Reply::done(shown.sentence)),
            _ => Err(format!("No new version is waiting for a yes. {}", shown.sentence)),
        }
    }

    /// Cancel: the download under way stops, and what came down is deleted.
    fn update_cancel(&mut self) -> Result<Reply, String> {
        let shown = self.update_row(false);
        match offers(&shown, &Act::Cancel) {
            None => Err(format!("Nothing is downloading. {}", shown.sentence)),
            Some(false) => Ok(Reply::done("Cancel was asked already: the download stops in a moment.")),
            Some(true) if staged().is_some() => Ok(Reply::done(STAGED)),
            Some(true) => {
                CHECKS.ask_cancel();
                Ok(Reply::done("Cancelling the download: what came down is deleted."))
            }
        }
    }

    /// Check once a day, as Settings › About's switch, which a development build hasn't got
    /// (its own updater looks for newer builds).
    fn update_daily(&mut self, on: bool) -> Result<Reply, String> {
        if DEV_VERSION.is_some() {
            return Err("A development build has no daily check: its updater looks for newer builds.".to_owned());
        }
        let running = self.running.as_mut().ok_or("The app isn't ready.")?;
        running.home_state.updates_daily = on;
        running.home_window.request_redraw();
        Ok(Reply::done(if on {
            "SoftPresenter checks for a newer version once a day, never while anything is on the screens."
        } else {
            "SoftPresenter checks for a newer version only when asked."
        }))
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
        // Something on screen: the key is greyed, and the line under it says why (no quiet key).
        let live = row(Fetch::Ready { version: version() }, Build { waits: true, ..keys });
        assert_eq!(acts(&live), [(Act::Install, false)]);
        assert_eq!(offers(&live, &Act::Install), Some(false));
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
}
