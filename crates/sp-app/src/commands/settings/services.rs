//! The connected services' own small commands: the notices seen or cleared, AirPlay's name and
//! its asking, and its screen ended; VoxLive's screens found again and a look saved; what Canva
//! Sync has under way stopped, and its divider page; TimelyChurch checked, and let go; a new
//! anonymous id for the reports.
//!
//! The words are read into a change, or refused as the command says it, with nothing changed,
//! nothing asked of a service and nothing read from the computer's keychain ([`found`]); the
//! change is made in one place ([`carry_out`]), for these rows and for their handlers, which
//! still take words no row fits (`notices seen now`). What stands in the way and moves by itself
//! (a job ended, a device gone) is looked at again as the change is made.
//!
//! No plan here says a key, a token, a sign-in, the anonymous id, a service's own id for a thing
//! or its address. Commands that hold a secret, and those whose refusal is known only as they
//! are tried (the keychain's, the browser's), aren't planned.

use serde_json::{Map, Value, json};

use super::moved;
use crate::commands::perform::{Outcome, Refusal};
use crate::control::{Reply, VOXLIVE_LOOK_USAGE, find, setting_value};
use crate::i18n::{t, tf};
use crate::mirror::Mirror;
use crate::{App, canva, timelychurch, voxlive};

/// What one of these commands does, found.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Change {
    NoticesSeen,
    NoticesClear,
    /// The name devices see, as it is kept.
    MirrorName(String),
    MirrorAsk(bool),
    MirrorStop,
    VoxLiveRefresh,
    /// Settings of a screen's look: the screen by VoxLive's id (never said) and its name, the
    /// version its look was read at, and the settings to save.
    VoxLiveLook {
        screen: String,
        name: String,
        version: Option<String>,
        settings: Map<String, Value>,
    },
    CanvaStop,
    /// The divider page, by its number and Canva's id for it (never said).
    CanvaDivider {
        number: u32,
        page: String,
    },
    TimelyChurchCheck,
    /// `yes`: whether `--yes` was typed, without which it is refused.
    TimelyChurchDisconnect {
        yes: bool,
    },
    ReportsResetId,
}

/// The services a plan looks at: the app's, or a test's.
pub(crate) trait Services {
    fn mirror(&self) -> &Mirror;
    fn voxlive(&self) -> &voxlive::Client;
    fn canva(&self) -> &canva::Client;
    fn timelychurch(&self) -> &timelychurch::Connection;
}

impl Services for App {
    fn mirror(&self) -> &Mirror {
        &self.mirror
    }

    fn voxlive(&self) -> &voxlive::Client {
        &self.voxlive
    }

    fn canva(&self) -> &canva::Client {
        &self.canva
    }

    fn timelychurch(&self) -> &timelychurch::Connection {
        &self.timelychurch
    }
}

/// The change these words ask for, or why there is none.
pub(crate) fn found(of: &impl Services, args: &[String]) -> Result<Change, String> {
    let word = |at: usize| args.get(at).map(|word| word.to_lowercase()).unwrap_or_default();
    match (word(0).as_str(), word(1).as_str()) {
        ("notices", "seen") => Ok(Change::NoticesSeen),
        ("notices", "clear") => Ok(Change::NoticesClear),
        ("mirror", "name") => {
            let name = crate::mirror::clean_name(&args.get(2..).unwrap_or_default().join(" "));
            if name.is_empty() { Err("mirror name NAME".to_owned()) } else { Ok(Change::MirrorName(name)) }
        }
        ("mirror", "ask") => match word(2).as_str() {
            "on" => Ok(Change::MirrorAsk(true)),
            "off" => Ok(Change::MirrorAsk(false)),
            _ => Err("mirror ask on|off".to_owned()),
        },
        ("mirror", "stop") => match of.mirror().connected() {
            Some(_) => Ok(Change::MirrorStop),
            None => Err("Nobody is showing a screen.".to_owned()),
        },
        ("voxlive", "refresh") => {
            if of.voxlive().has_key() {
                Ok(Change::VoxLiveRefresh)
            } else {
                Err(crate::control::voxlive_not_connected(of.voxlive()))
            }
        }
        ("voxlive", "look") => look(of.voxlive(), args.get(2..).unwrap_or_default()),
        ("canva", "stop") => {
            if of.canva().phase.busy() {
                Ok(Change::CanvaStop)
            } else {
                Err("Nothing of Canva Sync's is under way to stop.".to_owned())
            }
        }
        ("canva", "divider") => {
            let number: u32 = args.get(2).and_then(|n| n.parse().ok()).ok_or("canva divider N (a page number)")?;
            let page = of.canva().pages.iter().find(|page| page.number == number).and_then(|page| page.id.clone());
            page.map(|page| Change::CanvaDivider { number, page })
                .ok_or_else(|| format!("There is no page {number} read: sp canva pages lists them."))
        }
        ("timelychurch", "check") => of.timelychurch().may_check().map(|()| Change::TimelyChurchCheck),
        ("timelychurch", "disconnect") => {
            Ok(Change::TimelyChurchDisconnect { yes: args.iter().any(|word| word == "--yes") })
        }
        ("reports", "reset-id") => Ok(Change::ReportsResetId),
        (command, _) => Err(format!("{command} doesn't take those words.")),
    }
}

/// The settings `voxlive look N|NAME setting=value…` would save, or why it can't.
fn look(voxlive: &voxlive::Client, words: &[String]) -> Result<Change, String> {
    let split = words.iter().position(|word| word.contains('=')).unwrap_or(words.len());
    let (name, typed) = words.split_at(split);
    if name.is_empty() || typed.is_empty() {
        return Err(VOXLIVE_LOOK_USAGE.to_owned());
    }
    let names: Vec<String> = voxlive.screens.iter().map(voxlive::Screen::label).collect();
    let screen = &voxlive.screens[find("VoxLive screen", &names, &name.join(" "))?];
    let mut settings = Map::new();
    for setting in typed {
        let (key, typed) = setting.split_once('=').ok_or(VOXLIVE_LOOK_USAGE)?;
        let Some((_, field)) = voxlive.schema.iter().find(|(name, _)| name == key) else {
            let known: Vec<&str> = voxlive.schema.iter().map(|(name, _)| name.as_str()).collect();
            return Err(format!("VoxLive has no setting {key}: {}.", known.join(", ")));
        };
        settings.insert(key.to_owned(), setting_value(field, key, typed)?);
    }
    voxlive.may_save_look(&screen.id)?;
    Ok(Change::VoxLiveLook {
        screen: screen.id.clone(),
        name: screen.label(),
        version: (!screen.version.is_empty()).then(|| screen.version.clone()),
        settings,
    })
}

/// Makes the change, and says what it did.
pub(crate) fn carry_out(app: &mut App, change: Change) -> Result<Reply, String> {
    match change {
        Change::NoticesSeen => {
            // A remote page leaves the notices about security unseen: the operator sees them.
            let page = app.outside_call();
            app.with_state(|state| if page { state.notices.mark_seen_for_page() } else { state.notices.mark_seen() });
            Ok(Reply::done("Every notice is marked seen."))
        }
        Change::NoticesClear => {
            let page = app.outside_call();
            app.with_state(|state| if page { state.notices.clear_all_for_page() } else { state.notices.clear_all() });
            Ok(Reply::done("Cleared the notices (questions stay until they are answered)."))
        }
        Change::MirrorName(name) => {
            app.mirror_name(&name);
            Ok(app.mirror.said(format!("Devices now see \"{}\".", app.mirror.name())))
        }
        Change::MirrorAsk(ask) => {
            app.mirror_ask(ask);
            Ok(app.mirror.said(if ask { "Asks each time." } else { "Lets devices in without asking." }))
        }
        Change::MirrorStop => {
            let Some(name) = app.mirror.connected().map(str::to_owned) else {
                return Err("Nobody is showing a screen.".to_owned());
            };
            app.mirror.end_screen();
            Ok(app.mirror.said(format!("Stopping {name}.")))
        }
        Change::VoxLiveRefresh => {
            app.voxlive.refresh();
            Ok(Reply::done("Finding the VoxLive screens again."))
        }
        Change::VoxLiveLook { screen, name, version, settings } => {
            app.voxlive.save_look(&screen, version, settings)?;
            Ok(Reply::done(format!("Saving the look of {name} to VoxLive; sp voxlive says how it went.")))
        }
        Change::CanvaStop => app.canva_stop(),
        Change::CanvaDivider { number, page } => {
            app.with_state(|state| state.canva.request = Some(crate::canva::Request::Divider(page)));
            app.tick_canva();
            Ok(Reply::done(format!(
                "Page {number} is the divider: pages 1 to {} go in the video.",
                number.saturating_sub(1)
            )))
        }
        Change::TimelyChurchCheck => {
            app.timelychurch.check_now()?;
            Ok(Reply::done("Checking TimelyChurch for changes."))
        }
        Change::TimelyChurchDisconnect { yes: false } => Err(
            "This forgets the TimelyChurch connection on this computer (the songs and playlists made stay). Add --yes to do it."
                .to_owned(),
        ),
        Change::TimelyChurchDisconnect { yes: true } => {
            app.timelychurch.disconnect();
            crate::applog::event("timelychurch", "the token was forgotten on this computer");
            Ok(Reply::done("Forgot the TimelyChurch connection on this computer. The songs and playlists it made stay."))
        }
        Change::ReportsResetId => Ok(crate::reports::new_id_asked()),
    }
}

/// The change a handler was given the words of, found and made at once.
pub(crate) fn now(app: &mut App, args: &[String]) -> Result<Reply, String> {
    let change = found(app, args)?;
    carry_out(app, change)
}

/// The plan of one of these rows: the change, and what it sets as it is now (null for one that
/// sets nothing kept).
#[derive(Clone, Debug)]
pub struct Planned {
    change: Change,
    was: Value,
}

/// What a change sets, as it is now, as the command that reads it says it.
fn kept(of: &impl Services, change: &Change) -> Value {
    match change {
        Change::MirrorName(_) => json!(of.mirror().kept_name()),
        Change::MirrorAsk(_) => json!(of.mirror().asks()),
        Change::CanvaDivider { .. } => json!(of.canva().settings.divider_number),
        _ => Value::Null,
    }
}

pub(super) fn plan_on(of: &impl Services, args: &[String]) -> Result<Planned, String> {
    let change = found(of, args)?;
    Ok(Planned { was: kept(of, &change), change })
}

/// Whether what a plan was found against is as it was: what it sets, and the page or screen it
/// names.
fn still(of: &impl Services, planned: &Planned) -> bool {
    let there = match &planned.change {
        Change::CanvaDivider { number, page } => {
            of.canva().pages.iter().any(|now| now.number == *number && now.id.as_ref() == Some(page))
        }
        Change::VoxLiveLook { screen, version, .. } => {
            let version = version.as_deref().unwrap_or_default();
            of.voxlive().screens.iter().any(|now| now.id == *screen && now.version == version)
        }
        _ => true,
    };
    there && kept(of, &planned.change) == planned.was
}

/// The plan carried out: refused, with nothing changed, when what it sets has changed since, or
/// the page or screen it names isn't the same one now.
pub(super) fn apply_on(app: &mut App, planned: Planned, command: &str) -> Outcome {
    if !still(app, &planned) {
        let what = match command {
            "mirror" => "AirPlay",
            "canva" => "Canva Sync",
            "voxlive" => "VoxLive",
            other => other,
        };
        return Err(moved(command, what));
    }
    carry_out(app, planned.change).map_err(|text| Refusal::of(text, command))
}

impl Planned {
    pub(super) fn words(&self) -> String {
        match &self.change {
            Change::NoticesSeen => t("control.plan.notices.seen", "Mark the notices seen."),
            Change::NoticesClear => {
                t("control.plan.notices.clear", "Clear the notices; a question stays until it is answered.")
            }
            Change::MirrorName(name) => {
                return tf(
                    "control.plan.mirror.name",
                    "Let devices see this computer as {name} for AirPlay.",
                    &[("name", name)],
                );
            }
            Change::MirrorAsk(true) => t("control.plan.mirror.ask", "Ask before each device is let in by AirPlay."),
            Change::MirrorAsk(false) => t("control.plan.mirror.ask_off", "Let devices in by AirPlay without asking."),
            Change::MirrorStop => t("control.plan.mirror.stop", "End the screen shown by AirPlay now."),
            Change::VoxLiveRefresh => t("control.plan.voxlive.refresh", "Find the VoxLive screens again."),
            Change::VoxLiveLook { name, settings, .. } => {
                let settings: Vec<String> = settings.iter().map(|(key, value)| format!("{key} = {value}")).collect();
                return tf(
                    "control.plan.voxlive.look",
                    "Save the look of {screen} to VoxLive: {settings}.",
                    &[("screen", name), ("settings", &settings.join(", "))],
                );
            }
            Change::CanvaStop => t(
                "control.plan.canva.stop",
                "Stop what Canva Sync has under way; the video in the media bin stays as it was.",
            ),
            Change::CanvaDivider { number, .. } => {
                return tf(
                    "control.plan.canva.divider",
                    "Make page {number} the divider for Canva Sync: the pages above it go in the video.",
                    &[("number", &number.to_string())],
                );
            }
            Change::TimelyChurchCheck => t("control.plan.timelychurch.check", "Check TimelyChurch for changes now."),
            Change::TimelyChurchDisconnect { .. } => t(
                "control.plan.timelychurch.disconnect",
                "Forget the TimelyChurch connection on this computer; the songs and playlists it made stay.",
            ),
            Change::ReportsResetId => t(
                "control.plan.reports.reset_id",
                "Make the anonymous id a new random number, and delete what waits under the old one.",
            ),
        }
        .to_owned()
    }

    /// What is set (`set`), and what it is `now`; empty for a command that sets nothing.
    pub(super) fn data(&self) -> Value {
        let set = match &self.change {
            Change::MirrorName(name) => json!({"name": name}),
            Change::MirrorAsk(ask) => json!({"ask": ask}),
            Change::VoxLiveLook { name, settings, .. } => return json!({"screen": name, "set": settings}),
            Change::CanvaDivider { number, .. } => json!({"divider_page": number}),
            Change::TimelyChurchDisconnect { yes } => return json!({"yes": yes}),
            _ => return json!({}),
        };
        json!({"set": set, "now": self.was})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Bench {
        mirror: Mirror,
        voxlive: voxlive::Client,
        canva: canva::Client,
        timelychurch: timelychurch::Connection,
    }

    impl Services for Bench {
        fn mirror(&self) -> &Mirror {
            &self.mirror
        }

        fn voxlive(&self) -> &voxlive::Client {
            &self.voxlive
        }

        fn canva(&self) -> &canva::Client {
            &self.canva
        }

        fn timelychurch(&self) -> &timelychurch::Connection {
            &self.timelychurch
        }
    }

    const KEY: &str = "vxl_live_KEY-SENTINEL";

    /// Services nobody has connected; `key`: VoxLive's.
    fn bench(name: &str, key: Option<&str>) -> Bench {
        let folder = std::env::temp_dir().join(format!("sp-services-{name}-{}", std::process::id()));
        Bench {
            mirror: Mirror::for_test(),
            voxlive: voxlive::Client::for_test(key),
            canva: canva::tests::reading_for_keychain_test(&folder, || true),
            timelychurch: timelychurch::Connection::new("http://127.0.0.1:9".to_owned(), None),
        }
    }

    fn words(typed: &str) -> Vec<String> {
        typed.split(' ').map(str::to_owned).collect()
    }

    #[test]
    fn with_nothing_connected_each_is_refused_as_its_command_says() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let bench = bench("refused", None);
            for (typed, why) in [
                ("mirror name", "mirror name NAME"),
                ("mirror ask maybe", "mirror ask on|off"),
                ("mirror stop", "Nobody is showing a screen."),
                ("voxlive look Hall", "voxlive look N|NAME [setting=value …]   (sp voxlive look N lists the settings)"),
                ("canva stop", "Nothing of Canva Sync's is under way to stop."),
                ("canva divider", "canva divider N (a page number)"),
                ("canva divider 3", "There is no page 3 read: sp canva pages lists them."),
                ("timelychurch check", "TimelyChurch isn't connected."),
            ] {
                assert_eq!(plan_on(&bench, &words(typed)).expect_err(typed), why, "{typed}");
            }
            assert!(plan_on(&bench, &words("voxlive refresh")).is_err());
            assert!(plan_on(&bench, &words("voxlive look Hall size=2")).is_err());
        });
    }

    /// A plan says what would be set and what it is now, never a key or a service's own id, and
    /// no longer holds once what it was found against has moved.
    #[test]
    fn a_plan_says_no_secret_and_is_stale_once_what_it_names_moves() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let mut bench = bench("plans", Some(KEY));
            let screen = json!({"id": "screen-ID-SENTINEL", "name": "Hall", "language": "es", "version": "v1"});
            bench.voxlive.screens = vec![serde_json::from_value(screen).expect("a screen")];
            bench.voxlive.schema = vec![("size".to_owned(), json!({"type": "number", "min": 1, "max": 9}))];
            bench.canva.pages =
                vec![canva::PageView { number: 2, id: Some("page-ID-SENTINEL".to_owned()), picture: None }];
            let mut plans = Vec::new();
            for (typed, said) in [
                ("notices seen", "Mark the notices seen."),
                ("notices clear", "Clear the notices; a question stays until it is answered."),
                ("mirror name Front Mac", "Let devices see this computer as Front Mac for AirPlay."),
                ("mirror ask off", "Let devices in by AirPlay without asking."),
                ("voxlive refresh", "Find the VoxLive screens again."),
                ("voxlive look Hall size=4", "Save the look of Hall \u{b7} ES to VoxLive: size = 4."),
                ("canva divider 2", "Make page 2 the divider for Canva Sync: the pages above it go in the video."),
                (
                    "timelychurch disconnect --yes",
                    "Forget the TimelyChurch connection on this computer; the songs and playlists it made stay.",
                ),
                (
                    "reports reset-id",
                    "Make the anonymous id a new random number, and delete what waits under the old one.",
                ),
            ] {
                let plan = plan_on(&bench, &words(typed)).expect(typed);
                assert_eq!(plan.words(), said, "{typed}");
                let whole = format!("{} {}", plan.words(), plan.data());
                assert!(!whole.contains("SENTINEL"), "{typed}: {whole}");
                assert!(!format!("{plan:?}").contains(KEY), "{typed}");
                assert!(still(&bench, &plan), "{typed}");
                plans.push((typed, plan));
            }
            bench.mirror = Mirror::for_test_with("Another", !bench.mirror.asks());
            bench.voxlive.screens[0].version = "v2".to_owned();
            bench.canva.pages[0].id = Some("another".to_owned());
            for (typed, plan) in &plans {
                let moved = ["mirror name Front Mac", "mirror ask off", "voxlive look Hall size=4", "canva divider 2"];
                assert_eq!(still(&bench, plan), !moved.contains(typed), "{typed}");
            }
        });
    }
}
