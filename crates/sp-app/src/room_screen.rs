//! SoftPresenter Room's waiting screen: what a room's TV shows while nothing is on it, in a copy
//! that runs its screens only (`screens_only`). The picture itself is `sp_render::Waiting`, a
//! scene the screens' own painter draws; this says which of its screens is shown and in what
//! words, and keeps the screens' thread told.
//!
//! - **Only a screens-only copy** is ever sent one ([`wanted`]): on a desk's computer an empty
//!   screen stays black, whatever Remote Control does. The screens' thread shows it only on an
//!   audience screen, and only while nothing is on the screens (`output::ScreenLayers`).
//! - **Ready**: Remote Control listens on the network and a room code is drawn (`sp remote room
//!   open`): the address a phone opens to join, as a QR code. The address is https with the
//!   certificate made on this computer, which a phone's browser warns about, so the line about
//!   that is shown with it ([`browser_warns`], the one place that says so).
//! - **Phone control is off**: Remote Control is off, listens on this computer only, or no
//!   room code is drawn.
//! - **No network**: Remote Control is on, but the computer has no address a phone could reach.
//! - **Attaching** to a main computer isn't built yet: its screen is drawn only for a testing
//!   aid's six figures.
//!
//! A room code works once and the next one is drawn as a phone joins, so the screen is looked
//! at again whenever the loop turns (a page connecting wakes it) and every couple of seconds
//! besides: nothing else says that the network gave the computer an address, or another one.

use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use sp_render::{WAITING_MODULES, Waiting, WaitingCode, WaitingState, WaitingWords};

use crate::i18n::t;
use crate::remote::RoomDoor;

/// The most letters a room's name has (`sp settings set room_name=…`).
pub(crate) const NAME_MOST: usize = 40;

/// How often a screens-only copy looks at what its waiting screen should say.
const LOOK_AGAIN: Duration = Duration::from_secs(1);

/// Whether a phone's browser warns about the page at the address to join: it does for https,
/// which Remote Control serves with a certificate made on this computer that no phone knows.
/// The Ready screen then has the line that says to go on. When phones come to trust the
/// address, this is the place that says so.
fn browser_warns(address: &str) -> bool {
    address.starts_with("https://")
}

/// A room's name as it is kept: without control characters or space around it. `Err` for one of
/// more than [`NAME_MOST`] letters.
pub(crate) fn name_typed(typed: &str) -> Result<String, String> {
    let name: String = typed.chars().filter(|c| !c.is_control()).collect();
    let name = name.trim().to_owned();
    if name.chars().count() > NAME_MOST {
        return Err(format!("A room's name is at most {NAME_MOST} letters."));
    }
    Ok(name)
}

/// The name the waiting screen shows: the one set, or until one is, the computer's own.
pub(crate) fn name_shown(set: &str) -> String {
    static COMPUTER: OnceLock<Option<String>> = OnceLock::new();
    let set = set.trim();
    if !set.is_empty() {
        return set.chars().take(NAME_MOST).collect();
    }
    COMPUTER
        .get_or_init(crate::mirror::computer_name)
        .as_deref()
        .map_or_else(|| "SoftPresenter Room".to_owned(), |name| name.chars().take(NAME_MOST).collect())
}

/// The QR code of an address: its bytes at error-correction level M, in the smallest version
/// that holds them. `None` for an address too long for any code.
pub(crate) fn code_of(address: &str) -> Option<WaitingCode> {
    use qrcodegen::{QrCode, QrCodeEcc, QrSegment, Version};
    let segments = QrSegment::make_segments(address);
    let code =
        QrCode::encode_segments_advanced(&segments, QrCodeEcc::Medium, Version::MIN, Version::MAX, None, false).ok()?;
    let modules = usize::try_from(code.size()).ok()?;
    let dark = (0..code.size()).flat_map(|y| (0..code.size()).map(move |x| (x, y))).map(|(x, y)| code.get_module(x, y));
    WaitingCode::new(modules, dark.collect())
}

/// Six figures as the attaching screen shows them: three and three ("482 917"). `None` for
/// anything else.
fn figures_shown(typed: &str) -> Option<String> {
    let typed = typed.trim();
    (typed.len() == 6 && typed.bytes().all(|b| b.is_ascii_digit())).then(|| format!("{} {}", &typed[..3], &typed[3..]))
}

/// What the waiting screen is to be.
#[derive(Debug, PartialEq)]
pub(crate) enum Wanted {
    /// No waiting screen: this copy isn't screens-only, and its empty screens are black.
    Nothing,
    /// As it is: a phone is joining this moment, and the next code isn't drawn yet.
    Keep,
    Show(WaitingWords),
}

/// What the waiting screen is to be, in the language the app speaks now: in a copy that runs
/// its screens only (`screens_only`), from where Remote Control stands (`door`), the six
/// figures of an attaching (`attach`), the room's name and the modules of the code last shown.
pub(crate) fn wanted(
    screens_only: bool,
    door: &RoomDoor,
    attach: Option<&str>,
    name: &str,
    last_modules: usize,
) -> Wanted {
    if !screens_only {
        return Wanted::Nothing;
    }
    let notice =
        |headline: &str, line: &str| WaitingState::Notice { headline: headline.to_owned(), line: line.to_owned() };
    let off =
        || notice(t("room.tv.off", "Phone control is off"), t("room.tv.off_line", "Ask the admin to turn it on."));
    let state = match (attach.and_then(figures_shown), door) {
        (Some(figures), _) => WaitingState::Attaching {
            line: t("room.tv.attach", "To connect this room, type this code at the main computer.").to_owned(),
            caption: t("room.tv.code", "Code").to_owned(),
            figures,
            expiry: t("room.tv.expiry", "The code works for 2 minutes.").to_owned(),
        },
        (None, RoomDoor::Off | RoomDoor::HereOnly | RoomDoor::Closed) => off(),
        (None, RoomDoor::NoAddress) => notice(
            t("room.tv.no_network", "No network"),
            t("room.tv.no_network_line", "Check the network connection on the box behind this screen."),
        ),
        (None, RoomDoor::InUse) => return Wanted::Keep,
        (None, RoomDoor::Open(address)) => match code_of(address) {
            Some(code) => WaitingState::Ready {
                code,
                what_to_do: t("room.tv.scan", "Scan to run this screen").to_owned(),
                wifi: t("room.tv.wifi", "Your phone must be on the church Wi-Fi.").to_owned(),
                warning: browser_warns(address).then(|| {
                    t(
                        "room.tv.warning",
                        "If your phone says the page is not private, choose to continue. That is expected here.",
                    )
                    .to_owned()
                }),
            },
            // An address no code holds can't be scanned: as with no code drawn.
            None => off(),
        },
    };
    Wanted::Show(WaitingWords { name: name.to_owned(), state, last_modules })
}

/// What the app keeps of its waiting screen: the words the screens' thread was last sent, and
/// how many modules across the code last shown was.
#[derive(Default)]
pub(crate) struct Kept {
    sent: Option<WaitingWords>,
    last_modules: Option<usize>,
    /// When the state was last looked at: it isn't again before [`LOOK_AGAIN`] has passed,
    /// however often the app's loop turns (every frame, while a video plays).
    looked: Option<Instant>,
}

impl crate::App {
    /// Keeps a screens-only copy's waiting screen as [`wanted`] says, telling the screens'
    /// thread when it changes (a new room code, another language or name, Remote Control
    /// switched, the network come or gone), and says when to look again. Nothing, ever, in a
    /// copy with a window of its own.
    pub(crate) fn sync_room_screen(&mut self) -> Option<Instant> {
        if !crate::screens_only::on() {
            return None;
        }
        let now = Instant::now();
        if let Some(due) = self.room_screen.looked.map(|looked| looked + LOOK_AGAIN)
            && now < due
        {
            return Some(due);
        }
        self.room_screen.looked = Some(now);
        let again = Some(now + LOOK_AGAIN);
        let Some(running) = self.running.as_ref() else { return again };
        let Some(output) = running.output.as_ref() else { return again };
        // Testing aid: SOFTPRESENTER_ROOM_ATTACH=<six figures> has a screens-only test copy's
        // waiting screen show them as the code to type at a main computer, which nothing else
        // shows until attaching is built.
        let attach = crate::testing_aids::var("SOFTPRESENTER_ROOM_ATTACH");
        let name = name_shown(&running.home_state.room_name);
        let last_modules = self.room_screen.last_modules.unwrap_or(WAITING_MODULES);
        let door = self.remote.room_door();
        let Wanted::Show(words) = wanted(true, &door, attach.as_deref(), &name, last_modules) else { return again };
        if self.room_screen.sent.as_ref() != Some(&words) {
            if let WaitingState::Ready { code, .. } = &words.state {
                self.room_screen.last_modules = Some(code.modules());
            }
            crate::applog::event("room", &format!("The waiting screen: {}.", state_said(&words.state)));
            if output.send(crate::output::OutputMsg::Waiting(Some(Arc::new(Waiting::new(words.clone()))))) {
                self.room_screen.sent = Some(words);
            }
        }
        again
    }
}

/// A waiting screen's state for the log: never the address, which holds the room's code.
fn state_said(state: &WaitingState) -> &'static str {
    match state {
        WaitingState::Ready { warning: Some(_), .. } => {
            "ready, a code to scan (with the line about the browser's warning)"
        }
        WaitingState::Ready { .. } => "ready, a code to scan",
        WaitingState::Attaching { .. } => "attaching (a testing aid's figures)",
        WaitingState::Notice { .. } => "no phone can join (phone control is off, or there is no network)",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Language, with_language};

    fn open(address: &str) -> RoomDoor {
        RoomDoor::Open(address.to_owned())
    }

    fn shown(door: &RoomDoor, attach: Option<&str>) -> WaitingWords {
        match with_language(Language::English, || wanted(true, door, attach, "Fellowship Hall", WAITING_MODULES)) {
            Wanted::Show(words) => words,
            other => panic!("a screen, not {other:?}"),
        }
    }

    /// The live-safety rule: an empty screen of a copy with a window of its own is black,
    /// whatever Remote Control does. Only a screens-only copy has a waiting screen.
    #[test]
    fn only_a_screens_only_copy_has_a_waiting_screen() {
        let address = "https://192.168.1.20:4316/join/AAAAAAAAAAAAAAAAAAAAAA";
        for door in
            [RoomDoor::Off, RoomDoor::HereOnly, RoomDoor::NoAddress, RoomDoor::Closed, RoomDoor::InUse, open(address)]
        {
            assert_eq!(wanted(false, &door, None, "Hall", WAITING_MODULES), Wanted::Nothing, "{door:?}");
            assert_eq!(wanted(false, &door, Some("482917"), "Hall", WAITING_MODULES), Wanted::Nothing, "{door:?}");
            assert_ne!(wanted(true, &door, Some("482917"), "Hall", WAITING_MODULES), Wanted::Nothing, "{door:?}");
        }
    }

    #[test]
    fn each_state_of_remote_control_has_its_screen() {
        let notice = |door: &RoomDoor| match shown(door, None).state {
            WaitingState::Notice { headline, line } => (headline, line),
            other => panic!("a notice, not {other:?}"),
        };
        let off = ("Phone control is off".to_owned(), "Ask the admin to turn it on.".to_owned());
        assert_eq!(notice(&RoomDoor::Off), off);
        assert_eq!(notice(&RoomDoor::HereOnly), off);
        assert_eq!(notice(&RoomDoor::Closed), off, "no room code is drawn");
        let (headline, line) = notice(&RoomDoor::NoAddress);
        assert_eq!(headline, "No network");
        assert_eq!(line, "Check the network connection on the box behind this screen.");
        // A phone joining this moment: the screen stays as it is until the next code is drawn.
        assert_eq!(wanted(true, &RoomDoor::InUse, None, "Hall", WAITING_MODULES), Wanted::Keep);
        // Ready: the code, what to do, and with https the line about the browser's warning.
        let ready = shown(&open("https://192.168.1.20:4316/join/AAAAAAAAAAAAAAAAAAAAAA"), None);
        assert_eq!(ready.name, "Fellowship Hall");
        let WaitingState::Ready { code, what_to_do, wifi, warning } = ready.state else { panic!("ready") };
        assert_eq!(code.modules(), 33, "an address with a room code is a version 4 code at level M");
        assert_eq!(what_to_do, "Scan to run this screen");
        assert_eq!(wifi, "Your phone must be on the church Wi-Fi.");
        assert!(warning.is_some_and(|line| line.starts_with("If your phone says the page is not private")));
        let plain = shown(&open("http://192.168.1.20:4316/join/AAAAAAAAAAAAAAAAAAAAAA"), None);
        assert!(matches!(plain.state, WaitingState::Ready { warning: None, .. }), "nothing to warn of");
        // Attaching, by the testing aid's six figures only.
        let attaching = shown(&RoomDoor::Off, Some("482917"));
        let WaitingState::Attaching { figures, caption, .. } = attaching.state else { panic!("attaching") };
        assert_eq!((figures.as_str(), caption.as_str()), ("482 917", "Code"));
        for not_figures in ["48291", "4829170", "48291a", ""] {
            assert!(matches!(shown(&RoomDoor::Off, Some(not_figures)).state, WaitingState::Notice { .. }));
        }
    }

    #[test]
    fn a_new_room_code_changes_the_code_drawn() {
        let first = shown(&open("https://192.168.1.20:4316/join/AAAAAAAAAAAAAAAAAAAAAA"), None);
        let again = shown(&open("https://192.168.1.20:4316/join/AAAAAAAAAAAAAAAAAAAAAA"), None);
        let second = shown(&open("https://192.168.1.20:4316/join/BBBBBBBBBBBBBBBBBBBBBB"), None);
        assert_eq!(first, again, "the same address: nothing to send");
        assert_ne!(first, second, "a new code: the screens are told");
        let (WaitingState::Ready { code: one, .. }, WaitingState::Ready { code: other, .. }) =
            (&first.state, &second.state)
        else {
            panic!("ready")
        };
        assert_eq!(one.modules(), other.modules());
        assert_ne!(one, other);
        // And the picture drawn differs.
        let drawn = |words: &WaitingWords| {
            let scene = Waiting::new(words.clone()).scene(960, 540);
            sp_render::ProcessorPainter::new().paint(&scene, 960, 540, false, &[]).expect("painted").to_vec()
        };
        assert_eq!(drawn(&first), drawn(&again));
        assert_ne!(drawn(&first), drawn(&second));
    }

    #[test]
    fn the_code_is_the_address_at_level_m_in_the_smallest_version() {
        // 41 letters: the most a version 3 code holds at level M is 42 bytes.
        let short = "https://192.168.1.20:4316/join/abcdefghij";
        assert_eq!((short.len(), code_of(short).expect("a code").modules()), (41, 29));
        // The three corner marks are there: dark corners, a light ring inside each.
        let code = code_of(short).expect("a code");
        for (x, y) in [(0, 0), (28, 0), (0, 28)] {
            assert!(code.dark(x, y));
        }
        assert!(!code.dark(1, 1) && code.dark(2, 2) && !code.dark(7, 7));
        // A room's address by IPv4 is at most 56 letters: version 4.
        let long = "https://192.168.100.200:14316/join/AAAAAAAAAAAAAAAAAAAAAA";
        assert_eq!(code_of(long).expect("a code").modules(), 33);
        assert!(code_of(&"a".repeat(5000)).is_none());
    }

    #[test]
    fn the_words_are_in_the_apps_language() {
        let door = open("https://192.168.1.20:4316/join/AAAAAAAAAAAAAAAAAAAAAA");
        for (language, scan) in [
            (Language::Spanish, "Escanea para manejar esta pantalla"),
            (Language::Russian, "Наведите камеру, чтобы управлять экраном"),
            (Language::Ukrainian, "Наведіть камеру, щоб керувати екраном"),
            (Language::German, "Scannen, um diesen Bildschirm zu steuern"),
        ] {
            let Wanted::Show(words) = with_language(language, || wanted(true, &door, None, "Hall", WAITING_MODULES))
            else {
                panic!("a screen")
            };
            assert!(
                matches!(&words.state, WaitingState::Ready { what_to_do, .. } if what_to_do == scan),
                "{language:?}"
            );
        }
    }

    #[test]
    fn a_rooms_name_is_at_most_forty_letters_and_the_computers_until_it_is_set() {
        assert_eq!(name_typed("  Fellowship Hall \n").as_deref(), Ok("Fellowship Hall"));
        assert_eq!(name_typed("").as_deref(), Ok(""));
        let forty = "Fellowship Hall, Lower Level (South End)";
        assert_eq!((forty.chars().count(), name_typed(forty).as_deref()), (40, Ok(forty)));
        assert!(name_typed(&format!("{forty}!")).is_err());
        assert_eq!(name_typed("Зал молодёжного служения, нижний этаж").map(|name| name.chars().count()), Ok(37));
        assert_eq!(name_shown(" Fellowship Hall "), "Fellowship Hall");
        assert!(!name_shown("").is_empty(), "the computer's name, or the product's");
    }

    /// Paints every screen for the design's check, where `ROOM_TV_PICTURES` names a folder:
    /// each state in English, Russian and German, with a short and a 40-letter name, at
    /// 1920×1080, 3840×2160 and 1024×768, the English ones at 1080×1920 too, all on the
    /// processor's painter. `ready-1920x1080.png` and `attaching-1920x1080.png` are the two the
    /// design has pictures of: the plain Ready screen with a version 3 code, as its mock has.
    #[test]
    #[ignore = "writes pictures: run with ROOM_TV_PICTURES=<folder>"]
    fn pictures_of_every_screen() {
        let Some(folder) = std::env::var_os("ROOM_TV_PICTURES").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&folder).expect("the folder");
        let mut painter = sp_render::ProcessorPainter::new();
        let mut save = |file: String, words: &WaitingWords, (w, h): (u32, u32)| {
            let scene = Waiting::new(words.clone()).scene(w, h);
            let pixels = painter.paint(&scene, w, h, false, &[]).expect("painted").to_vec();
            let out = std::io::BufWriter::new(std::fs::File::create(folder.join(&file)).expect("a file"));
            let mut png = png::Encoder::new(out, w, h);
            png.set_color(png::ColorType::Rgba);
            png.set_depth(png::BitDepth::Eight);
            png.write_header().and_then(|mut writer| writer.write_image_data(&pixels)).expect("written");
            let laid = sp_render::waiting_laid(words, w, h);
            let sizes: Vec<String> =
                laid.texts.iter().map(|text| format!("{:?} {:.3} x{}", text.part, text.size, text.lines)).collect();
            println!(
                "{file}: {}{}",
                sizes.join(", "),
                if laid.texts.iter().all(|text| text.fits) { "" } else { " CUT" }
            );
        };
        let names = [
            (Language::English, "en", ["Fellowship Hall", "Fellowship Hall, Lower Level (South End)"]),
            (Language::Russian, "ru", ["Малый зал", "Зал молодёжного служения, нижний этаж"]),
            (Language::German, "de", ["Jugendraum", "Gemeinschaftsraum im Untergeschoss (Süd)"]),
        ];
        let (https, http) = (
            open("https://192.168.11.50:4316/join/Zk3vQ0c1yT-8dPq_LwXa9g"),
            open("http://192.168.11.50:4316/join/Zk3vQ0c1yT-8dPq_LwXa9g"),
        );
        let states: [(&str, &RoomDoor, Option<&str>); 5] = [
            ("ready-warning", &https, None),
            ("ready", &http, None),
            ("off", &RoomDoor::Closed, None),
            ("no-network", &RoomDoor::NoAddress, None),
            ("attaching", &RoomDoor::Off, Some("482917")),
        ];
        for (language, code, [short, long]) in names {
            for (length, name) in [("short", short), ("long", long)] {
                for (state, door, attach) in states {
                    let Wanted::Show(words) = with_language(language, || wanted(true, door, attach, name, 33)) else {
                        panic!("a screen")
                    };
                    let mut sizes = vec![(1920, 1080), (3840, 2160), (1024, 768)];
                    if language == Language::English {
                        sizes.push((1080, 1920));
                    }
                    for (w, h) in sizes {
                        save(format!("{state}-{code}-{length}-{w}x{h}.png"), &words, (w, h));
                    }
                }
            }
        }
        // The design's own two pictures: a version 3 code (a 41-letter address) and no warning.
        let like_the_mock = open("http://192.168.1.20:4316/join/abcdefghijk");
        let words = shown(&like_the_mock, None);
        assert!(matches!(&words.state, WaitingState::Ready { code, .. } if code.modules() == 29));
        save("ready-1920x1080.png".to_owned(), &words, (1920, 1080));
        save("attaching-1920x1080.png".to_owned(), &shown(&RoomDoor::Off, Some("482917")), (1920, 1080));
    }
}
