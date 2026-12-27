//! Settings › Integrations' three studio pages: the video switcher (ATEM), the sound mixer
//! (Allen & Heath CQ) and the Stream Decks plugged into this computer. Each is drawn from
//! [`crate::studio_cards::View`] in the cards and rows of the other services' pages, and changes
//! nothing itself: a key or a field asks for the command that does it (`View::ask`), which the
//! app runs through the handler `sp` uses, and what that refused is said in amber on the page.

use egui::{Color32, FontId, Rect, Sense, Stroke, pos2, vec2};

use super::{GOOD, lead, page_head, warn};
use crate::home::settings::parts;
use crate::i18n::{t, tf, tn};
use crate::logos::{Logo, Mark};
use crate::quick_help::Hint;
use crate::studio::{BUTTON, CARE, LINE, PANEL, TALLY, TEXT, TEXT_DIM, TEXT_FAINT, fixed, semibold};
use crate::studio_cards::{AtemStatus, CheckOf, DeckView, Found, NotOpened, Page, View};
use crate::{atem, mixer};

pub(super) const ATEM: &str = "ATEM";
pub(super) const DECK: &str = "Stream Deck";

/// The mixer's name on its card and page: the only one that works, so a product's name, the same
/// in every language.
pub(super) const CQ: &str = "Allen & Heath CQ";

pub(super) fn atem_about() -> &'static str {
    t(
        "integrations.atem.about.line",
        "Your video switcher: a check for our graphics, and what SoftPresenter may do on it",
    )
}

pub(super) fn mixer_about() -> &'static str {
    t("integrations.mixer.about.line", "Sound mixer: its channels, and mics that follow the camera")
}

pub(super) fn deck_about() -> &'static str {
    t("integrations.deck.about.line", "Keys on the desk that run the show, each with its words")
}

/// How the switcher stands, for its card and the head of its page.
pub(super) fn atem_state(view: &View) -> (Color32, String) {
    match view.atem.status {
        AtemStatus::NoAddress => (TEXT_FAINT, t("integrations.state.not_connected", "Not connected").to_owned()),
        AtemStatus::Off => (TEXT_FAINT, t("integrations.atem.state.off", "Off").to_owned()),
        AtemStatus::Connecting | AtemStatus::Reading => {
            (TEXT_FAINT, t("integrations.state.connecting", "Connecting…").to_owned())
        }
        AtemStatus::Connected => (GOOD, t("integrations.state.connected", "Connected").to_owned()),
        AtemStatus::Full => (CARE, t("integrations.atem.state.full", "ATEM is full").to_owned()),
    }
}

/// How the mixer stands, for its card and the head of its page.
pub(super) fn mixer_state(view: &View) -> (Color32, String) {
    use mixer::Status;
    match view.mixer.status {
        Status::Off => (TEXT_FAINT, t("integrations.state.not_connected", "Not connected").to_owned()),
        Status::Connecting | Status::Reading => {
            (TEXT_FAINT, t("integrations.state.connecting", "Connecting…").to_owned())
        }
        Status::Connected => (GOOD, t("integrations.state.connected", "Connected").to_owned()),
        Status::Refused | Status::Taken | Status::Silent => {
            (CARE, t("integrations.mixer.state.taken", "In use elsewhere").to_owned())
        }
        Status::Unreachable | Status::Lost => {
            (CARE, t("integrations.mixer.state.unreachable", "Can\u{2019}t reach it").to_owned())
        }
    }
}

/// How the decks stand, for their card and the head of their page.
pub(super) fn deck_state(view: &View) -> (Color32, String) {
    let used = view.deck.decks.iter().filter(|deck| deck.on).count();
    if view.deck.decks.is_empty() && view.deck.looking == crate::streamdeck::Looking::NotOnThisSystem {
        // One may well be plugged in: this system isn't asked.
        (TEXT_FAINT, t("integrations.deck.state.not_here", "Linux only for now").to_owned())
    } else if view.deck.decks.is_empty() {
        (TEXT_FAINT, t("integrations.deck.state.none", "None plugged in").to_owned())
    } else if used == 0 {
        (TEXT_FAINT, t("integrations.deck.state.off", "Left alone").to_owned())
    } else {
        (GOOD, tn("integrations.deck.state.used", used as u64, "{n} deck in use", "{n} decks in use", &[]))
    }
}

/// The page open.
pub(super) fn page(ui: &mut egui::Ui, view: &mut View, page: Page) {
    match page {
        Page::Atem => atem_page(ui, view),
        Page::Mixer => mixer_page(ui, view),
        Page::Deck => deck_page(ui, view),
    }
}

/// Back to the list: what was typed and what was refused are let go.
fn close(view: &mut View) {
    view.open = None;
    view.refused = None;
    view.typed = Default::default();
}

/// A question asked before a key does what it says, while it is open: true once it is answered
/// with `confirm`.
fn answered(ui: &egui::Ui, what: &str, question: &str, note: &str, confirm: &str) -> bool {
    if !ui.data(|data| data.get_temp::<bool>(super::disconnecting_id(what))).unwrap_or(false) {
        return false;
    }
    let icon = crate::icons::Icon::Close;
    let Some(answer) = crate::studio::alert(ui.ctx(), what, icon, question, note, confirm) else {
        return false;
    };
    ui.data_mut(|data| data.remove::<bool>(super::disconnecting_id(what)));
    answer
}

/// How a line of what was found stands: its light and its ink.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Good,
    Care,
    Off,
    /// On screen right now.
    Live,
}

/// How wide the names of a card's found lines are: the widest of them, 170 at most.
fn names_room(ui: &egui::Ui, names: &[&str]) -> f32 {
    (crate::studio::widest(ui, names, &semibold(13.0)) + 1.0).min(170.0)
}

/// A line of a card saying what was found: a line across its top, a light, its name, and the
/// words beside it (wrapped), amber for something to take care of.
fn found_line(ui: &mut egui::Ui, name: &str, room: f32, words: &str, tone: Tone) {
    let width = ui.available_width();
    let name = parts::lines(ui, name, semibold(13.0), TEXT, room, 18.0);
    let ink = match tone {
        Tone::Care => CARE,
        Tone::Off => TEXT_FAINT,
        Tone::Good | Tone::Live => TEXT_DIM,
    };
    let beside = (width - 16.0 - room - 12.0).max(80.0);
    let said = parts::lines(ui, words, FontId::proportional(13.0), ink, beside, 18.0);
    let inner = name.size().y.max(said.size().y);
    let (place, _) = ui.allocate_exact_size(vec2(width, inner + 16.0), Sense::hover());
    ui.painter().hline(place.x_range(), place.min.y + 0.5, Stroke::new(1.0, LINE));
    let top = place.min.y + 8.0;
    let light = pos2(place.min.x + 3.5, top + 9.0);
    match tone {
        Tone::Good => crate::studio::paint_light(ui.painter(), light, Some(GOOD)),
        Tone::Live => crate::studio::paint_light(ui.painter(), light, Some(TALLY)),
        Tone::Care => {
            ui.painter().circle_filled(light, 3.5, CARE);
        }
        Tone::Off => crate::studio::paint_light(ui.painter(), light, None),
    }
    ui.painter().galley(pos2(place.min.x + 16.0, top), name, TEXT);
    ui.painter().galley(pos2(place.min.x + 16.0 + room + 12.0, top), said, ink);
}

/// A row with an On/Off key. True when it was clicked.
fn switch_row(ui: &mut egui::Ui, salt: &str, label: &str, note: &str, on: bool) -> bool {
    let size = parts::on_off_size(ui);
    let id = ui.scope_id().with(("studio switch", salt));
    let mut clicked = false;
    parts::row(ui, label, note, size, |ui, place| {
        clicked = parts::on_off(ui, place, id, on).hint(note).clicked();
    });
    clicked
}

/// One switch of what SoftPresenter may do: its word in the command, its name, what it lets
/// SoftPresenter do, and whether it is on.
struct May<'a> {
    word: &'a str,
    name: &'a str,
    what: &'a str,
    on: bool,
}

/// The switches of a card, two across where there is room for 260 each: the one clicked.
fn switches(ui: &mut egui::Ui, salt: &str, all: &[May]) -> Option<usize> {
    const BETWEEN: f32 = 24.0;
    let width = ui.available_width();
    let mut clicked = None;
    if width < 2.0 * 260.0 + BETWEEN {
        for (at, may) in all.iter().enumerate() {
            if switch_row(ui, &format!("{salt} {}", may.word), may.name, may.what, may.on) {
                clicked = Some(at);
            }
        }
        return clicked;
    }
    let each = (width - BETWEEN) / 2.0;
    for (line, pair) in all.chunks(2).enumerate() {
        let top = ui.cursor().min;
        let mut tallest: f32 = 0.0;
        for (side, may) in pair.iter().enumerate() {
            let corner = pos2(top.x + side as f32 * (each + BETWEEN), top.y);
            let rect = Rect::from_min_size(corner, vec2(each, 400.0));
            let mut column =
                ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
            column.set_width(each);
            if switch_row(&mut column, &format!("{salt} {}", may.word), may.name, may.what, may.on) {
                clicked = Some(line * 2 + side);
            }
            tallest = tallest.max(column.min_rect().height());
        }
        ui.allocate_exact_size(vec2(width, tallest), Sense::hover());
    }
    clicked
}

/// A switch of the ATEM's, as people say it, and what it lets SoftPresenter do.
fn atem_switch_words(switch: atem::Switch) -> (&'static str, &'static str) {
    use atem::Switch as S;
    match switch {
        S::Cut => (
            t("integrations.atem.may.cut", "Cut"),
            t("integrations.atem.may.cut.what", "Put the preview on program at once."),
        ),
        S::Auto => (
            t("integrations.atem.may.auto", "Auto transition"),
            t("integrations.atem.may.auto.what", "Run the transition the ATEM is set to."),
        ),
        S::Program => (
            t("integrations.atem.may.program", "Program"),
            t("integrations.atem.may.program.what", "Put a chosen input on program."),
        ),
        S::Preview => (
            t("integrations.atem.may.preview", "Preview"),
            t("integrations.atem.may.preview.what", "Put a chosen input on preview."),
        ),
        S::DskOnAir => (
            t("integrations.atem.may.dsk_on_air", "Graphics on and off air"),
            t("integrations.atem.may.dsk_on_air.what", "Put a downstream keyer on air, or take it off."),
        ),
        S::DskAuto => (
            t("integrations.atem.may.dsk_auto", "Graphics fade"),
            t("integrations.atem.may.dsk_auto.what", "Fade a downstream keyer on or off air."),
        ),
        S::DskTie => (
            t("integrations.atem.may.dsk_tie", "Keyer tie"),
            t("integrations.atem.may.dsk_tie.what", "Tie a downstream keyer to the next transition, or untie it."),
        ),
        S::DskSources => (
            t("integrations.atem.may.dsk_sources", "Keyer inputs"),
            t("integrations.atem.may.dsk_sources.what", "Choose a downstream keyer\u{2019}s fill and key inputs."),
        ),
        S::DskPremultiplied => (
            t("integrations.atem.may.dsk_premultiplied", "Pre Multiplied Key"),
            t(
                "integrations.atem.may.dsk_premultiplied.what",
                "Turn Pre Multiplied Key on or off for a downstream keyer.",
            ),
        ),
        S::Usk => (
            t("integrations.atem.may.usk", "Upstream keyers"),
            t("integrations.atem.may.usk.what", "Put an upstream keyer on air, or take it off."),
        ),
        S::Macro => (
            t("integrations.atem.may.macro", "Macros"),
            t("integrations.atem.may.macro.what", "Run a macro kept on the ATEM, or stop the one running."),
        ),
        S::Label => (
            t("integrations.atem.may.label", "Input names"),
            t("integrations.atem.may.label.what", "Change the names of the ATEM\u{2019}s inputs."),
        ),
        S::Stream => (
            t("integrations.atem.may.stream", "Streaming"),
            t("integrations.atem.may.stream.what", "Start and stop the ATEM\u{2019}s stream."),
        ),
        S::Record => (
            t("integrations.atem.may.record", "Recording"),
            t("integrations.atem.may.record.what", "Start and stop the ATEM\u{2019}s recording."),
        ),
        S::Audio => (
            t("integrations.atem.may.audio", "Input sound"),
            t(
                "integrations.atem.may.audio.what",
                "Turn an input\u{2019}s sound on or off in the ATEM\u{2019}s mixer, or set it to follow the video (AFV).",
            ),
        ),
    }
}

/// Settings › Integrations › ATEM: the connection, what the switcher says of itself with the
/// check of its keyer for our graphics, and the switches of what SoftPresenter may do on it.
fn atem_page(ui: &mut egui::Ui, view: &mut View) {
    let name = Mark::initials_of(ATEM);
    if page_head(ui, Mark::Initials(&name), ATEM, atem_state(view), atem_about()) {
        close(view);
        return;
    }
    let status = view.atem.status;
    let address = view.atem.address.clone();
    parts::card(ui, t("integrations.connection.title", "Connection"), &atem_state(view).1, None, |ui| {
        if let Some(refused) = view.refused_on(Page::Atem) {
            warn(ui, refused);
        }
        match status {
            AtemStatus::NoAddress => parts::note(
                ui,
                t(
                    "integrations.atem.status.none",
                    "Type the ATEM\u{2019}s address on your network, then Connect. SoftPresenter only reads the ATEM until you allow more below.",
                ),
            ),
            AtemStatus::Off => parts::note(
                ui,
                t("integrations.atem.status.off", "Off: the address is kept, and nothing is connected."),
            ),
            AtemStatus::Connecting => parts::note(
                ui,
                &tf(
                    "integrations.atem.status.connecting",
                    "Connecting to {address}. If this stays, check the address, and that the ATEM is on and on this network.",
                    &[("address", &address)],
                ),
            ),
            AtemStatus::Reading => {
                parts::note(ui, t("integrations.atem.status.reading", "Connected; reading how the ATEM is set."))
            }
            AtemStatus::Connected => parts::note(
                ui,
                &tf(
                    "integrations.atem.status.connected",
                    "Connected to the ATEM at {address}.",
                    &[("address", &address)],
                ),
            ),
            AtemStatus::Full => warn(
                ui,
                t(
                    "integrations.atem.status.full",
                    "The ATEM is full: it has no room for another program. Close ATEM Software Control, or another controller, on one computer; SoftPresenter asks again by itself.",
                ),
            ),
        }
        let typed = view.typed.atem_address.get_or_insert_with(|| address.clone());
        let new = typed.trim() != address || matches!(status, AtemStatus::NoAddress | AtemStatus::Off);
        let key = parts::Key::main(t("integrations.connect", "Connect")).enabled(!typed.trim().is_empty() && new);
        let (field, clicked) = parts::field_row(
            ui,
            "atem address",
            t("integrations.atem.address", "Address"),
            t("integrations.atem.address.note", "The ATEM\u{2019}s IP address, as ATEM Setup shows it."),
            typed,
            (false, "192.168.10.240"),
            200.0,
            Some(key),
        );
        let entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        let typed = typed.trim().to_owned();
        if (clicked || entered) && !typed.is_empty() && new {
            view.ask(Page::Atem, &["atem", "connect", &typed]);
        }
        if !address.is_empty() {
            let on = status != AtemStatus::Off;
            let note = t("integrations.atem.use.note", "Off keeps the address and connects to nothing.");
            if switch_row(ui, "atem use", t("integrations.atem.use", "Use this ATEM"), note, on) {
                view.ask(Page::Atem, &["atem", if on { "off" } else { "on" }]);
            }
        }
    });
    let about = if view.atem.model.is_empty() {
        t("integrations.atem.on.about", "As it says itself")
    } else {
        &view.atem.model
    };
    parts::card(ui, t("integrations.atem.on.title", "On the ATEM"), about, None, |ui| {
        if status != AtemStatus::Connected {
            parts::note(
                ui,
                t(
                    "integrations.atem.on.waiting",
                    "Its model, its video standard and the check of its keyer show here once the ATEM is connected.",
                ),
            );
            return;
        }
        let names = [
            t("integrations.atem.model", "Model"),
            t("integrations.atem.standard", "Video standard"),
            t("integrations.atem.graphics", "Our graphics"),
            t("integrations.atem.check.keyer", "Keyer"),
            t("integrations.atem.check.fill", "Fill input"),
            t("integrations.atem.check.key", "Key input"),
            t("integrations.atem.check.premultiplied", "Pre Multiplied Key"),
        ];
        let room = names_room(ui, &names);
        found_line(ui, names[0], room, &view.atem.model, Tone::Good);
        let standard = match view.atem.warnings.is_empty() {
            true => view.atem.format.clone(),
            false if view.atem.format.is_empty() => view.atem.warnings.join(" "),
            false => format!("{}. {}", view.atem.format, view.atem.warnings.join(" ")),
        };
        let tone = if view.atem.warnings.is_empty() { Tone::Good } else { Tone::Care };
        found_line(ui, names[1], room, &standard, tone);
        match view.atem.on_air {
            Some(true) => found_line(ui, names[2], room, t("integrations.atem.graphics.on", "On air"), Tone::Live),
            Some(false) => found_line(ui, names[2], room, t("integrations.atem.graphics.off", "Off air"), Tone::Off),
            None => found_line(ui, names[2], room, t("integrations.atem.not_known", "Not known yet"), Tone::Off),
        }
        for check in &view.atem.checks {
            let name = match check.of {
                CheckOf::Keyer => names[3],
                CheckOf::Fill => names[4],
                CheckOf::Key => names[5],
                CheckOf::Premultiplied => names[6],
            };
            match &check.found {
                Found::Right(words) => found_line(ui, name, room, words, Tone::Good),
                Found::Wrong(words) => found_line(ui, name, room, words, Tone::Care),
                Found::NotKnown => {
                    found_line(ui, name, room, t("integrations.atem.not_known", "Not known yet"), Tone::Off)
                }
            }
        }
        ui.add_space(8.0);
    });
    let on = view.atem.allowed.iter().filter(|(_, on)| *on).count();
    let about = match on {
        0 => t("integrations.may.none", "All off: it is only read").to_owned(),
        n => tn("integrations.may.count", n as u64, "{n} on", "{n} on", &[]),
    };
    let mut clicked = None;
    parts::card(ui, t("integrations.may.title", "What SoftPresenter may do"), &about, None, |ui| {
        parts::note(
            ui,
            t(
                "integrations.atem.may.note",
                "Each kind of action is off until you turn it on here. Whatever is on, SoftPresenter never changes the ATEM\u{2019}s video standard, or its stream\u{2019}s address and key.",
            ),
        );
        let all: Vec<May> = view
            .atem
            .allowed
            .iter()
            .map(|(switch, on)| {
                let (name, what) = atem_switch_words(*switch);
                May { word: switch.word(), name, what, on: *on }
            })
            .collect();
        clicked = switches(ui, "atem may", &all).map(|at| (all[at].word, all[at].on));
        ui.add_space(6.0);
    });
    if let Some((word, on)) = clicked {
        view.ask(Page::Atem, &["atem", if on { "forbid" } else { "allow" }, word]);
    }
}

/// The mixer's six switches: the word `mixer allow` takes, its name and what it lets through.
fn mixer_mays(allow: mixer::Allow) -> [May<'static>; 6] {
    [
        May {
            word: "mutes",
            name: t("integrations.mixer.may.mutes", "Mutes"),
            what: t("integrations.mixer.may.mutes.what", "Mute and unmute channels."),
            on: allow.mutes,
        },
        May {
            word: "levels",
            name: t("integrations.mixer.may.levels", "Levels"),
            what: t("integrations.mixer.may.levels.what", "Move a channel\u{2019}s level, never above the ceiling."),
            on: allow.levels,
        },
        May {
            word: "pan",
            name: t("integrations.mixer.may.pan", "Pan"),
            what: t("integrations.mixer.may.pan.what", "Move a channel left or right."),
            on: allow.pan,
        },
        May {
            word: "softkeys",
            name: t("integrations.mixer.may.softkeys", "Soft keys"),
            what: t(
                "integrations.mixer.may.softkeys.what",
                "Press the mixer\u{2019}s soft keys, only when a person asks.",
            ),
            on: allow.soft_keys,
        },
        May {
            word: "scenes",
            name: t("integrations.mixer.may.scenes", "Scenes"),
            what: t("integrations.mixer.may.scenes.what", "Recall a scene, only when a person asks."),
            on: allow.scenes,
        },
        May {
            word: "masters",
            name: t("integrations.mixer.may.masters", "Outputs and groups"),
            what: t(
                "integrations.mixer.may.masters.what",
                "Let rules and macros change outputs, mute groups and DCAs too. Never Main LR.",
            ),
            on: allow.masters,
        },
    ]
}

/// A number of dB as its field shows it: `0`, `-6`, `-4.5`.
fn db_typed(db: f32) -> String {
    if db.fract() == 0.0 { format!("{db:.0}") } else { format!("{db:.1}") }
}

/// Settings › Integrations › Allen & Heath CQ: the connection (its status says who holds the desk), its
/// channels as last read, what SoftPresenter may send with the level ceiling, and the mics that
/// follow the camera.
fn mixer_page(ui: &mut egui::Ui, view: &mut View) {
    if page_head(ui, Mark::Initials("CQ"), CQ, mixer_state(view), mixer_about()) {
        close(view);
        return;
    }
    let status = view.mixer.status;
    let address = view.mixer.address.clone();
    let wanted = view.mixer.wanted;
    parts::card(ui, t("integrations.connection.title", "Connection"), &mixer_state(view).1, None, |ui| {
        if let Some(refused) = view.refused_on(Page::Mixer) {
            warn(ui, refused);
        }
        // The status says who holds the desk: SoftPresenter when connected, another program when
        // it is taken. (A line of its own for it, under this one, said it again until 19 Dec.)
        let name = t("integrations.mixer.status", "Status");
        let room = names_room(ui, &[name]);
        let tone = match status {
            mixer::Status::Connected => Tone::Good,
            mixer::Status::Off | mixer::Status::Connecting | mixer::Status::Reading => Tone::Off,
            _ => Tone::Care,
        };
        found_line(ui, name, room, status.said(), tone);
        ui.add_space(8.0);
        let typed = view.typed.mixer_address.get_or_insert_with(|| address.clone());
        let let_go = wanted && typed.trim() == address;
        let wordings = [t("integrations.mixer.let_go", "Let Go"), t("integrations.connect", "Connect")];
        let key = match let_go {
            true => parts::Key::plain(wordings[0]),
            false => parts::Key::main(wordings[1]).enabled(!typed.trim().is_empty()),
        };
        let key = key.as_wide_as(&wordings);
        let (field, clicked) = parts::field_row(
            ui,
            "mixer address",
            t("integrations.mixer.address", "Address"),
            t(
                "integrations.mixer.address.note",
                "The mixer\u{2019}s IP address. Works with the CQ-12T, CQ-18T and CQ-20B. The mixer takes one control connection: while SoftPresenter holds it, another program can\u{2019}t.",
            ),
            typed,
            (false, "192.168.10.150"),
            200.0,
            Some(key),
        );
        let entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        let typed = typed.trim().to_owned();
        if let_go && clicked {
            super::ask_to_disconnect(ui, "mixer");
        } else if (clicked || entered) && !let_go && !typed.is_empty() {
            view.ask(Page::Mixer, &["mixer", "connect", &typed]);
        }
    });
    if answered(
        ui,
        "mixer",
        t("integrations.mixer.let_go.ask", "Let go of the mixer?"),
        t(
            "integrations.mixer.let_go.note",
            "SoftPresenter stops muting and unmuting, and another program can take the mixer\u{2019}s connection. Connect takes it back.",
        ),
        t("integrations.mixer.let_go", "Let Go"),
    ) {
        view.ask(Page::Mixer, &["mixer", "disconnect", "--yes"]);
    }
    channels_card(ui, view);
    let on = mixer_mays(view.mixer.allow).iter().filter(|may| may.on).count();
    let about = match on {
        0 => t("integrations.may.none", "All off: it is only read").to_owned(),
        n => tn("integrations.may.count", n as u64, "{n} on", "{n} on", &[]),
    };
    let mut asks: Vec<Vec<String>> = Vec::new();
    let kept = db_typed(view.mixer.ceiling_db);
    let allow = view.mixer.allow;
    let typed = &mut view.typed;
    parts::card(ui, t("integrations.may.title", "What SoftPresenter may do"), &about, None, |ui| {
        let all = mixer_mays(allow);
        if let Some(at) = switches(ui, "mixer may", &all) {
            let on = if all[at].on { "off" } else { "on" };
            asks.push(vec!["mixer".to_owned(), "allow".to_owned(), all[at].word.to_owned(), on.to_owned()]);
        }
        let ceiling = typed.ceiling.get_or_insert_with(|| kept.clone());
        let number = ceiling.trim().replace('\u{2212}', "-").replace(',', ".");
        let changed = number.parse::<f32>().is_ok_and(|db| db_typed(db) != kept);
        let key = parts::Key::plain(t("integrations.mixer.ceiling.set", "Set")).enabled(changed);
        let (field, clicked) = parts::field_row(
            ui,
            "mixer ceiling",
            t("integrations.mixer.ceiling", "Level ceiling, in dB"),
            t(
                "integrations.mixer.ceiling.note",
                "No level above this is ever sent, whoever asks. 0 unless you change it; the mixer\u{2019}s own top is 10.",
            ),
            ceiling,
            (false, "0"),
            80.0,
            Some(key),
        );
        let entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        if (clicked || entered) && changed {
            asks.push(vec!["mixer".to_owned(), "ceiling".to_owned(), number]);
            typed.ceiling = None;
        } else if !field.has_focus() && !changed {
            typed.ceiling = None;
        }
    });
    follow_card(ui, view, &mut asks);
    for words in asks {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        view.ask(Page::Mixer, &words);
    }
}

/// The mixer's channels as last read, never changed from here: each on one line (two across
/// where there is room) with its name, whether it is open or muted, and its level.
fn channels_card(ui: &mut egui::Ui, view: &View) {
    let channels = &view.mixer.channels;
    let about = match channels.len() {
        0 => String::new(),
        n => tn("integrations.mixer.channels.count", n as u64, "{n} read", "{n} read", &[]),
    };
    parts::card(ui, t("integrations.mixer.channels.title", "Channels"), &about, None, |ui| {
        if channels.is_empty() {
            parts::note(
                ui,
                t(
                    "integrations.mixer.channels.none",
                    "The channels show here, with their mutes and levels, once SoftPresenter holds the mixer\u{2019}s connection.",
                ),
            );
            return;
        }
        const BETWEEN: f32 = 24.0;
        const LINE_HIGH: f32 = 30.0;
        let width = ui.available_width();
        let across = if width >= 2.0 * 260.0 + BETWEEN { 2 } else { 1 };
        let each = (width - BETWEEN * (across - 1) as f32) / across as f32;
        let down = channels.len().div_ceil(across);
        let (place, _) = ui.allocate_exact_size(vec2(width, down as f32 * LINE_HIGH), Sense::hover());
        let (open, muted) = (
            t("integrations.mixer.channel.open", "Open").to_uppercase(),
            t("integrations.mixer.channel.muted", "Muted").to_uppercase(),
        );
        let caps = crate::studio::fixed_semibold(11.0);
        let state_wide = crate::studio::widest(ui, &[open.as_str(), muted.as_str()], &caps) + 14.0;
        let level_wide = crate::studio::widest(ui, &["\u{2212}88.8 dB"], &fixed(11.5));
        for (at, channel) in channels.iter().enumerate() {
            // Down the first column, then the second, as a desk's strips are read.
            let (column, line) = (at / down, at % down);
            let left = place.min.x + column as f32 * (each + BETWEEN);
            let top = place.min.y + line as f32 * LINE_HIGH;
            let row = Rect::from_min_size(pos2(left, top), vec2(each, LINE_HIGH));
            let painter = ui.painter();
            painter.hline(row.x_range(), row.min.y + 0.5, Stroke::new(1.0, LINE));
            let middle = row.center().y;
            let label = parts::one_line(ui, &channel.label, fixed(11.5), TEXT_DIM, 62.0);
            painter.galley(pos2(row.min.x, middle - label.size().y / 2.0), label, TEXT_DIM);
            let level = crate::studio_cards::level_words(channel.level_db);
            let level = parts::one_line(ui, &level, fixed(11.5), TEXT_DIM, level_wide);
            let level_left = row.max.x - level.size().x;
            painter.galley(pos2(level_left, middle - level.size().y / 2.0), level, TEXT_DIM);
            let state_left = row.max.x - level_wide - 12.0 - state_wide;
            let (words, ink) = if channel.muted { (&muted, TEXT_FAINT) } else { (&open, TEXT) };
            crate::studio::paint_light(painter, pos2(state_left + 3.5, middle), (!channel.muted).then_some(GOOD));
            let state = parts::one_line(ui, words, caps.clone(), ink, state_wide - 14.0);
            painter.galley(pos2(state_left + 14.0, middle - state.size().y / 2.0), state, ink);
            let name_left = row.min.x + 66.0;
            let (name, ink) = match channel.name.is_empty() {
                true => ("\u{2014}", TEXT_FAINT),
                false => (channel.name.as_str(), TEXT),
            };
            let name =
                parts::one_line(ui, name, FontId::proportional(13.0), ink, (state_left - 10.0 - name_left).max(20.0));
            painter.galley(pos2(name_left, middle - name.size().y / 2.0), name, ink);
        }
        ui.add_space(10.0);
        parts::note(
            ui,
            t(
                "integrations.mixer.channels.note",
                "Read from the mixer, and never changed from this page. A stereo pair set as linked is one line.",
            ),
        );
    });
}

/// The follow rule: the key that turns mixer automations on and off, then for each camera of
/// the switcher the channels it opens and the ones it closes, typed as numbers.
fn follow_card(ui: &mut egui::Ui, view: &mut View, asks: &mut Vec<Vec<String>>) {
    let rows = view.mixer.follow.clone();
    let (automations, mutes, cameras_known) =
        (view.mixer.automations, view.mixer.allow.mutes, view.mixer.cameras_known);
    let typed = &mut view.typed.follow;
    let about = if automations { t("settings.on", "On") } else { t("settings.off", "Off") };
    parts::card(ui, t("integrations.mixer.follow.title", "Mics follow the camera"), about, None, |ui| {
        let note = t(
            "integrations.mixer.automations.note",
            "On: when the ATEM\u{2019}s program changes camera, the rows below open and close mics. Off stops every automatic step at once.",
        );
        if switch_row(
            ui,
            "mixer automations",
            t("integrations.mixer.automations", "Mixer automations"),
            note,
            automations,
        ) {
            let on = if automations { "off" } else { "on" };
            asks.push(vec!["mixer".to_owned(), "automation".to_owned(), on.to_owned()]);
        }
        if automations && !mutes {
            ui.add_space(4.0);
            warn(ui, t("integrations.mixer.follow.no_mutes", "Nothing is sent yet: turn Mutes on above."));
        }
        if rows.is_empty() {
            ui.add_space(4.0);
            parts::note(
                ui,
                t(
                    "integrations.mixer.follow.none",
                    "Connect the ATEM, in its own page, and its cameras are listed here, each with the mics it opens and closes.",
                ),
            );
            return;
        }
        let width = ui.available_width();
        let field_wide = ((width - 150.0 - 20.0) / 2.0).clamp(90.0, 170.0);
        let (opens_left, closes_left) = (width - 2.0 * field_wide - 10.0, width - field_wide);
        let caps = |ui: &mut egui::Ui, at: f32, words: &str, top: f32, room: f32| {
            let galley = parts::one_line(ui, &words.to_uppercase(), fixed(10.5), TEXT_FAINT, room);
            ui.painter().galley(pos2(at, top), galley, TEXT_FAINT);
        };
        let (head, _) = ui.allocate_exact_size(vec2(width, 26.0), Sense::hover());
        ui.painter().hline(head.x_range(), head.min.y + 0.5, Stroke::new(1.0, LINE));
        let top = head.min.y + 9.0;
        caps(ui, head.min.x, t("integrations.mixer.follow.camera", "Camera on program"), top, opens_left - 10.0);
        caps(ui, head.min.x + opens_left, t("integrations.mixer.follow.opens", "Opens"), top, field_wide);
        caps(ui, head.min.x + closes_left, t("integrations.mixer.follow.closes", "Closes"), top, field_wide);
        let hint = t(
            "integrations.mixer.follow.hint",
            "Channel numbers, apart by commas: 1, 2. Also st1, usb or bt. Empty changes nothing.",
        );
        for row in &rows {
            let kept = (row.opens.clone(), row.closes.clone());
            let now = typed.entry(row.input).or_insert_with(|| kept.clone());
            let (place, _) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
            let name = match row.name.is_empty() {
                true => tf("integrations.mixer.follow.input", "Input {n}", &[("n", &row.input.to_string())]),
                false => format!("{} \u{b7} {}", row.input, row.name),
            };
            let name = parts::one_line(ui, &name, FontId::proportional(13.0), TEXT, opens_left - 10.0);
            ui.painter().galley(pos2(place.min.x, place.center().y - name.size().y / 2.0), name, TEXT);
            let field =
                |left: f32| Rect::from_min_size(pos2(place.min.x + left, place.min.y + 4.0), vec2(field_wide, 32.0));
            let opens = parts::field(ui, field(opens_left), &mut now.0, false, "").hint(hint);
            let closes = parts::field(ui, field(closes_left), &mut now.1, false, "").hint(hint);
            let left = opens.lost_focus() || closes.lost_focus();
            let held = opens.has_focus() || closes.has_focus();
            let same = |one: &str, other: &str| {
                crate::studio_cards::channels_typed(one) == crate::studio_cards::channels_typed(other)
            };
            let changed = !same(&now.0, &kept.0) || !same(&now.1, &kept.1);
            if left && changed {
                asks.push(crate::studio_cards::follow_command(row.input, &now.0, &now.1));
            } else if !held && !left {
                // As kept: what was typed and refused, or changed from elsewhere, shows as it is.
                *now = kept;
            }
        }
        ui.add_space(8.0);
        let note = match cameras_known {
            true => t(
                "integrations.mixer.follow.note",
                "Type channel numbers, apart by commas. A camera with both empty changes nothing. Main LR, outputs and scenes are never touched by this rule.",
            ),
            false => t(
                "integrations.mixer.follow.note.no_atem",
                "The ATEM isn\u{2019}t connected, so only the cameras with a row are listed. Main LR, outputs and scenes are never touched by this rule.",
            ),
        };
        parts::note(ui, note);
    });
}

/// Settings › Integrations › Stream Deck: the decks plugged in, each with its switch; the keys
/// as the deck shows them, at its own shape; whose pages they are; and how bright they are.
fn deck_page(ui: &mut egui::Ui, view: &mut View) {
    if page_head(ui, Mark::Logo(Logo::StreamDeck), DECK, deck_state(view), deck_about()) {
        close(view);
        return;
    }
    lead(
        ui,
        t(
            "integrations.deck.lead",
            "A Stream Deck plugged into this computer runs the show with no other program between: Next, Previous, Clear, your props and macros, each key with its words.",
        ),
    );
    let mut asks: Vec<Vec<String>> = Vec::new();
    let decks = view.deck.decks.clone();
    let about = match decks.len() {
        0 => String::new(),
        n => tn("integrations.deck.count", n as u64, "{n} plugged in", "{n} plugged in", &[]),
    };
    let refused = view.refused_on(Page::Deck).map(str::to_owned);
    let looking = view.deck.looking;
    parts::card(ui, t("integrations.deck.decks.title", "Decks"), &about, None, |ui| {
        if let Some(refused) = &refused {
            warn(ui, refused);
        }
        if decks.is_empty() {
            use crate::streamdeck::Looking;
            parts::note(
                ui,
                match looking {
                    Looking::Yes => t(
                        "integrations.deck.none",
                        "No Stream Deck is plugged in. Plug one in, and it is listed here for you to switch on.",
                    ),
                    Looking::NotOnThisSystem => t(
                        "integrations.deck.not_here",
                        "For now SoftPresenter talks to a Stream Deck itself on Linux only. The keys below show what a deck would have.",
                    ),
                    Looking::TestCopy => t(
                        "integrations.deck.test_copy",
                        "This is a test copy, which leaves the church\u{2019}s Stream Deck alone.",
                    ),
                },
            );
        }
        for deck in &decks {
            let serial = tf("integrations.deck.serial", "Serial {serial}", &[("serial", &deck.serial)]);
            let stands = match (deck.on, deck.page) {
                (false, _) => {
                    t("integrations.deck.left_alone", "left alone, for another program such as Companion").to_owned()
                }
                (true, Some((page, pages))) => tf(
                    "integrations.deck.on_page",
                    "showing page {page} of {pages}",
                    &[("page", &page.to_string()), ("pages", &pages.to_string())],
                ),
                (true, None) if deck.used_by.is_some() => tf(
                    "integrations.deck.used_by",
                    "{program} is using it. SoftPresenter takes it once {program} closes",
                    &[("program", deck.used_by.as_deref().unwrap_or_default())],
                ),
                (true, None) => match deck.not_opened {
                    Some(NotOpened::NotAllowed) => t(
                        "integrations.deck.not_allowed",
                        "couldn\u{2019}t be opened: this account may not use it. Unplug it and plug it in again",
                    ),
                    Some(NotOpened::NotSpoken) => {
                        t("integrations.deck.not_spoken", "SoftPresenter doesn\u{2019}t work with this model yet")
                    }
                    Some(NotOpened::Failed) => {
                        t("integrations.deck.not_opened", "couldn\u{2019}t be opened. Unplug it and plug it in again")
                    }
                    None => t("integrations.deck.opening", "being opened"),
                }
                .to_owned(),
            };
            let note = format!("{serial} \u{b7} {stands}");
            if switch_row(ui, &format!("deck {}", deck.serial), &deck.model, &note, deck.on) {
                let word = if deck.on { "off" } else { "on" };
                asks.push(vec!["deck".to_owned(), word.to_owned(), deck.serial.clone()]);
            }
        }
        if !decks.is_empty() {
            ui.add_space(4.0);
            parts::note(
                ui,
                t(
                    "integrations.deck.switch.note",
                    "SoftPresenter uses a deck once you switch it on. Off, it leaves the deck alone, so Companion or the deck\u{2019}s own program can have it. The choice is kept.",
                ),
            );
        }
    });
    let pages = view.deck.pages.len().max(1);
    view.typed.deck_page = view.typed.deck_page.min(pages - 1);
    let shown = view.typed.deck_page;
    let automatic = view.deck.automatic;
    let about = match automatic {
        true => t("integrations.deck.keys.automatic", "Built from the show"),
        false => t("integrations.deck.keys.own", "Your own"),
    };
    let mut turn: Option<usize> = None;
    let kept = view.deck.brightness;
    let mut bright = view.typed.brightness.unwrap_or(kept);
    let mut slid: Option<egui::Response> = None;
    let deck = &view.deck;
    parts::card(ui, t("integrations.deck.keys.title", "Keys"), about, None, |ui| {
        let dim = !decks.is_empty() && decks.iter().all(|deck| !deck.on);
        deck_picture(ui, deck, shown, dim);
        if pages > 1 {
            let page_name = deck.pages.get(shown).map(|page| page.name.as_str()).unwrap_or_default();
            let lead = tf(
                "integrations.deck.page_shown",
                "Page {page} of {pages}: {name}",
                &[("page", &(shown + 1).to_string()), ("pages", &pages.to_string()), ("name", page_name)],
            );
            let keys = [
                parts::Key::plain(t("integrations.deck.page.previous", "Previous Page")).enabled(shown > 0),
                parts::Key::plain(t("integrations.deck.page.next", "Next Page")).enabled(shown + 1 < pages),
            ];
            match parts::keys_line(ui, "deck pages shown", &lead, &keys) {
                Some(0) => turn = Some(shown.saturating_sub(1)),
                Some(1) => turn = Some(shown + 1),
                _ => {}
            }
        }
        let note = match automatic {
            true => t(
                "integrations.deck.pages.automatic",
                "Built from the show: Previous, Next and Clear, then your props and macros, kept up to date as they change.",
            ),
            false => t(
                "integrations.deck.pages.own",
                "Your own keys. Reset lets them go and builds the pages from the show again.",
            ),
        };
        let keys = [parts::Key::plain(t("integrations.deck.reset", "Reset")).enabled(!automatic)];
        if parts::keys_row(ui, "deck reset", t("integrations.deck.pages", "Pages"), note, None, &keys) == Some(0) {
            super::ask_to_disconnect(ui, "deck reset");
        }
        let note = t("integrations.deck.brightness.note", "How bright the keys are, on every deck.");
        parts::row(ui, t("integrations.deck.brightness", "Brightness"), note, vec2(190.0, 24.0), |ui, place| {
            let mut inside = ui.new_child(
                egui::UiBuilder::new().max_rect(place).layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            inside.spacing_mut().slider_width = 120.0;
            slid = Some(inside.add(egui::Slider::new(&mut bright, 0..=100).suffix("%")).hint(note));
        });
    });
    if let Some(slid) = slid {
        if slid.changed() {
            view.typed.brightness = Some(bright);
        }
        if view.typed.brightness.is_some() && !slid.dragged() && !slid.has_focus() {
            if bright != kept {
                asks.push(vec!["deck".to_owned(), "brightness".to_owned(), bright.to_string()]);
            }
            view.typed.brightness = None;
        }
    }
    if let Some(turn) = turn {
        view.typed.deck_page = turn;
    }
    if answered(
        ui,
        "deck reset",
        t("integrations.deck.reset.ask", "Reset the Stream Deck\u{2019}s keys?"),
        &crate::home::cant_undo(t(
            "integrations.deck.reset.note",
            "Your own keys are let go, and the pages are built from the show again.",
        )),
        t("integrations.deck.reset", "Reset"),
    ) {
        asks.push(vec!["deck".to_owned(), "clear".to_owned()]);
    }
    for words in asks {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        view.ask(Page::Deck, &words);
    }
}

/// The keys of one page as the deck has them: its own shape (an XL's four rows of eight), each
/// key a square in its colour with its words, an empty place darker, and a lit key edged in the
/// colour of what is on screen. `dim` while every deck is left alone.
fn deck_picture(ui: &mut egui::Ui, deck: &DeckView, shown: usize, dim: bool) {
    const BETWEEN: f32 = 6.0;
    let (columns, rows) = (deck.columns.max(1), deck.rows.max(1));
    let width = ui.available_width();
    let cell = ((width - BETWEEN * (columns - 1) as f32) / columns as f32).min(62.0).floor();
    let high = cell * rows as f32 + BETWEEN * (rows - 1) as f32;
    let (place, _) = ui.allocate_exact_size(vec2(width, high), Sense::hover());
    let mut painter = ui.painter().clone();
    if dim {
        painter.set_opacity(0.45);
    }
    let page = deck.pages.get(shown);
    for at in 0..columns * rows {
        let corner =
            place.min + vec2((at % columns) as f32 * (cell + BETWEEN), (at / columns) as f32 * (cell + BETWEEN));
        let rect = Rect::from_min_size(corner, vec2(cell, cell));
        let key = page.and_then(|page| page.keys.iter().find(|key| key.at == at));
        let fill = match key {
            Some(key) => key.color.map_or(BUTTON, |[r, g, b]| Color32::from_rgb(r, g, b)),
            None => PANEL,
        };
        painter.rect_filled(rect, crate::studio::RADIUS, fill);
        let Some(key) = key else { continue };
        if key.on {
            painter.rect_stroke(rect, crate::studio::RADIUS, Stroke::new(2.0, TALLY), egui::StrokeKind::Inside);
        }
        if key.label.trim().is_empty() {
            continue;
        }
        // Dark words on a light key, as the deck draws them.
        let [r, g, b, _] = fill.to_array();
        let light = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b) > 150.0;
        let ink = if light { Color32::from_rgb(0x14, 0x14, 0x14) } else { TEXT };
        // The words at the largest size that holds their longest word on the key whole (a row
        // that is too long is otherwise broken inside a word); a word longer than the key even at
        // the smallest is broken where it must be, never drawn over the next key.
        let room = cell - 6.0;
        let longest = |size: f32| {
            key.label
                .split_whitespace()
                .map(|word| painter.layout_no_wrap(word.to_owned(), FontId::proportional(size), ink).size().x)
                .fold(0.0, f32::max)
        };
        let size = [10.5, 9.5, 8.5, 7.5].into_iter().find(|size| longest(*size) <= room).unwrap_or(8.5);
        let mut job = egui::text::LayoutJob::simple(key.label.clone(), FontId::proportional(size), ink, room);
        job.halign = egui::Align::Center;
        job.wrap.max_rows = 3;
        let words = painter.layout_job(job);
        painter.galley(pos2(rect.center().x, rect.center().y - words.size().y / 2.0), words, ink);
    }
    ui.add_space(12.0);
}
