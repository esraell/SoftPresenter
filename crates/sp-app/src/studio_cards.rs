//! What Settings › Integrations shows of a studio's gear: the video switcher (`atem`), the sound
//! desk (`mixer`) and the Stream Decks plugged into this computer (`streamdeck`), each as a card
//! in the list and a page of its own (drawn in `integrations::studio_pages`).
//!
//! - **Plain data.** The pages draw from [`View`], filled here from the connections each time
//!   the app's loop comes round while Settings › Integrations is shown, and never otherwise. A
//!   page is drawn again when what it shows changed.
//! - **One way in.** A page changes nothing itself: it asks, in the words of the command that
//!   does it (`atem allow cut`, `mixer follow 1 unmute 1`, `deck off SERIAL`), and the app runs
//!   them through the handler `sp` and the remote pages use ([`crate::App::tick_studio_cards`]).
//!   What a command refused is said on its page.
//! - **The switcher is only read** by its page, but for the connection itself and the switches
//!   of what SoftPresenter may do. Its stream's key and address are never read, shown or logged.

use std::collections::BTreeMap;

use crate::i18n::{t, tf};
use crate::streamdeck::Looking;
use crate::{atem, mixer};

/// One of the three pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Atem,
    Mixer,
    Deck,
}

/// A command a page asked for, in `sp`'s words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub page: Page,
    pub words: Vec<String>,
}

/// The three cards and their pages, as the window shows them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    /// The page open, if one is.
    pub open: Option<Page>,
    pub atem: AtemView,
    pub mixer: MixerView,
    pub deck: DeckView,
    /// What is being typed or dragged, until it is sent.
    pub typed: Typed,
    /// What the pages asked for since the app last looked.
    pub asks: Vec<Ask>,
    /// What the last command a page asked for said, when it was refused.
    pub refused: Option<(Page, String)>,
    /// Testing aid: a made-up state for a capture (`SOFTPRESENTER_CAPTURE_PREFERENCES`), which
    /// the connections never replace, and whose pages' asks go nowhere.
    pub staged: bool,
}

impl View {
    /// Asks for a command.
    pub fn ask(&mut self, page: Page, words: &[&str]) {
        self.asks.push(Ask { page, words: words.iter().map(|word| (*word).to_owned()).collect() });
    }

    /// What the last command asked for on `page` said, if it was refused.
    pub fn refused_on(&self, page: Page) -> Option<&str> {
        self.refused.as_ref().filter(|(on, _)| *on == page).map(|(_, why)| why.as_str())
    }
}

/// What is typed into the pages' fields, and dragged, before it is sent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Typed {
    /// The switcher's address; the one kept, until something is typed.
    pub atem_address: Option<String>,
    pub mixer_address: Option<String>,
    /// For each camera, the channels it opens and the ones it closes, while they are typed.
    pub follow: BTreeMap<u16, (String, String)>,
    /// The level ceiling, while it is typed.
    pub ceiling: Option<String>,
    /// The decks' brightness, while it is dragged.
    pub brightness: Option<u8>,
    /// Which page of keys the deck's picture shows, from 0.
    pub deck_page: usize,
}

/// How the switcher's connection stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AtemStatus {
    /// No address was ever given.
    #[default]
    NoAddress,
    /// Switched off: the address is kept, and nothing is connected.
    Off,
    Connecting,
    Reading,
    Connected,
    /// The switcher has no room for another program.
    Full,
}

/// One line of the keyer check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckOf {
    Keyer,
    Fill,
    Key,
    Premultiplied,
}

/// What a check found, in the window's language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// Not connected, or the switcher has no such keyer.
    NotKnown,
    Right(String),
    Wrong(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    pub of: CheckOf,
    pub found: Found,
}

/// The switcher, as its page shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AtemView {
    /// The address kept; empty with none.
    pub address: String,
    pub status: AtemStatus,
    /// The switcher's name for its model, once it has said.
    pub model: String,
    /// Its video standard as people write it (`1080p23.98`), or that it isn't known.
    pub format: String,
    /// What to take care of about the standard: chosen by itself, or not what a screen sends.
    pub warnings: Vec<String>,
    pub checks: Vec<Check>,
    /// Whether our graphics are on air; `None` while that isn't known.
    pub on_air: Option<bool>,
    /// The kinds of action, each on or off.
    pub allowed: Vec<(atem::Switch, bool)>,
    /// The cameras: the switcher's own inputs by number and name, but for our fill and key.
    pub cameras: Vec<(u16, String)>,
}

/// A channel of the desk, as last read.
#[derive(Clone, Debug, PartialEq)]
pub struct ChannelRow {
    /// `ch1`, or `ch7+8` for a stereo-linked pair.
    pub label: String,
    /// The name typed for it; empty with none.
    pub name: String,
    pub muted: bool,
    /// Its level in the main mix in dB; `None` all the way down, or not read.
    pub level_db: Option<f32>,
}

/// A camera's row of the follow rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FollowRow {
    pub input: u16,
    /// The switcher's name for the input; empty while it isn't known.
    pub name: String,
    /// The channels it opens and closes, as they are typed: `1, 2, st1`.
    pub opens: String,
    pub closes: String,
}

/// The sound desk, as its page shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct MixerView {
    pub address: String,
    /// A connection is open or being tried.
    pub wanted: bool,
    pub status: mixer::Status,
    pub channels: Vec<ChannelRow>,
    pub allow: mixer::Allow,
    pub ceiling_db: f32,
    pub automations: bool,
    pub follow: Vec<FollowRow>,
    /// The switcher is connected, so every camera has a row.
    pub cameras_known: bool,
}

impl Default for MixerView {
    fn default() -> MixerView {
        MixerView {
            address: String::new(),
            wanted: false,
            status: mixer::Status::Off,
            channels: Vec::new(),
            allow: mixer::Allow::default(),
            ceiling_db: 0.0,
            automations: false,
            follow: Vec::new(),
            cameras_known: false,
        }
    }
}

/// Why a deck that is on couldn't be opened. Never another program: Linux opens a deck's device
/// file for several at once, and one that has it is named by `DeckRow::used_by`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotOpened {
    /// The system doesn't let this account open it: no udev rule gives it the deck.
    NotAllowed,
    /// A model SoftPresenter doesn't speak to.
    NotSpoken,
    /// Anything else the system said.
    Failed,
}

/// A deck found on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeckRow {
    pub model: String,
    pub serial: String,
    /// SoftPresenter uses it; off, it is left alone for another program.
    pub on: bool,
    /// The page it shows and how many there are, while it is open.
    pub page: Option<(usize, usize)>,
    /// On, but it couldn't be opened, and why.
    pub not_opened: Option<NotOpened>,
    /// On, but this other program has it open.
    pub used_by: Option<String>,
}

/// A key of a deck's page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeckKey {
    /// Its place, from 0, counted along the rows.
    pub at: usize,
    pub label: String,
    pub color: Option<[u8; 3]>,
    /// Lit: what it shows is on screen.
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeckPage {
    pub name: String,
    pub keys: Vec<DeckKey>,
}

/// The Stream Decks, as their page shows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeckView {
    pub looking: Looking,
    pub decks: Vec<DeckRow>,
    /// The pages are built from the show; off, they are the church's own.
    pub automatic: bool,
    pub brightness: u8,
    /// The shape of the keys shown: the first deck's, or an XL's with none.
    pub columns: usize,
    pub rows: usize,
    pub pages: Vec<DeckPage>,
}

impl Default for DeckView {
    fn default() -> DeckView {
        DeckView {
            looking: Looking::default(),
            decks: Vec::new(),
            automatic: true,
            brightness: 70,
            columns: 8,
            rows: 4,
            pages: Vec::new(),
        }
    }
}

/// The switcher as its page shows it. `screens` are the app's, for the formats they send.
pub fn atem_view(atem: &atem::Atem, screens: &[crate::screens::Screen]) -> AtemView {
    let config = atem.config();
    let known = atem.known();
    let status = match &known {
        _ if config.address.is_empty() => AtemStatus::NoAddress,
        None => AtemStatus::Off,
        Some(known) => match known.status {
            atem::Status::Connecting => AtemStatus::Connecting,
            atem::Status::Reading => AtemStatus::Reading,
            atem::Status::Connected => AtemStatus::Connected,
            atem::Status::Refused => AtemStatus::Full,
        },
    };
    let mut view = AtemView {
        address: config.address.clone(),
        status,
        allowed: atem::Switch::ALL.iter().map(|switch| (*switch, config.allowed.has(*switch))).collect(),
        ..AtemView::default()
    };
    let wanted = atem.wanted();
    let state = known.filter(|_| status == AtemStatus::Connected).map(|known| known.state);
    let Some(state) = state else {
        view.checks = [CheckOf::Keyer, CheckOf::Fill, CheckOf::Key, CheckOf::Premultiplied]
            .into_iter()
            .map(|of| Check { of, found: Found::NotKnown })
            .collect();
        return view;
    };
    view.model = state.product.clone();
    if let Ok(format) = atem.format() {
        view.warnings.extend(format.warning());
        match format {
            atem::FormatMatch::Use { mode, .. } => {
                let mode = mode.name();
                view.format = mode.clone();
                view.warnings.extend(screens.iter().filter(|screen| screen.on).filter_map(|screen| {
                    let sent = match &screen.output {
                        crate::screens::Output::DeckLink(out) => Some(out.mode.clone()),
                        crate::screens::Output::Display(_) | crate::screens::Output::Automatic => screen.format.clone(),
                        _ => None,
                    }?;
                    let sent = sent.trim().to_lowercase();
                    (!sent.is_empty() && sent != "auto" && sent != mode).then(|| {
                        tf(
                            "integrations.atem.format.screen",
                            "The screen {screen} sends {sent}, and the ATEM is in {mode}. Set the screen to {mode}, so the ATEM doesn\u{2019}t have to convert its picture.",
                            &[("screen", &screen.name), ("sent", &sent), ("mode", &mode)],
                        )
                    })
                }));
            }
            other => view.warnings.push(other.said()),
        }
    }
    let problems = atem.keyer_problems().unwrap_or_default();
    let said = |wrong: &dyn Fn(&atem::KeyerProblem) -> bool| {
        problems.iter().find(|problem| wrong(problem)).map(|problem| problem.said(&state, wanted.keyer))
    };
    let no_keyer = problems.contains(&atem::KeyerProblem::NoKeyer);
    let number = (u16::from(wanted.keyer) + 1).to_string();
    let found = |wrong: Option<String>, right: String| match wrong {
        Some(wrong) => Found::Wrong(wrong),
        None if no_keyer => Found::NotKnown,
        None => Found::Right(right),
    };
    view.checks = vec![
        Check {
            of: CheckOf::Keyer,
            found: match said(&|p| matches!(p, atem::KeyerProblem::NoKeyer | atem::KeyerProblem::Inverted)) {
                Some(wrong) => Found::Wrong(wrong),
                None => Found::Right(tf(
                    "integrations.atem.check.keyer.right",
                    "Downstream keyer {number}",
                    &[("number", &number)],
                )),
            },
        },
        Check {
            of: CheckOf::Fill,
            found: found(said(&|p| matches!(p, atem::KeyerProblem::Fill { .. })), state.input_name(wanted.fill)),
        },
        Check {
            of: CheckOf::Key,
            found: found(said(&|p| matches!(p, atem::KeyerProblem::Key { .. })), state.input_name(wanted.key)),
        },
        Check {
            of: CheckOf::Premultiplied,
            found: found(
                said(&|p| matches!(p, atem::KeyerProblem::PremultipliedOff | atem::KeyerProblem::PremultipliedOn)),
                match wanted.premultiplied {
                    true => t("integrations.atem.check.premultiplied.on", "On, as the graphics need").to_owned(),
                    false => t("integrations.atem.check.premultiplied.off", "Off, as the graphics need").to_owned(),
                },
            ),
        },
    ];
    view.on_air = atem.on_air().ok().map(|on_air| on_air.is_on());
    view.cameras = state
        .inputs
        .keys()
        .copied()
        .filter(|input| (1..1000).contains(input) && *input != wanted.fill && *input != wanted.key)
        .map(|input| (input, state.input_name(input)))
        .collect();
    view
}

/// A row's channels as they are typed: an input by its number alone, any other by its key.
fn typed_channels(channels: &[mixer::Channel]) -> String {
    let words: Vec<String> = channels
        .iter()
        .map(|channel| match channel.strip() {
            mixer::Strip::Input(n) => n.to_string(),
            strip => strip.key(),
        })
        .collect();
    words.join(", ")
}

/// The desk as its page shows it. `cameras` are the switcher's, while it is connected.
pub fn mixer_view(mixer: &mixer::Connection, cameras: &[(u16, String)]) -> MixerView {
    let holds = mixer.holds();
    let mut strips: Vec<mixer::Strip> = mixer
        .state
        .mutes()
        .map(|(strip, _)| strip)
        .filter(|strip| strip.is_channel() && !matches!(strip, mixer::Strip::Fx(_)))
        .filter(|strip| mixer.controlling(*strip) == *strip)
        .collect();
    strips.sort();
    strips.dedup();
    let channels = strips
        .into_iter()
        .filter(|_| holds)
        .filter_map(|strip| {
            Some(ChannelRow {
                label: mixer.label(strip),
                name: mixer.name(strip).unwrap_or_default().to_owned(),
                muted: mixer.muted(strip)?,
                level_db: mixer.level(mixer::Fader::of(strip)).filter(|db| db.is_finite()),
            })
        })
        .collect();
    let row_of =
        |input: u16| mixer.settings.follow.iter().find(|row| row.when == mixer::follow::When::Program { input });
    let mut inputs: Vec<u16> = cameras.iter().map(|(input, _)| *input).collect();
    for row in &mixer.settings.follow {
        if let mixer::follow::When::Program { input } = row.when
            && !inputs.contains(&input)
        {
            inputs.push(input);
        }
    }
    inputs.sort_unstable();
    let follow = inputs
        .into_iter()
        .map(|input| FollowRow {
            input,
            name: cameras.iter().find(|(have, _)| *have == input).map(|(_, name)| name.clone()).unwrap_or_default(),
            opens: row_of(input).map(|row| typed_channels(&row.unmute)).unwrap_or_default(),
            closes: row_of(input).map(|row| typed_channels(&row.mute)).unwrap_or_default(),
        })
        .collect();
    MixerView {
        address: mixer.settings.address_shown(),
        wanted: mixer.open_or_trying(),
        status: mixer.status,
        channels,
        allow: mixer.settings.allow,
        ceiling_db: mixer.settings.ceiling_db,
        automations: mixer.armed,
        follow,
        cameras_known: !cameras.is_empty(),
    }
}

/// A level as the page says it: `0 dB`, `−10 dB`, `+3.5 dB`, or `−∞` all the way down.
pub fn level_words(db: Option<f32>) -> String {
    let Some(db) = db else { return "\u{2212}\u{221e}".to_owned() };
    let rounded = (db * 10.0).round() / 10.0;
    let number = if rounded.fract() == 0.0 { format!("{rounded:.0}") } else { format!("{rounded:.1}") };
    let number = number.trim_start_matches('-');
    let sign = if rounded > 0.0 {
        "+"
    } else if rounded < 0.0 {
        "\u{2212}"
    } else {
        ""
    };
    format!("{sign}{number} dB")
}

/// The words a follow field's text stands for: channels apart by commas or spaces.
pub fn channels_typed(text: &str) -> Vec<String> {
    text.split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The command that keeps a camera's row as typed: `mixer follow 1 unmute 1 2 mute 3`, or
/// `mixer follow 1 off` with nothing in either field.
pub fn follow_command(input: u16, opens: &str, closes: &str) -> Vec<String> {
    let (opens, closes) = (channels_typed(opens), channels_typed(closes));
    let mut words = vec!["mixer".to_owned(), "follow".to_owned(), input.to_string()];
    if opens.is_empty() && closes.is_empty() {
        words.push("off".to_owned());
        return words;
    }
    if !opens.is_empty() {
        words.push("unmute".to_owned());
        words.extend(opens);
    }
    if !closes.is_empty() {
        words.push("mute".to_owned());
        words.extend(closes);
    }
    words
}

/// Testing aid: a made-up state for a capture of the cards and their pages, by the word
/// `SOFTPRESENTER_CAPTURE_PREFERENCES` gives (`integrations-studio`, `atem-connected`,
/// `atem-problems`, `atem-full`, `mixer-connected`, `mixer-taken`, `streamdeck-off`). Nothing is
/// connected to and nothing is sent; no real studio's addresses or names are in it.
pub fn staged(word: &str) -> Option<View> {
    let open = match word {
        "integrations-studio" => None,
        "atem-connected" | "atem-problems" | "atem-full" => Some(Page::Atem),
        "mixer-connected" | "mixer-taken" => Some(Page::Mixer),
        "streamdeck-off" => Some(Page::Deck),
        _ => return None,
    };
    let right = |of, words: &str| Check { of, found: Found::Right(words.to_owned()) };
    let cameras: Vec<(u16, String)> = (1..=6).map(|n| (n, format!("Camera {n}"))).collect();
    let mut atem = AtemView {
        address: "192.168.10.240".to_owned(),
        status: AtemStatus::Connected,
        model: "ATEM Mini Extreme ISO".to_owned(),
        format: "1080p23.98".to_owned(),
        warnings: Vec::new(),
        checks: vec![
            right(
                CheckOf::Keyer,
                &tf("integrations.atem.check.keyer.right", "Downstream keyer {number}", &[("number", "1")]),
            ),
            right(CheckOf::Fill, "SoftPresenter Fill"),
            right(CheckOf::Key, "SoftPresenter Key"),
            right(CheckOf::Premultiplied, t("integrations.atem.check.premultiplied.on", "On, as the graphics need")),
        ],
        on_air: Some(true),
        allowed: atem::Switch::ALL
            .iter()
            .map(|switch| (*switch, matches!(switch, atem::Switch::DskOnAir | atem::Switch::DskAuto)))
            .collect(),
        cameras: cameras.clone(),
    };
    match word {
        "atem-problems" => {
            atem.on_air = Some(false);
            atem.warnings = vec![
                t(
                    "integrations.atem.format.auto",
                    "The ATEM chooses its video standard from the first HDMI source plugged in, so it can change. Set the standard in ATEM Software Control to keep it.",
                )
                .to_owned(),
                tf(
                    "integrations.atem.format.screen",
                    "The screen {screen} sends {sent}, and the ATEM is in {mode}. Set the screen to {mode}, so the ATEM doesn\u{2019}t have to convert its picture.",
                    &[("screen", "Graphics"), ("sent", "1080p59.94"), ("mode", "1080p23.98")],
                ),
            ];
            atem.checks[1].found = Found::Wrong(tf(
                "integrations.atem.keyer.fill",
                "Downstream keyer {number} takes its fill from {found}, not {wanted}.",
                &[("number", "1"), ("found", "Camera 4"), ("wanted", "SoftPresenter Fill")],
            ));
            atem.checks[3].found = Found::Wrong(tf(
                "integrations.atem.keyer.premultiplied_off",
                "Pre Multiplied Key is off on downstream keyer {number}. The graphics need it on.",
                &[("number", "1")],
            ));
        }
        "atem-full" => {
            atem = AtemView {
                address: atem.address,
                status: AtemStatus::Full,
                allowed: atem.allowed,
                checks: atem.checks.iter().map(|check| Check { of: check.of, found: Found::NotKnown }).collect(),
                ..AtemView::default()
            };
        }
        _ => {}
    }
    let names = ["Pastor", "Lectern", "Lead vocal", "Vocal 2", "Vocal 3", "Guitar", "Keys", "", "Bass", "Kick"];
    let levels = [-3.0, -6.0, 0.0, -4.5, -4.5, -10.0, -8.0, f32::NEG_INFINITY, -12.0, -9.0];
    let muted = [false, true, false, false, true, false, false, true, false, true];
    let labels = ["ch1", "ch2", "ch3", "ch4", "ch5", "ch6", "ch7+8", "ch9", "ch10", "ch11"];
    let channels: Vec<ChannelRow> = (0..labels.len())
        .map(|at| ChannelRow {
            label: labels[at].to_owned(),
            name: names[at].to_owned(),
            muted: muted[at],
            level_db: Some(levels[at]).filter(|db: &f32| db.is_finite()),
        })
        .collect();
    let mut mixer = MixerView {
        address: "192.168.10.150".to_owned(),
        wanted: true,
        status: mixer::Status::Connected,
        channels,
        allow: mixer::Allow { mutes: true, ..mixer::Allow::default() },
        ceiling_db: 0.0,
        automations: true,
        follow: cameras
            .iter()
            .map(|(input, name)| FollowRow {
                input: *input,
                name: name.clone(),
                opens: match input {
                    1 => "1".to_owned(),
                    2 => "2".to_owned(),
                    3 => "3, 4, 5".to_owned(),
                    _ => String::new(),
                },
                closes: match input {
                    1 => "2".to_owned(),
                    2 => "1".to_owned(),
                    _ => String::new(),
                },
            })
            .collect(),
        cameras_known: true,
    };
    if word == "mixer-taken" {
        mixer.status = mixer::Status::Taken;
        mixer.channels.clear();
        mixer.automations = false;
    }
    let key =
        |at: usize, label: &str, color: Option<[u8; 3]>, on: bool| DeckKey { at, label: label.to_owned(), color, on };
    let deck = DeckView {
        looking: Looking::Yes,
        decks: vec![DeckRow {
            model: "Stream Deck XL".to_owned(),
            serial: "CL12K1A00042".to_owned(),
            on: word != "streamdeck-off",
            page: (word != "streamdeck-off").then_some((1, 2)),
            not_opened: None,
            used_by: None,
        }],
        automatic: true,
        brightness: 70,
        columns: 8,
        rows: 4,
        pages: vec![DeckPage {
            name: "Show".to_owned(),
            keys: vec![
                key(0, "Previous", None, false),
                key(1, "Next", None, false),
                key(7, "Clear", Some([0xc8, 0x32, 0x32]), false),
                key(8, "Logo", Some([0x2f, 0x6f, 0xd3]), true),
                key(9, "Lower third", Some([0x2f, 0x6f, 0xd3]), false),
                key(31, "Next page", None, false),
            ],
        }],
    };
    Some(View { open, atem, mixer, deck, staged: true, ..View::default() })
}

impl crate::App {
    /// Runs what the three pages asked for, each through the handler every command goes
    /// through, and fills what they show again while Settings › Integrations is open: drawn
    /// again when it changed. Nothing while Settings shows another page.
    pub(crate) fn tick_studio_cards(&mut self, el: &dyn crate::Host) {
        let Some(running) = self.running.as_mut() else { return };
        let state = &mut running.home_state;
        let asks = std::mem::take(&mut state.studio.asks);
        if state.studio.staged {
            return;
        }
        // Settings counts what is connected beside Integrations' name, whichever page is open.
        let watched = state.preferences_open;
        if !watched && asks.is_empty() {
            return;
        }
        let mut refused = None;
        let asked = !asks.is_empty();
        for ask in asks {
            let heard = std::rc::Rc::new(std::cell::RefCell::new(None));
            let hears = std::rc::Rc::clone(&heard);
            self.run_control(el, &ask.words, None, crate::By::Computer, false, move |reply| {
                *hears.borrow_mut() = Some(reply);
            });
            refused = heard.borrow_mut().take().filter(|reply| !reply.ok).map(|reply| (ask.page, reply.text));
        }
        let facts = self.streamdeck_facts();
        let deck = self.streamdeck.view(&facts);
        let Some(running) = self.running.as_mut() else { return };
        let state = &mut running.home_state;
        let atem = atem_view(&self.gear.atem, &state.screens);
        let mixer = mixer_view(&self.gear.mixer, &atem.cameras);
        let studio = &mut state.studio;
        let mut changed = false;
        if asked && studio.refused != refused {
            studio.refused = refused;
            changed = true;
        }
        if studio.atem != atem || studio.mixer != mixer || studio.deck != deck {
            (studio.atem, studio.mixer, studio.deck) = (atem, mixer, deck);
            changed = true;
        }
        if changed {
            running.home_window.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_is_said_as_people_write_it() {
        for (db, said) in [
            (Some(0.0), "0 dB"),
            (Some(-10.0), "\u{2212}10 dB"),
            (Some(3.54), "+3.5 dB"),
            (Some(-0.04), "0 dB"),
            (None, "\u{2212}\u{221e}"),
        ] {
            assert_eq!(level_words(db), said, "{db:?}");
        }
    }

    #[test]
    fn a_cameras_row_is_kept_in_the_follow_commands_words() {
        let words = |line: &str| line.split(' ').map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(follow_command(1, "1, 2", "st1"), words("mixer follow 1 unmute 1 2 mute st1"));
        assert_eq!(follow_command(3, "", " 4 ,5"), words("mixer follow 3 mute 4 5"));
        assert_eq!(follow_command(2, "ch1", ""), words("mixer follow 2 unmute ch1"));
        assert_eq!(follow_command(2, " ", ","), words("mixer follow 2 off"));
    }

    /// The desk's page from a desk never connected: nothing read, nothing allowed, and the
    /// cameras' rows empty.
    #[test]
    fn a_mixer_never_connected_shows_no_channel_and_allows_nothing() {
        let mixer = mixer::Connection::new(None);
        let cameras = vec![(1, "Camera 1".to_owned()), (2, "Camera 2".to_owned())];
        let view = mixer_view(&mixer, &cameras);
        assert_eq!((view.status, view.wanted), (mixer::Status::Off, false));
        assert!(view.channels.is_empty() && !view.automations && view.cameras_known);
        assert_eq!(view.allow, mixer::Allow::default());
        assert!(!view.allow.mutes && !view.allow.levels && !view.allow.scenes);
        assert_eq!(view.follow.len(), 2);
        assert!(view.follow.iter().all(|row| row.opens.is_empty() && row.closes.is_empty()));
    }

    /// A mixer kept with another port than the desk's own, typed at another computer say: its page
    /// shows the port, and the address typed without one goes to the desk's own again.
    #[test]
    fn a_mixers_other_port_is_shown_and_can_be_typed_away() {
        let mut mixer = mixer::Connection::new(None);
        for (address, port, shown) in [
            ("192.168.1.20", 51325, "192.168.1.20"),
            ("192.168.1.20", 4000, "192.168.1.20:4000"),
            ("fd00::20", 4000, "[fd00::20]:4000"),
            ("", 4000, ""),
        ] {
            (mixer.settings.address, mixer.settings.port) = (address.to_owned(), port);
            assert_eq!(mixer_view(&mixer, &[]).address, shown);
        }
        // On this computer only: a pretend desk, then the desk's own port, where nothing answers.
        let desk = mixer::fake::Fake::start(mixer::fake::Mode::Answer);
        assert_eq!(mixer.connect(Some(&desk.typed())), Ok(desk.typed()));
        assert_eq!(mixer_view(&mixer, &[]).address, desk.typed());
        assert_eq!(mixer.connect(None), Ok(desk.typed()), "the one kept");
        assert_eq!(mixer.connect(Some("127.0.0.1")), Ok("127.0.0.1:51325".to_owned()));
        assert_eq!(mixer_view(&mixer, &[]).address, "127.0.0.1");
    }

    /// The switcher's page with no address: every switch off, nothing known.
    #[test]
    fn an_atem_never_set_up_has_every_switch_off() {
        let atem = atem::Atem::new(None, std::sync::Arc::new(|_: &str| {}));
        let view = atem_view(&atem, &[]);
        assert_eq!(view.status, AtemStatus::NoAddress);
        assert_eq!(view.allowed.len(), 15);
        assert!(view.allowed.iter().all(|(_, on)| !on));
        assert!(view.checks.iter().all(|check| check.found == Found::NotKnown));
        assert_eq!(view.on_air, None);
    }

    /// The made-up states: each word stages one, sends nothing, and holds no real address.
    #[test]
    fn the_made_up_states_are_marked_and_open_their_page() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            assert_eq!(staged("atem"), None);
            assert_eq!(staged("integrations"), None);
            for (word, open) in [
                ("integrations-studio", None),
                ("atem-connected", Some(Page::Atem)),
                ("atem-problems", Some(Page::Atem)),
                ("atem-full", Some(Page::Atem)),
                ("mixer-connected", Some(Page::Mixer)),
                ("mixer-taken", Some(Page::Mixer)),
                ("streamdeck-off", Some(Page::Deck)),
            ] {
                let view = staged(word).expect(word);
                assert!(view.staged && view.open == open, "{word}");
            }
            let problems = staged("atem-problems").expect("staged");
            assert_eq!(problems.atem.warnings.len(), 2);
            assert_eq!(problems.atem.checks.iter().filter(|check| matches!(check.found, Found::Wrong(_))).count(), 2);
            assert_eq!(staged("atem-full").expect("staged").atem.status, AtemStatus::Full);
            assert!(!staged("streamdeck-off").expect("staged").deck.decks[0].on);
        });
    }
}
