use super::{Kind, Notices};
use crate::i18n::{t, tf};
use std::time::{Duration, Instant};

pub(crate) const RETRY: &str = "keychain:try-again";

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub(super) enum SignIn {
    VoxLive,
    TimelyChurch,
    #[serde(rename = "Canva Sync")]
    Canva,
}

impl SignIn {
    const ALL: [Self; 3] = [Self::VoxLive, Self::TimelyChurch, Self::Canva];

    fn name(self) -> &'static str {
        match self {
            Self::VoxLive => "VoxLive",
            Self::TimelyChurch => "TimelyChurch",
            Self::Canva => "Canva Sync",
        }
    }
}

/// Keep the previous result while a retry is reading. A fresh denial matters even when
/// this service was already denied, since the operator may have cleared the notice.
#[derive(Default)]
pub(crate) struct ReadDenial {
    pub(crate) denied: bool,
    fresh: bool,
}

impl ReadDenial {
    pub(crate) fn record(&mut self, denied: bool) {
        *self = Self { denied, fresh: denied };
    }
}

pub(crate) fn try_again() -> &'static str {
    t("notices.keychain.try_again", "Try Again")
}

pub(crate) fn retry_hint() -> &'static str {
    t("notices.keychain.try_again.hint", "Read the saved sign-in again")
}

fn denied_words(names: &[SignIn]) -> String {
    if let [one] = names {
        tf(
            "notices.keychain.denied_one",
            "macOS kept SoftPresenter from reading the saved sign-in for {name}. Nothing is lost. Press Try Again, and when macOS asks, choose Always Allow and type this Mac's password.",
            &[("name", one.name())],
        )
    } else {
        let names = names.iter().map(|name| name.name()).collect::<Vec<_>>().join(", ");
        tf(
            "notices.keychain.denied_many",
            "macOS kept SoftPresenter from reading these saved sign-ins: {names}. Nothing is lost. Press Try Again, and when macOS asks, choose Always Allow and type this Mac's password. It asks once for each.",
            &[("names", &names)],
        )
    }
}

impl Notices {
    /// The entry's Try Again asked for by its id (`notices answer N keychain:try-again`), as its
    /// click asks: the window's next pass reads each sign-in again, one at a time. False when
    /// notice `id` isn't that entry.
    pub(crate) fn ask_keychain_again(&mut self, id: u64) -> bool {
        let found = self.is_keychain(id);
        if found {
            self.keychain_asked = Some(id);
        }
        found
    }

    /// Whether notice `id` is the entry about saved sign-ins macOS kept from SoftPresenter, which
    /// is answered with [`RETRY`].
    pub(crate) fn is_keychain(&self, id: u64) -> bool {
        self.list.iter().any(|notice| notice.id == id && !notice.names.is_empty())
    }

    fn follow_keychain(&mut self, reads: [&mut ReadDenial; 3]) -> bool {
        let mut fresh = false;
        let mut names = Vec::new();
        for (name, read) in SignIn::ALL.into_iter().zip(reads) {
            fresh |= std::mem::take(&mut read.fresh);
            if read.denied {
                names.push(name);
            }
        }
        if let Some(at) = self.list.iter().position(|notice| !notice.names.is_empty()) {
            if names.is_empty() {
                self.list.remove(at);
            } else if self.list[at].names != names {
                self.list[at].text = denied_words(&names);
                self.list[at].names = names;
            } else {
                return false;
            }
        } else if fresh && !names.is_empty() {
            self.push_entry(Kind::Warning, denied_words(&names), None, Vec::new(), false, None);
            self.list[0].names = names;
        } else {
            return false;
        }
        true
    }

    /// Starts only the next read. The app calls this again once that worker has answered.
    fn retry_keychain(
        &mut self,
        reading: bool,
        anything_live: bool,
        displays: &[crate::displays::DisplayInfo],
        screens: &[crate::screens::Screen],
        mut read: impl FnMut(SignIn) -> bool,
    ) -> bool {
        let asked = std::mem::take(&mut self.keychain_asked);
        if !reading && self.keychain_retries.is_empty() {
            self.keychain_retrying = false;
        }
        if let Some(id) = asked
            && !self.keychain_retrying
            && let Some(notice) = self.list.iter().find(|notice| notice.id == id && !notice.names.is_empty())
        {
            self.keychain_retries = notice.names.iter().copied().collect();
            self.keychain_retrying = true;
        }
        if self.keychain_retries.is_empty() {
            return false;
        }
        // Recheck before each read: the screens may have changed while macOS was asking.
        if anything_live && menu_bar_is_output(displays, screens) {
            self.keychain_retries.clear();
            self.refuse(t(
                "notices.keychain.not_on_output",
                "macOS would ask on an audience screen. Clear the screens first, then press Try Again.",
            ));
            return true;
        }
        if !reading {
            while let Some(name) = self.keychain_retries.pop_front() {
                if read(name) {
                    break;
                }
            }
        }
        false
    }
}

pub(crate) fn menu_bar_is_output(
    displays: &[crate::displays::DisplayInfo],
    screens: &[crate::screens::Screen],
) -> bool {
    displays.iter().filter(|display| display.main).any(|display| {
        screens
            .iter()
            .any(|screen| matches!(&screen.output, crate::screens::Output::Display(name) if display.is_named(name)))
    })
}

impl crate::App {
    pub(crate) fn tick_keychain_notices(&mut self) -> Option<Instant> {
        let running = self.running.as_mut()?;
        let state = &mut running.home_state;
        let changed = state.notices.follow_keychain([
            &mut self.voxlive.keychain,
            &mut self.timelychurch.keychain,
            &mut self.canva.keychain,
        ]);
        let reading = self.voxlive.reading_key() || self.timelychurch.reading() || self.canva.reading_sign_in();
        let refused =
            state.notices.retry_keychain(reading, self.show.anything_live(), &state.displays, &state.screens, |name| {
                match name {
                    SignIn::VoxLive => self.voxlive.keychain.denied && self.voxlive.read_key_again(),
                    SignIn::TimelyChurch => self.timelychurch.retry_denied_token(),
                    SignIn::Canva => self.canva.read_sign_in_again(),
                }
            });
        if changed || refused {
            running.home_window.request_redraw();
            self.remote.stir();
        }
        // TimelyChurch may have been started after its tick determined when to look again.
        (!reading && self.timelychurch.reading()).then(|| Instant::now() + Duration::from_millis(250))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Language, with_language};
    use crate::{canva, displays::DisplayInfo, screens, voxlive};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

    #[test]
    fn denied_reads_share_one_warning_and_retry_in_order() {
        with_language(Language::English, || {
            let vox_denied = Arc::new(AtomicBool::new(true));
            let canva_denied = Arc::new(AtomicBool::new(true));
            let vox_reads = Arc::new(AtomicUsize::new(0));
            let canva_reads = Arc::new(AtomicUsize::new(0));
            let mut vox = voxlive::tests::reading_for_keychain_test({
                let (denied, reads) = (vox_denied.clone(), vox_reads.clone());
                move || {
                    reads.fetch_add(1, SeqCst);
                    denied.load(SeqCst)
                }
            });
            let folder = crate::test_folder::folder().join(format!("softpresenter-keychain-{}", std::process::id()));
            let mut canva = canva::tests::reading_for_keychain_test(&folder, {
                let (denied, reads) = (canva_denied.clone(), canva_reads.clone());
                move || {
                    reads.fetch_add(1, SeqCst);
                    denied.load(SeqCst)
                }
            });
            let mut notices = Notices::default();
            let mut timely = ReadDenial::default();
            let read_in = |vox: &mut voxlive::Client, canva: &mut canva::Client| {
                let began = Instant::now();
                while vox.reading_key() || canva.reading_sign_in() {
                    assert!(began.elapsed() < Duration::from_secs(10), "the read did not finish");
                    vox.tick();
                    canva.tick();
                    std::thread::sleep(Duration::from_millis(2));
                }
            };
            read_in(&mut vox, &mut canva);
            assert!(!vox.tell(true, &mut notices), "no separate VoxLive trouble");
            assert!(notices.follow_keychain([&mut vox.keychain, &mut timely, &mut canva.keychain]));
            let warning = notices.to_vec().remove(0);
            assert_eq!(notices.entries().count(), 1);
            assert_eq!(warning.kind, Kind::Warning);
            assert_eq!(notices.look(), super::super::Look::Warning(1));
            assert_eq!(
                warning.text,
                "macOS kept SoftPresenter from reading these saved sign-ins: VoxLive, Canva Sync. Nothing is lost. Press Try Again, and when macOS asks, choose Always Allow and type this Mac's password. It asks once for each."
            );
            let remote = warning.remote_entry();
            assert_eq!(remote["kind"], "keychain-denied");
            assert_eq!(remote["names"], serde_json::json!(["VoxLive", "Canva Sync"]));

            let displays = [
                DisplayInfo { name: "Desk".to_owned(), main: true, ..DisplayInfo::default() },
                DisplayInfo { name: "Hall".to_owned(), index: 1, ..DisplayInfo::default() },
            ];
            let mut screen = screens::Screen::new("Output".to_owned(), screens::Output::Display("Desk".to_owned()));
            screen.kind = screens::Kind::Stage;
            notices.keychain_asked = Some(warning.id);
            assert!(notices.retry_keychain(false, true, &displays, &[screen.clone()], |_| {
                panic!("Try Again would ask on a stage screen")
            }));
            assert_eq!(
                notices.refused(),
                Some("macOS would ask on an audience screen. Clear the screens first, then press Try Again.")
            );
            for _ in 0..10 {
                vox.tick();
                canva.tick();
                assert!(!vox.tell(true, &mut notices));
            }
            assert_eq!((vox_reads.load(SeqCst), canva_reads.load(SeqCst)), (1, 1));

            // Recover VoxLive first. A newer entry above it must stay above it.
            notices.info("A later entry");
            vox_denied.store(false, SeqCst);
            notices.keychain_asked = Some(warning.id);
            screen.output = screens::Output::Display("Hall".to_owned());
            let screens = [screen];
            let mut asked = Vec::new();
            for expected in [SignIn::VoxLive, SignIn::Canva] {
                assert!(!notices.retry_keychain(false, true, &displays, &screens, |name| {
                    asked.push(name);
                    match name {
                        SignIn::VoxLive => vox.read_key_again(),
                        SignIn::Canva => canva.read_sign_in_again(),
                        _ => panic!("an unlisted sign-in was read"),
                    }
                }));
                assert_eq!(asked.last(), Some(&expected));
                assert!(!notices.retry_keychain(true, true, &displays, &screens, |_| {
                    panic!("reads must wait for the previous one")
                }));
                read_in(&mut vox, &mut canva);
                notices.follow_keychain([&mut vox.keychain, &mut timely, &mut canva.keychain]);
            }
            assert_eq!(asked, [SignIn::VoxLive, SignIn::Canva]);
            assert_eq!((vox_reads.load(SeqCst), canva_reads.load(SeqCst)), (2, 2));
            let entries = notices.to_vec();
            assert_eq!(entries[0].text, "A later entry");
            assert_eq!((entries[1].id, entries[1].time), (warning.id, warning.time));
            assert_eq!(
                entries[1].text,
                "macOS kept SoftPresenter from reading the saved sign-in for Canva Sync. Nothing is lost. Press Try Again, and when macOS asks, choose Always Allow and type this Mac's password."
            );

            // Recover the other sign-in with its own card's read.
            let mark = notices.mark();
            canva_denied.store(false, SeqCst);
            assert!(canva.read_sign_in_again());
            read_in(&mut vox, &mut canva);
            assert!(notices.follow_keychain([&mut vox.keychain, &mut timely, &mut canva.keychain]));
            assert_eq!(notices.entries().count(), 1);
            assert_eq!(notices.mark(), mark);
        });
    }

    #[test]
    fn a_fresh_denial_can_return_after_clear_all() {
        let [mut vox, mut timely, mut canva] = std::array::from_fn(|_| ReadDenial::default());
        let mut notices = Notices::default();
        vox.record(true);
        timely.record(true);
        canva.record(true);
        assert!(notices.follow_keychain([&mut vox, &mut timely, &mut canva]));
        let first = notices.entries().next().unwrap();
        assert_eq!(first.remote_entry()["names"], serde_json::json!(["VoxLive", "TimelyChurch", "Canva Sync"]));
        let old_id = first.id;
        notices.clear_all();
        assert!(!notices.follow_keychain([&mut vox, &mut timely, &mut canva]));
        timely.record(true);
        assert!(notices.follow_keychain([&mut vox, &mut timely, &mut canva]));
        assert!(notices.entries().next().unwrap().id > old_id);
    }
}
