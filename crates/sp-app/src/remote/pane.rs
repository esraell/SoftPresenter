//! Settings › Phone remote, in the cards and rows of the other Settings pages: Connect a phone
//! (the first password, then the code to scan and the address to type), the pages connected now,
//! the devices remembered, then Remote Control (switching it off, the password, and under Port and
//! certificate the port and the certificate's fingerprint). Every hint is a line on the page,
//! never only under the pointer.
//!
//! The code holds the page's address in figures and nothing else ([`PhoneDoor`]): a photo of it
//! lets nobody in, and it stands only here.

use egui::{FontId, Rect, Sense, pos2, vec2};

use super::{PhoneDoor, Request, View};
use crate::home::settings::parts;
use crate::i18n::{t, tf, tn};
use crate::quick_help::Hint;
use crate::studio::{CARE, Flat, TEXT, TEXT_DIM, TEXT_FAINT};

/// How long the words for `gone` seconds ago stay right: until the next minute, hour or day.
fn ago_lasts(gone: u64) -> std::time::Duration {
    let step = match gone {
        0..=3599 => 60,
        3600..=86_399 => 3600,
        _ => 86_400,
    };
    std::time::Duration::from_secs(step - gone % step)
}

/// How long ago a time in seconds since 1970 was, in words; the page is drawn again when they
/// change.
fn ago(ui: &egui::Ui, seconds: u64) -> String {
    let now = super::auth::now_seconds();
    let gone = now.saturating_sub(seconds);
    ui.ctx().request_repaint_after(ago_lasts(gone));
    match gone {
        0..=59 => t("remote.ago.now", "just now").to_owned(),
        60..=3599 => tf("remote.ago.minutes", "{n} min ago", &[("n", &crate::i18n::count(gone / 60))]),
        3600..=86_399 => tf("remote.ago.hours", "{n} h ago", &[("n", &crate::i18n::count(gone / 3600))]),
        _ => tn("remote.ago.days", gone / 86_400, "{n} days ago", "{n} days ago", &[]),
    }
}

/// The date of a time in seconds since 1970, in the computer's own time zone, in the language's
/// way of writing it (a format from its table).
fn day(seconds: u64) -> String {
    crate::when::local_at(seconds as i64)
        .map(|at| crate::when::written(t("remote.day.format", "%-d %b %Y"), &at))
        .unwrap_or_default()
}

/// How wide a password field is, and the port's.
const FIELD_WIDTH: f32 = 190.0;
const PORT_WIDTH: f32 = 96.0;

pub fn pane(ui: &mut egui::Ui, view: &mut View) {
    // What the last change did, or why it couldn't, above the cards, whichever card it came from.
    if let Some((said, problem)) = &view.said {
        let tone = if *problem { crate::cli_install::Tone::Trouble } else { crate::cli_install::Tone::Good };
        parts::said_line(ui, Some((tone, said)), "");
    }
    connect_card(ui, view);
    connected_card(ui, view);
    devices_card(ui, view);
    remote_card(ui, view);
    super::overlays::card(ui, view);
}

/// Connect a phone: first a password, typed once, with Turn On; while Remote Control is on, the
/// code a phone scans with what to do in three steps, and the address to type instead. With no
/// code to show it says why.
fn connect_card(ui: &mut egui::Ui, view: &mut View) {
    parts::card(ui, t("remote.connect", "Connect a phone"), "", None, |ui| {
        if !view.on {
            if view.hashing && !view.has_password {
                setting_row(ui);
            } else if view.has_password {
                let turn_on = t("remote.connect.turn_on", "Turn On");
                let note = t("remote.connect.off", "Turn it on, and a code to scan stands here.");
                let off = t("remote.off", "Remote Control is off.");
                parts::row(ui, off, note, parts::key_size(ui, turn_on), |ui, place| {
                    if main_key(ui, place, "remote turn on", turn_on).hint(note).clicked() {
                        view.request = Some(Request::Switch(true));
                    }
                });
            } else {
                first_password(ui, view);
            }
            return;
        }
        match view.door.clone() {
            PhoneDoor::Open(address) => {
                code_and_steps(ui, view, &address);
                // The figures in the code can be those of another network (a VPN's); the name
                // still finds this computer then.
                if view.address.as_ref().is_some_and(|name| *name != address) {
                    let words = t("remote.connect.else", "If the page doesn\u{2019}t open, type the address below.");
                    parts::note(ui, words);
                }
            }
            PhoneDoor::HereOnly => parts::note(
                ui,
                t(
                    "remote.connect.here",
                    "Remote Control listens on this computer only, so no phone can connect. \u{201c}sp remote listen network\u{201d} lets phones in again.",
                ),
            ),
            PhoneDoor::NoNetwork => parts::note(
                ui,
                t(
                    "remote.connect.no_network",
                    "No address for a code was found: this computer is on no network, or on one without a router.",
                ),
            ),
            PhoneDoor::Off => {}
        }
        let label = match view.door {
            PhoneDoor::Open(_) => t("remote.connect.type", "Or type this address in the phone\u{2019}s browser"),
            // (A network with no router gives no address for a code, but the name works on it.)
            PhoneDoor::HereOnly | PhoneDoor::NoNetwork => t("remote.open", "Open"),
            PhoneDoor::Off => return,
        };
        if let Some(address) = view.address.clone() {
            address_row(ui, view, label, &address);
        }
    });
}

/// The one key of the page to press next, in the main look.
fn main_key(ui: &egui::Ui, place: Rect, salt: &str, words: &str) -> egui::Response {
    let id = ui.scope_id().with(salt);
    crate::studio::flat_button(ui, place, id, words, FontId::proportional(12.5), Flat::Main, true)
}

/// "Setting the password…", while it is being kept.
fn setting_row(ui: &mut egui::Ui) {
    let setting = t("remote.password.setting", "Setting the password\u{2026}");
    parts::row(ui, t("remote.password", "Password"), setting, vec2(0.0, 32.0), |_, _| {});
}

/// The first password: typed once, so Show lets it be read, and Turn On (or Return) keeps it and
/// switches Remote Control on. The three stand under the row's words where they don't fit beside.
fn first_password(ui: &mut egui::Ui, view: &mut View) {
    let (show, hide) = (t("remote.connect.show", "Show"), t("remote.connect.hide", "Hide"));
    let turn_on = t("remote.connect.turn_on", "Turn On");
    let show_size = parts::key_size(ui, show).max(parts::key_size(ui, hide));
    let turn_on_size = parts::key_size(ui, turn_on);
    let label = t("remote.connect.choose", "Choose a password");
    let note = t("remote.connect.choose.note", "At least 10 letters, figures or signs. Every phone types it once.");
    let mut pressed = false;
    let mut draw = |ui: &mut egui::Ui, place: Rect| {
        let show_place = Rect::from_min_size(place.min + vec2(0.0, 1.0), show_size);
        let words = if view.password_shown { hide } else { show };
        let hint = t("quickhelp.remote.show", "Show the password as you type it, or hide it.");
        if parts::key(ui, show_place, ui.scope_id().with("remote password show"), words, false).hint(hint).clicked() {
            view.password_shown = !view.password_shown;
        }
        let last = Rect::from_min_size(pos2(place.max.x - turn_on_size.x, place.min.y + 1.0), turn_on_size);
        let typed =
            Rect::from_min_max(pos2(show_place.max.x + 8.0, place.min.y), pos2(last.min.x - 8.0, place.min.y + 32.0));
        let field = parts::field(ui, typed, &mut view.password, !view.password_shown, "");
        pressed = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        field.hint(note);
        let hint = t("quickhelp.remote.turn_on", "Keep this password and switch Remote Control on.");
        pressed |= main_key(ui, last, "remote password first", turn_on).hint(hint).clicked();
    };
    let keys = show_size.x + turn_on_size.x + 16.0;
    let width = ui.available_width();
    if width - 16.0 - parts::LABEL_ROOM >= keys + FIELD_WIDTH {
        parts::row(ui, label, note, vec2(keys + FIELD_WIDTH, 32.0), draw);
    } else {
        parts::row(ui, label, note, vec2(0.0, 0.0), |_, _| {});
        let (line, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
        let wide = width.min(keys + FIELD_WIDTH + 120.0);
        draw(ui, Rect::from_min_max(pos2(line.max.x - wide, line.min.y), line.max));
        ui.add_space(12.0);
    }
    if pressed {
        turn_on_with_password(view);
    }
    parts::note(
        ui,
        t(
            "remote.connect.then",
            "Then a code to scan stands here. The phone has to be on the same network as this computer.",
        ),
    );
}

/// The code on its white plate, and what to do with it in three steps beside it.
fn code_and_steps(ui: &mut egui::Ui, view: &mut View, address: &str) {
    const BESIDE: f32 = 24.0;
    const NUMBER: f32 = 20.0;
    const BETWEEN: f32 = 12.0;
    let Some(code) = view.code_for(address) else { return };
    let steps = [
        (
            t("remote.connect.scan", "Scan the code with the phone\u{2019}s camera, and open the link"),
            t("remote.connect.network", "The phone has to be on the same network as this computer."),
        ),
        (
            t("remote.connect.warning", "Go on past the browser\u{2019}s warning"),
            t(
                "remote.connect.warning.why",
                "It comes because this computer made its own certificate. The phone may word it as \u{201c}not private\u{201d}.",
            ),
        ),
        (
            t("remote.connect.password", "Type the password"),
            t(
                "remote.connect.remembered",
                "The phone is remembered until you forget it here or this computer gets another address.",
            ),
        ),
    ];
    let width = ui.available_width();
    let room = (width - CODE - BESIDE - NUMBER).max(80.0);
    let set = steps.map(|(what, why)| {
        let what = parts::lines(ui, what, crate::studio::semibold(13.0), TEXT, room, 18.0);
        let why = parts::lines(ui, why, FontId::proportional(12.5), TEXT_FAINT, room, 18.0);
        (what, why)
    });
    let tall = set.iter().map(|(what, why)| what.size().y + why.size().y).sum::<f32>() + BETWEEN * 2.0;
    let (place, _) = ui.allocate_exact_size(vec2(width, CODE.max(tall) + 18.0), Sense::hover());
    let middle = place.min.y + 4.0 + CODE.max(tall) / 2.0;
    paint_code(ui, code, pos2(place.min.x + CODE / 2.0, middle));
    let left = place.min.x + CODE + BESIDE;
    let mut top = middle - tall / 2.0;
    for (at, (what, why)) in set.into_iter().enumerate() {
        let number = parts::one_line(ui, &(at + 1).to_string(), crate::studio::fixed_semibold(13.0), TEXT_DIM, NUMBER);
        ui.painter().galley(pos2(left, top + (18.0 - number.size().y) / 2.0), number, TEXT_DIM);
        let (what_tall, why_tall) = (what.size().y, why.size().y);
        ui.painter().galley(pos2(left + NUMBER, top), what, TEXT);
        ui.painter().galley(pos2(left + NUMBER, top + what_tall), why, TEXT_FAINT);
        top += what_tall + why_tall + BETWEEN;
    }
}

/// How large the code's white plate is.
const CODE: f32 = 198.0;

/// A code on its white plate, `middle` its middle, with four modules of white round it as a
/// camera asks. Its modules are whole pixels of the screen, so none is blurred or wider.
fn paint_code(ui: &egui::Ui, code: &sp_render::WaitingCode, middle: egui::Pos2) {
    ui.painter().rect_filled(Rect::from_center_size(middle, vec2(CODE, CODE)), 10.0, egui::Color32::WHITE);
    let pixels = ui.ctx().pixels_per_point();
    let across = code.modules();
    let module = (CODE * pixels / (across + 8) as f32).floor().max(1.0) / pixels;
    let whole = |at: f32| (at * pixels).round() / pixels;
    let half = module * across as f32 / 2.0;
    let corner = pos2(whole(middle.x - half), whole(middle.y - half));
    let mut dark = egui::Mesh::default();
    for y in 0..across {
        for x in (0..across).filter(|x| code.dark(*x, y)) {
            let at = corner + vec2(x as f32, y as f32) * module;
            dark.add_colored_rect(Rect::from_min_size(at, vec2(module, module)), egui::Color32::BLACK);
        }
    }
    ui.painter().add(egui::Shape::mesh(dark));
}

/// Remote Control: its switch while it is on (off, Connect a phone has the key), the password
/// once there is one, and, folded, the port and the certificate.
fn remote_card(ui: &mut egui::Ui, view: &mut View) {
    parts::card(ui, t("remote.title", "Remote Control"), "", None, |ui| {
        if view.on {
            let note = t("remote.off.note", "Off closes every page at once.");
            let label = t("remote.turn_on", "Turn on Remote Control");
            parts::row(ui, label, note, parts::on_off_size(ui), |ui, place| {
                if parts::on_off(ui, place, ui.scope_id().with("remote on"), true).hint(note).clicked() {
                    view.request = Some(Request::Switch(false));
                }
            });
        }
        if view.has_password {
            password(ui, view);
        }
        parts::fold(ui, "remote more", t("remote.more", "Port and certificate"), folded_open(), |ui| {
            port_row(ui, view);
            certificate(ui, view);
        });
    });
}

/// Testing aid: `SOFTPRESENTER_CAPTURE_PREFERENCES=remote-more` opens the page with Port and
/// certificate folded out.
fn folded_open() -> bool {
    crate::testing_aids::capture_var("SOFTPRESENTER_CAPTURE_PREFERENCES").is_some_and(|page| page == "remote-more")
}

/// `label`, then the address in the fixed-width face with Copy; the address by figures as its line.
/// Where the address and Copy don't fit beside the row's words, the address goes on a line of its
/// own under them, whole.
fn address_row(ui: &mut egui::Ui, view: &View, label: &str, address: &str) {
    let copy = t("remote.copy", "Copy");
    let key = parts::key_size(ui, copy);
    let font = crate::studio::fixed_semibold(12.5);
    let wide = ui.painter().layout_no_wrap(address.to_owned(), font.clone(), crate::studio::TEXT).size().x;
    let whole = vec2(wide.ceil() + 14.0, 24.0);
    let beside = whole.x + 8.0 + key.x + parts::LABEL_ROOM <= ui.available_width();
    let note = view
        .address_ip
        .as_ref()
        .map(|ip| {
            tf(
                "remote.by_ip",
                "By address: {ip}. The browser warns again if the computer's address changes; the name above doesn't.",
                &[("ip", ip)],
            )
        })
        .unwrap_or_default();
    let tag = |ui: &egui::Ui, at: Rect, font: FontId| {
        ui.painter().rect_filled(at, 6.0, crate::studio::SELECTED);
        let galley = parts::one_line(ui, address, font, crate::studio::TEXT, at.width() - 14.0);
        ui.painter().galley(pos2(at.min.x + 7.0, at.center().y - galley.size().y / 2.0), galley, crate::studio::TEXT);
    };
    let mut copied = false;
    let control = if beside { vec2(whole.x + 8.0 + key.x, 30.0) } else { key };
    parts::row(ui, label, &note, control, |ui, place| {
        if beside {
            tag(ui, Rect::from_min_size(place.min + vec2(0.0, 3.0), whole), font.clone());
        }
        let key_place = Rect::from_min_size(pos2(place.max.x - key.x, place.min.y), key);
        copied = parts::key(ui, key_place, ui.scope_id().with("remote copy"), copy, false)
            .hint(t("quickhelp.remote.copy", "Copy the address, to send it to another device."))
            .clicked();
    });
    if !beside {
        let width = ui.available_width();
        let (line, _) = ui.allocate_exact_size(vec2(width, whole.y), Sense::hover());
        // Smaller, rather than cut short, where even a line of its own is too narrow for it.
        let size = (12.5 * (width - 15.0) / wide).clamp(10.0, 12.5);
        let wide = wide * size / 12.5;
        let at = Rect::from_min_size(line.min, vec2((wide.ceil() + 14.0).min(width), whole.y));
        tag(ui, at, crate::studio::fixed_semibold(size));
        ui.add_space(12.0);
    }
    if copied {
        ui.ctx().copy_text(address.to_owned());
    }
}

/// The port, typed and used with Use or Return.
fn port_row(ui: &mut egui::Ui, view: &mut View) {
    let use_words = t("remote.port.use", "Use");
    let key = parts::key_size(ui, use_words);
    let range = t("remote.port.range", "A port is a number from 1024 to 65535.");
    parts::row(ui, t("remote.port", "Port"), range, vec2(PORT_WIDTH + 8.0 + key.x, 32.0), |ui, place| {
        let field = parts::field(ui, Rect::from_min_size(place.min, vec2(PORT_WIDTH, 32.0)), &mut view.port, false, "");
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let key_place = Rect::from_min_size(place.min + vec2(PORT_WIDTH + 8.0, 1.0), key);
        if parts::key(ui, key_place, ui.scope_id().with("remote port use"), use_words, false).hint(range).clicked()
            || entered
        {
            match view.port.trim().parse::<u16>() {
                Ok(port) if port >= 1024 => view.request = Some(Request::Port(port)),
                _ => view.said = Some((range.to_owned(), true)),
            }
        }
    });
}

/// The certificate's key fingerprint, to check against what a browser shows, in two lines of
/// sixteen pairs, then Make a New Certificate.
fn certificate(ui: &mut egui::Ui, view: &mut View) {
    let Some(fingerprint) = view.fingerprint.clone() else { return };
    let about = t(
        "remote.fingerprint.about",
        "The browser warns the first time, as nobody but this computer vouches for its certificate. Check that the key fingerprint is this one before going on (docs/remote-api.md says how). A certificate made again keeps the key, so this stays the same.",
    );
    parts::row(ui, t("remote.fingerprint", "Key fingerprint (SHA-256)"), about, vec2(0.0, 0.0), |_, _| {});
    let pairs: Vec<&str> = fingerprint.split(':').collect();
    let half = pairs.len().div_ceil(2);
    let lines: Vec<String> = pairs.chunks(half.max(1)).map(|line| line.join(":")).collect();
    parts::code(ui, &lines.join("\n"));
    ui.add_space(12.0);
    let make = t("remote.new_certificate", "Make a New Certificate");
    let hint = t("remote.new_certificate.hint", "A new key too: devices see a new fingerprint and a warning again");
    parts::row(ui, make, hint, parts::key_size(ui, make), |ui, place| {
        if parts::key(ui, place, ui.scope_id().with("remote new certificate"), make, false).hint(hint).clicked() {
            view.request = Some(Request::NewCertificate);
        }
    });
}

/// The password once there is one: a row with Change Password…, or, changing, the two fields with
/// Cancel and Change Password; "Setting the password…" while it is kept; a saved one too short
/// to be safe, and wrong ones tried lately.
fn password(ui: &mut egui::Ui, view: &mut View) {
    if view.password_short {
        short_warning(ui);
    }
    let forgets = t("remote.password.forgets", "A new password forgets every device: each signs in again with it.");
    if view.hashing {
        setting_row(ui);
    } else if view.changing {
        password_fields(ui, view, forgets);
    } else {
        let change = t("remote.password.change_open", "Change Password\u{2026}");
        parts::row(ui, t("remote.password", "Password"), forgets, parts::key_size(ui, change), |ui, place| {
            if parts::key(ui, place, ui.scope_id().with("remote password change"), change, false)
                .hint(forgets)
                .clicked()
            {
                view.changing = true;
            }
        });
    }
    if view.wrong > 0 {
        parts::coloured_note(ui, &wrong_words(view.wrong), if view.wrong >= 3 { CARE } else { TEXT_FAINT });
    }
}

/// How many wrong tries came in the last hour, under the password: wrong pairing codes are
/// counted with wrong passwords, by the same guard, so the words name both.
pub(super) fn wrong_words(wrong: usize) -> String {
    match wrong {
        1 => t("remote.wrong.one", "A wrong password or pairing code was tried in the last hour.").to_owned(),
        n => tf(
            "remote.wrong.many",
            "{n} wrong passwords or pairing codes were tried in the last hour.",
            &[("n", &crate::i18n::count(n as u64))],
        ),
    }
}

/// "The saved password is shorter than…", in amber, above the password's rows.
fn short_warning(ui: &mut egui::Ui) {
    let words = tf(
        "remote.password.saved_short",
        "The saved password is shorter than {n} characters, which is too easy to guess. Set a new one.",
        &[("n", &super::auth::SHORTEST_PASSWORD.to_string())],
    );
    parts::coloured_note(ui, &words, CARE);
}

/// The new password typed twice, then, on a line of their own at the right, Cancel and Change
/// Password, the one main key.
fn password_fields(ui: &mut egui::Ui, view: &mut View, forgets: &str) {
    let size = vec2(FIELD_WIDTH, 32.0);
    parts::row(ui, t("remote.password.new", "New password"), forgets, size, |ui, place| {
        parts::field(ui, place, &mut view.password, true, "").hint(forgets);
    });
    parts::row(ui, t("remote.password.again", "Again"), "", size, |ui, place| {
        parts::field(ui, place, &mut view.password_again, true, "")
            .hint(t("quickhelp.remote.again", "The same password again, to be sure it was typed right."));
    });
    let set = t("remote.password.change", "Change Password");
    let cancel = t("remote.password.cancel", "Cancel");
    let set_size = parts::key_size(ui, set);
    let cancel_size = parts::key_size(ui, cancel);
    let width = ui.available_width();
    let (line, _) = ui.allocate_exact_size(vec2(width, set_size.y), Sense::hover());
    let set_place = Rect::from_min_size(pos2(line.max.x - set_size.x, line.min.y), set_size);
    let pressed = main_key(ui, set_place, "remote password set", set)
        .hint(t("quickhelp.remote.set", "Keep this password for phones signing in."))
        .clicked();
    let cancel_place = Rect::from_min_size(pos2(set_place.min.x - 8.0 - cancel_size.x, line.min.y), cancel_size);
    if parts::key(ui, cancel_place, ui.scope_id().with("remote password cancel"), cancel, false)
        .hint(t("quickhelp.remote.cancel", "Keep the password as it was."))
        .clicked()
    {
        view.changing = false;
        view.password.clear();
        view.password_again.clear();
    }
    ui.add_space(12.0);
    if pressed {
        change_password(view);
    }
}

/// Whether the password typed is long enough; otherwise says that it isn't.
fn long_enough(view: &mut View) -> bool {
    let enough = view.password.chars().count() >= super::auth::SHORTEST_PASSWORD;
    if !enough {
        view.said = Some((
            t("remote.password.too_short", "A password needs at least 10 letters, figures or signs.").to_owned(),
            true,
        ));
    }
    enough
}

/// Asks for the first password to be kept and Remote Control switched on, when it is long enough.
fn turn_on_with_password(view: &mut View) {
    if long_enough(view) {
        view.request = Some(Request::FirstPassword(std::mem::take(&mut view.password)));
        view.password_shown = false;
    }
}

/// Asks for the password typed, when the two agree and it is long enough; otherwise says why not.
fn change_password(view: &mut View) {
    if view.password != view.password_again {
        view.said = Some((t("remote.password.differ", "The two passwords differ.").to_owned(), true));
    } else if long_enough(view) {
        view.request = Some(Request::Password(std::mem::take(&mut view.password)));
        view.password_again.clear();
        view.changing = false;
    }
}

/// The pages open now, each with where it is and since when, and Disconnect.
fn connected_card(ui: &mut egui::Ui, view: &mut View) {
    let listed = !view.pages.is_empty();
    let about =
        if listed { t("remote.connected.about", "Disconnect closes a page; the device stays remembered") } else { "" };
    parts::card(ui, t("remote.connected.title", "Connected now"), about, None, |ui| {
        if !listed {
            let none = if view.on {
                t("remote.connected.none", "No page is connected.")
            } else {
                t("remote.off", "Remote Control is off.")
            };
            parts::note(ui, none);
        }
        let disconnect = t("remote.page.disconnect", "Disconnect");
        for page in view.pages.clone() {
            let since = page.since.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            let note = tf(
                "remote.page.since",
                "{ip} · since {ago}",
                &[("ip", &page.ip.to_string()), ("ago", &ago(ui, since))],
            );
            parts::row(ui, &page.name, &note, parts::key_size(ui, disconnect), |ui, place| {
                if parts::key(ui, place, ui.scope_id().with(("remote disconnect", page.id)), disconnect, false)
                    .hint(t(
                        "quickhelp.remote.disconnect",
                        "Close this device\u{2019}s connection. It stays remembered.",
                    ))
                    .clicked()
                {
                    view.request = Some(Request::Disconnect(page.id));
                }
            });
        }
    });
}

/// The devices that signed in, each with when it was first and last seen and Forget; Forget All
/// at the heading's right when there are two or more.
fn devices_card(ui: &mut egui::Ui, view: &mut View) {
    let listed = !view.devices.is_empty();
    let about =
        if listed { t("remote.devices.about", "A device forgotten signs in again with the password") } else { "" };
    let all = (view.devices.len() > 1).then(|| t("remote.devices.forget_all", "Forget All"));
    let forget_all = parts::card_with_key(ui, t("remote.devices.title", "Devices remembered"), about, all, |ui| {
        if !listed {
            parts::note(ui, t("remote.devices.none", "None yet: a device is remembered when it signs in."));
        }
        let forget = t("remote.device.forget", "Forget");
        for device in view.devices.clone() {
            let note = tf(
                "remote.device.seen",
                "First seen {day} · last seen {ago} · {ip}",
                &[("day", &day(device.first_seen)), ("ago", &ago(ui, device.last_seen)), ("ip", &device.ip)],
            );
            parts::row(ui, &device.name, &note, parts::key_size(ui, forget), |ui, place| {
                if parts::key(ui, place, ui.scope_id().with(("remote forget", &device.id)), forget, false)
                    .hint(t("quickhelp.remote.forget", "Forget this device. It signs in again next time."))
                    .clicked()
                {
                    view.request = Some(Request::Forget(device.id.clone()));
                }
            });
        }
    });
    if forget_all {
        view.request = Some(Request::ForgetAll);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Draws the page twice (the second with every size known) in a page `width` wide, with what
    /// the pointer did in `events` on the second, and gives the words drawn and where.
    fn drawn(ctx: &egui::Context, view: &mut View, width: f32, events: Vec<egui::Event>) -> Vec<(String, Rect)> {
        let mut words = Vec::new();
        for round in 0..2 {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 3000.0))),
                events: if round == 1 { events.clone() } else { Vec::new() },
                ..egui::RawInput::default()
            };
            let output = ctx.run_ui(raw, |ui| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| pane(ui, view));
            });
            words = words_of(&output);
            output.drop_without_applying_deltas();
        }
        words
    }

    /// Every piece of words a frame drew, and where.
    fn words_of(output: &egui::FullOutput) -> Vec<(String, Rect)> {
        fn walk(shape: &egui::Shape, into: &mut Vec<(String, Rect)>) {
            match shape {
                egui::Shape::Text(text) => into.push((text.galley.text().to_owned(), text.visual_bounding_rect())),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, into)),
                _ => {}
            }
        }
        let mut into = Vec::new();
        output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut into));
        into
    }

    /// Clicks the words `name` where the page draws them (the last place, when there are several).
    fn click(ctx: &egui::Context, view: &mut View, name: &str) {
        let words = drawn(ctx, view, 740.0, vec![]);
        let at = words.iter().rev().find(|(said, _)| said == name).map(|(_, rect)| rect.center());
        let at = at.unwrap_or_else(|| panic!("{name} isn't drawn"));
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        drawn(ctx, view, 740.0, vec![egui::Event::PointerMoved(at), press(true)]);
        drawn(ctx, view, 740.0, vec![press(false)]);
    }

    fn device(id: &str, name: &str, ip: &str) -> super::super::auth::Device {
        let now = super::super::auth::now_seconds();
        super::super::auth::Device {
            id: id.to_owned(),
            name: name.to_owned(),
            token: String::new(),
            first_seen: now,
            last_seen: now,
            ip: ip.to_owned(),
            role: super::super::policy::Role::Control,
        }
    }

    fn view() -> View {
        View { port: "4316".to_owned(), ..View::default() }
    }

    /// On, with a password, a page connected and two devices remembered.
    fn busy() -> View {
        View {
            on: true,
            has_password: true,
            address: Some("https://church-mac.local:4316".to_owned()),
            address_ip: Some("https://192.168.1.20:4316".to_owned()),
            door: PhoneDoor::Open("https://192.168.1.20:4316".to_owned()),
            fingerprint: Some(vec!["3F"; 32].join(":")),
            pages: vec![super::super::server::Page {
                id: 7,
                device: "one".to_owned(),
                name: "Safari on an iPhone".to_owned(),
                ip: std::net::IpAddr::from([192, 168, 1, 31]),
                since: std::time::SystemTime::now(),
            }],
            devices: vec![
                device("one", "Safari on an iPhone", "192.168.1.31"),
                device("two", "Chrome on a laptop", "192.168.1.40"),
            ],
            ..view()
        }
    }

    fn has(words: &[(String, Rect)], wanted: &str) -> bool {
        words.iter().any(|(said, _)| said == wanted)
    }

    /// The first look: a password asked for once, Turn On beside it, and no code. Turn On keeps
    /// the password and asks for the remote to go on; too short a one is said and asks nothing.
    #[test]
    fn phone_remote_begins_with_a_password_typed_once_and_turn_on() {
        let ctx = crate::studio::tests::styled();
        let mut view = view();
        let words = drawn(&ctx, &mut view, 740.0, vec![]);
        let cards = ["Connect a phone", "Connected now", "Devices remembered", "Remote Control", "Overlays"];
        let tops = cards.map(|title| {
            words.iter().find(|(said, _)| said == title).unwrap_or_else(|| panic!("{title}: {words:?}")).1.min.y
        });
        assert!(tops.is_sorted(), "in this order: {tops:?}");
        assert!(has(&words, "Choose a password") && has(&words, "Show") && has(&words, "Turn On"));
        assert!(has(&words, "Remote Control is off."));
        assert!(has(&words, "None yet: a device is remembered when it signs in."));
        for not_yet in ["Again", "Password", "Turn on Remote Control", "Type the password", "Open"] {
            assert!(!has(&words, not_yet), "{not_yet}");
        }
        // The port and the certificate are folded away.
        assert!(has(&words, "Port and certificate") && !has(&words, "Port"));
        assert_eq!(code_modules(&ctx, &mut view), 0, "no code before the password");
        click(&ctx, &mut view, "Turn On");
        assert_eq!(view.request, None);
        assert_eq!(view.said.take().map(|said| said.1), Some(true), "too short is said, as a problem");
        // Show lets it be read, and says Hide then; typed out of sight it is dots.
        view.password = "lanterns-on-the-harbour".to_owned();
        assert!(!has(&drawn(&ctx, &mut view, 740.0, vec![]), "lanterns-on-the-harbour"));
        click(&ctx, &mut view, "Show");
        let words = drawn(&ctx, &mut view, 740.0, vec![]);
        assert!(has(&words, "lanterns-on-the-harbour") && has(&words, "Hide") && !has(&words, "Show"));
        click(&ctx, &mut view, "Turn On");
        assert_eq!(view.request.take(), Some(Request::FirstPassword("lanterns-on-the-harbour".to_owned())));
        assert!(view.password.is_empty() && !view.password_shown, "it isn't kept here once asked");
        // While it is being kept, and then off with a password: one key turns it on.
        view.hashing = true;
        assert!(has(&drawn(&ctx, &mut view, 740.0, vec![]), "Setting the password\u{2026}"));
        view.hashing = false;
        view.has_password = true;
        assert!(!has(&drawn(&ctx, &mut view, 740.0, vec![]), "Choose a password"));
        click(&ctx, &mut view, "Turn On");
        assert_eq!(view.request.take(), Some(Request::Switch(true)));
        assert_eq!(code_modules(&ctx, &mut view), 0, "no code while it is off");
    }

    /// How many dark modules of a code the page draws.
    fn code_modules(ctx: &egui::Context, view: &mut View) -> usize {
        fn walk(shape: &egui::Shape) -> usize {
            match shape {
                egui::Shape::Mesh(mesh) if mesh.vertices.iter().all(|at| at.color == egui::Color32::BLACK) => {
                    mesh.indices.len() / 6
                }
                egui::Shape::Vec(shapes) => shapes.iter().map(walk).sum(),
                _ => 0,
            }
        }
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(740.0, 3000.0))),
            ..egui::RawInput::default()
        };
        let output = ctx.run_ui(raw, |ui| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| pane(ui, view));
        });
        let modules = output.shapes.iter().map(|clipped| walk(&clipped.shape)).sum();
        output.drop_without_applying_deltas();
        modules
    }

    /// While it is on the code stands in the first card, all of it, with three steps beside it.
    /// It is the code of the address in figures: nothing on the page that lets anyone in is in
    /// it. With no address a phone could open there is no code, and the card says which.
    #[test]
    fn the_code_holds_the_address_and_without_one_the_card_says_why() {
        let ctx = crate::studio::tests::styled();
        const OTHERWISE: &str = "If the page doesn\u{2019}t open, type the address below.";
        let mut view = View { password: "lanterns-on-the-harbour".to_owned(), ..busy() };
        let words = drawn(&ctx, &mut view, 740.0, vec![]);
        for said in [
            "Go on past the browser\u{2019}s warning",
            "Type the password",
            "Or type this address in the phone\u{2019}s browser",
            OTHERWISE,
        ] {
            assert!(has(&words, said), "{said}");
        }
        let held = crate::room_screen::code_of("https://192.168.1.20:4316").expect("a code");
        let dark = (0..held.modules()).flat_map(|y| (0..held.modules()).map(move |x| (x, y)));
        let dark = dark.filter(|(x, y)| held.dark(*x, *y)).count();
        assert_eq!(code_modules(&ctx, &mut view), dark);
        assert_eq!(view.code_for("https://192.168.1.20:4316"), Some(&held));
        for (door, why) in [
            (PhoneDoor::HereOnly, "Remote Control listens on this computer only"),
            (PhoneDoor::NoNetwork, "No address for a code was found"),
        ] {
            view.door = door;
            let words = drawn(&ctx, &mut view, 740.0, vec![]);
            assert!(words.iter().any(|(said, _)| said.starts_with(why)), "{why}");
            assert!(!has(&words, "Type the password"), "{why}");
            assert_eq!(code_modules(&ctx, &mut view), 0, "{why}");
            // The address by name stays: it works on a network with no router too.
            assert!(has(&words, "https://church-mac.local:4316") && has(&words, "Copy"), "{why}");
            assert!(!has(&words, OTHERWISE), "{why}");
        }
        // With neither a name nor an address there is nothing to type.
        view.address = None;
        view.address_ip = None;
        assert!(!has(&drawn(&ctx, &mut view, 740.0, vec![]), "Copy"));
        // With no name the address to type is the code's own, and trying it is no help.
        view.door = PhoneDoor::Open("https://192.168.1.20:4316".to_owned());
        view.address = Some("https://192.168.1.20:4316".to_owned());
        assert!(!has(&drawn(&ctx, &mut view, 740.0, vec![]), OTHERWISE));
    }

    #[test]
    fn the_overlays_card_switches_the_pages_on_for_this_computer_and_pairs_a_browser_source() {
        use super::super::overlays::{Ask, CardView};
        let ctx = crate::studio::tests::styled();
        // Off, with Remote Control off: its switch (the page's one Off), and how another computer comes in.
        let mut view = view();
        let words = drawn(&ctx, &mut view, 740.0, vec![]);
        for said in
            ["Overlays", "On this computer", "For a browser source on another computer, turn on Remote Control above."]
        {
            assert!(has(&words, said), "{said}");
        }
        assert!(!has(&words, "Pair an Overlay") && !has(&words, "Open"));
        click(&ctx, &mut view, "Off");
        assert_eq!(view.request, Some(Request::Overlays(Ask::Local(true))));
        // On, with Remote Control on: the address of the list with Copy, and the pairing.
        let mut view = View {
            overlays: CardView {
                local: true,
                address: Some("http://127.0.0.1:4317/overlay/".to_owned()),
                remote: Some("https://church-mac.local:4316/overlay/".to_owned()),
                pairing: None,
            },
            ..busy()
        };
        let words = drawn(&ctx, &mut view, 740.0, vec![]);
        assert!(has(&words, "http://127.0.0.1:4317/overlay/") && has(&words, "On another computer"));
        click(&ctx, &mut view, "Pair an Overlay");
        assert_eq!(view.request, Some(Request::Overlays(Ask::Pair(true))));
        // A pairing open: its code, said on the page, and Close.
        view.overlays.pairing = Some(("482913".to_owned(), 97));
        view.request = None;
        let words = drawn(&ctx, &mut view, 740.0, vec![]);
        assert!(has(&words, "Code 482913") && !has(&words, "Pair an Overlay"));
        click(&ctx, &mut view, "Close");
        assert_eq!(view.request, Some(Request::Overlays(Ask::Pair(false))));
        // In every language it fits the narrowest page, the address whole.
        for language in crate::i18n::Language::ALL {
            crate::i18n::with_language(language, || {
                let drawn = drawn(&ctx, &mut view, 490.0, vec![]);
                for (words, rect) in drawn.iter().filter(|(w, _)| !w.is_empty()) {
                    assert!(rect.max.x <= 490.5, "{language:?}: \u{201c}{words}\u{201d} ends at {}", rect.max.x);
                }
                assert!(has(&drawn, "http://127.0.0.1:4317/overlay/"), "{language:?}");
            });
        }
    }

    #[test]
    fn phone_remote_shows_the_address_pages_and_devices_while_on() {
        let ctx = crate::studio::tests::styled();
        let mut view = View { password_short: true, wrong: 3, ..busy() };
        let words = drawn(&ctx, &mut view, 740.0, vec![]);
        assert!(has(&words, "https://church-mac.local:4316") && has(&words, "Copy"));
        assert!(words.iter().any(|(said, _)| said.starts_with("By address: https://192.168.1.20:4316.")));
        assert!(has(&words, "Turn on Remote Control") && has(&words, "Change Password\u{2026}"));
        assert!(words.iter().any(|(said, _)| said.starts_with("The saved password is shorter than 10 characters")));
        assert!(has(&words, "3 wrong passwords or pairing codes were tried in the last hour."));
        assert!(has(&words, "DISCONNECT CLOSES A PAGE; THE DEVICE STAYS REMEMBERED"));
        assert!(has(&words, "A DEVICE FORGOTTEN SIGNS IN AGAIN WITH THE PASSWORD"));
        assert!(has(&words, "Disconnect") && has(&words, "Forget") && has(&words, "Forget All"));
        assert!(!has(&words, "Again"), "the fields show only once Change Password… is chosen");
    }

    #[test]
    fn phone_remote_keys_ask_the_app_what_they_asked_before() {
        let ctx = crate::studio::tests::styled();
        let mut view = busy();
        click(&ctx, &mut view, "On");
        assert_eq!(view.request.take(), Some(Request::Switch(false)), "On switches it off");
        click(&ctx, &mut view, "Disconnect");
        assert_eq!(view.request.take(), Some(Request::Disconnect(7)));
        click(&ctx, &mut view, "Forget All");
        assert_eq!(view.request.take(), Some(Request::ForgetAll));
        click(&ctx, &mut view, "Forget");
        assert_eq!(view.request.take(), Some(Request::Forget("two".to_owned())));
        // Change Password… opens the two fields, and Cancel closes them.
        click(&ctx, &mut view, "Change Password\u{2026}");
        assert!(view.changing);
        click(&ctx, &mut view, "Cancel");
        assert!(!view.changing);
        click(&ctx, &mut view, "Change Password\u{2026}");
        view.password = "short".to_owned();
        view.password_again = "short".to_owned();
        click(&ctx, &mut view, "Change Password");
        assert_eq!(view.request, None);
        assert_eq!(view.said.take().map(|said| said.1), Some(true), "too short is said, as a problem");
        view.password = "lanterns-on-the-harbour".to_owned();
        view.password_again = "lanterns-on-the-harbour".to_owned();
        click(&ctx, &mut view, "Change Password");
        assert_eq!(view.request.take(), Some(Request::Password("lanterns-on-the-harbour".to_owned())));
        assert!(view.password.is_empty() && view.password_again.is_empty(), "neither is kept once asked");
        assert!(!view.changing);
        // Under Port and certificate: the port, and a new certificate.
        click(&ctx, &mut view, "Port and certificate");
        view.port = "80".to_owned();
        click(&ctx, &mut view, "Use");
        assert_eq!((view.request.take(), view.said.take().map(|said| said.1)), (None, Some(true)));
        view.port = "4320".to_owned();
        click(&ctx, &mut view, "Use");
        assert_eq!(view.request.take(), Some(Request::Port(4320)));
        click(&ctx, &mut view, "Make a New Certificate");
        assert_eq!(view.request.take(), Some(Request::NewCertificate));
    }

    #[test]
    fn phone_remote_password_fields_take_what_is_typed() {
        let ctx = crate::studio::tests::styled();
        let mut view = View { changing: true, ..busy() };
        let words = drawn(&ctx, &mut view, 740.0, vec![]);
        let again = words.iter().find(|(said, _)| said == "Again").map(|(_, rect)| rect.center().y).expect("Again");
        // The field is at the row's right end, inside the card's margin.
        let at = egui::pos2(740.0 - 18.0 - FIELD_WIDTH / 2.0, again);
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        drawn(&ctx, &mut view, 740.0, vec![egui::Event::PointerMoved(at), press(true)]);
        drawn(&ctx, &mut view, 740.0, vec![press(false)]);
        drawn(&ctx, &mut view, 740.0, vec![egui::Event::Text("harbour".to_owned())]);
        assert_eq!(view.password_again, "harbour");
        assert!(view.password.is_empty());
        // The first password's field, between Show and Turn On.
        let mut view = super::tests::view();
        let words = drawn(&ctx, &mut view, 740.0, vec![]);
        let place = |wanted: &str| words.iter().find(|(said, _)| said == wanted).expect(wanted).1;
        let at = egui::pos2((place("Show").max.x + place("Turn On").min.x) / 2.0, place("Turn On").center().y);
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        drawn(&ctx, &mut view, 740.0, vec![egui::Event::PointerMoved(at), press(true)]);
        drawn(&ctx, &mut view, 740.0, vec![press(false)]);
        drawn(&ctx, &mut view, 740.0, vec![egui::Event::Text("lanterns-on-the-harbour".to_owned())]);
        assert_eq!(view.password, "lanterns-on-the-harbour");
    }

    #[test]
    fn phone_remote_fits_the_narrowest_settings_page() {
        use crate::i18n::Language;
        for language in Language::ALL {
            crate::i18n::with_language(language, || {
                let ctx = crate::studio::tests::styled();
                let mut view = View {
                    address: Some("https://a-rather-long-computer-name-for-a-church.local:4316".to_owned()),
                    password_short: true,
                    wrong: 4,
                    changing: true,
                    ..busy()
                };
                // The least Settings window leaves its page 490 wide.
                let drawn = drawn(&ctx, &mut view, 490.0, vec![]);
                for (words, rect) in drawn.iter().filter(|(w, _)| !w.is_empty()) {
                    assert!(rect.max.x <= 490.5, "{language:?}: \u{201c}{words}\u{201d} ends at {}", rect.max.x);
                }
                let place = |wanted: &str| drawn.iter().find(|(said, _)| said == wanted).map(|(_, rect)| *rect);
                // The address is never cut short: on a line of its own where it must be.
                let address =
                    place("https://a-rather-long-computer-name-for-a-church.local:4316").expect("the address");
                // Whole, at least: as wide as all of it at the least size it may take.
                let whole = ctx.fonts_mut(|fonts| {
                    let text = "https://a-rather-long-computer-name-for-a-church.local:4316".to_owned();
                    fonts.layout_no_wrap(text, crate::studio::fixed_semibold(10.0), egui::Color32::WHITE).size().x
                });
                assert!(address.width() >= whole - 1.0, "{language:?}: the address is cut at {}", address.width());
                assert!(address.max.x <= 490.5);
                // A row with a field keeps its height: the next row starts under its words.
                let forgets =
                    t("remote.password.forgets", "A new password forgets every device: each signs in again with it.");
                let (note, again) =
                    (place(forgets).expect("the note"), place(t("remote.password.again", "Again")).expect("Again"));
                assert!(
                    again.min.y > note.max.y + 12.0,
                    "{language:?}: Again at {} under a note ending at {}",
                    again.min.y,
                    note.max.y
                );
                // The code's steps stand beside it, clear of its plate and of the address under it.
                let scan = t("remote.connect.scan", "Scan the code with the phone\u{2019}s camera, and open the link");
                let last = t(
                    "remote.connect.remembered",
                    "The phone is remembered until you forget it here or this computer gets another address.",
                );
                let (scan, last) = (place(scan).expect("step 1"), place(last).expect("step 3"));
                assert!(scan.min.x >= 18.0 + CODE, "{language:?}: {scan:?}");
                assert!(last.max.y <= address.min.y, "{language:?}: {last:?} over {address:?}");
                // Before there is a password: its field and two keys, and what comes then.
                let mut first = super::tests::view();
                let drawn = super::tests::drawn(&ctx, &mut first, 490.0, vec![]);
                for (words, rect) in drawn.iter().filter(|(words, _)| !words.is_empty()) {
                    assert!(rect.max.x <= 490.5, "{language:?}: \u{201c}{words}\u{201d} ends at {}", rect.max.x);
                }
            });
        }
    }

    /// The page is drawn again when the words for how long ago something was change, not before.
    #[test]
    fn how_long_ago_is_right_until_the_next_minute_hour_or_day() {
        let lasts = |gone| ago_lasts(gone).as_secs();
        assert_eq!([lasts(0), lasts(59), lasts(60), lasts(90)], [60, 1, 60, 30]);
        assert_eq!([lasts(3599), lasts(3600), lasts(5400)], [1, 3600, 1800]);
        assert_eq!([lasts(86_399), lasts(86_400), lasts(90_000)], [1, 86_400, 82_800]);
    }
}
