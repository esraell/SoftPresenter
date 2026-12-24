//! The overlay pages as the app holds them: whether their own listener on this computer is
//! switched on and at which port (kept in `remote/overlays.json`), the corner mark chosen, the
//! pairing opened for a browser source on another computer, `sp remote overlays …`, and their
//! card in Settings › Phone remote. The pages and the two ways they are served are
//! [`super::server::overlays`].

use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::{FontId, Rect, pos2, vec2};
use serde::{Deserialize, Serialize};

use super::policy::Role;
use super::server::overlays::{
    CUSTOM_FOLDER, EXAMPLE_HTML, LOCAL_PORT, LOGO_FILE, Local, MOST_LOGO_BYTES, custom_names, picture_kind,
};
use super::{Bridge, Remote, Request, View, auth};
use crate::control::Reply;
use crate::home::settings::parts;
use crate::i18n::{t, tf};
use crate::quick_help::Hint;

/// The file the listener's switch and port are kept in, in Remote Control's own folder: apart
/// from `settings.json`, so a SoftPresenter from before the overlay pages never drops them.
const KEPT_FILE: &str = "overlays.json";

/// What is kept of the overlay pages' own listener.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    /// Switched on: listens again when the app next opens.
    #[serde(default)]
    pub local: bool,
    #[serde(default = "local_port")]
    pub port: u16,
}

fn local_port() -> u16 {
    LOCAL_PORT
}

impl Default for Kept {
    fn default() -> Kept {
        Kept { local: false, port: LOCAL_PORT }
    }
}

/// The overlay pages' own listener and what is kept of it.
pub struct Overlays {
    /// Remote Control's own folder (none without a data folder: nothing is kept then).
    folder: Option<PathBuf>,
    kept: Kept,
    running: Option<Local>,
    /// The code of the pairing opened here for a browser source, to show until it is used, runs
    /// out or is closed. Never logged, never in a reply to a page.
    code: Option<String>,
    /// The folder of a person's own overlay pages (`overlays` in the data folder).
    custom: Option<PathBuf>,
}

impl Overlays {
    /// Reads what is kept; nothing listens yet. A file that can't be read is as none: off.
    pub fn open(folder: Option<PathBuf>) -> Overlays {
        let kept = folder
            .as_ref()
            .and_then(|folder| std::fs::read(folder.join(KEPT_FILE)).ok())
            .and_then(|bytes| serde_json::from_slice::<Kept>(&bytes).ok())
            .unwrap_or_default();
        // Remote Control's folder is `remote` in the data folder; a person's own pages are in
        // `overlays` beside it.
        let custom = folder.as_ref().and_then(|folder| folder.parent()).map(|data| data.join(CUSTOM_FOLDER));
        Overlays { folder, custom, kept, running: None, code: None }
    }

    /// The folder of a person's own overlay pages, a folder each.
    pub fn custom_folder(&self) -> Option<&Path> {
        self.custom.as_deref()
    }

    /// The person's own pages there are, by their folders' names.
    pub fn custom_pages(&self) -> Vec<String> {
        self.custom.as_deref().map(custom_names).unwrap_or_default()
    }

    /// Writes the example page into the folder of a person's own pages, as `example`, and says
    /// where. Only when asked, and never over a file that is there.
    pub fn write_example(&self) -> Result<PathBuf, String> {
        let folder = self.custom.as_ref().ok_or("There is no data folder to keep overlay pages in.")?.join("example");
        let file = folder.join("index.html");
        if file.exists() {
            return Err(format!("There is an example already: {}", file.display()));
        }
        std::fs::create_dir_all(&folder)
            .and_then(|()| std::fs::write(&file, EXAMPLE_HTML))
            .map_err(|e| format!("Could not write {}: {e}", file.display()))?;
        Ok(file)
    }

    /// Whether it was left on: it listens again once the window is there.
    #[cfg(test)]
    pub fn wanted(&self) -> bool {
        self.kept.local
    }

    pub fn is_on(&self) -> bool {
        self.running.is_some()
    }

    /// The port it listens on, or would.
    pub fn port(&self) -> u16 {
        self.running.as_ref().map_or(self.kept.port, |running| running.local.port())
    }

    /// The address of the list of pages, while it listens. Always the figures: `localhost` may
    /// be looked up as `::1`, where it doesn't listen.
    pub fn address(&self) -> Option<String> {
        self.running.as_ref().map(|running| format!("http://127.0.0.1:{}/overlay/", running.local.port()))
    }

    /// How many pages read its stream now.
    pub fn streams(&self) -> usize {
        self.running.as_ref().map_or(0, Local::streams)
    }

    fn keep(&self, kept: &Kept) -> Result<(), String> {
        let Some(folder) = &self.folder else { return Ok(()) };
        let bytes = serde_json::to_vec_pretty(kept).map_err(|e| e.to_string())?;
        auth::write_private(folder, KEPT_FILE, &bytes)
    }

    fn start(&mut self, port: u16, engine: &Arc<crate::showstate::Engine>, bridge: Bridge) -> Result<(), String> {
        self.running =
            Some(Local::start(port, engine.clone(), Box::new(bridge), self.folder.clone(), self.custom.clone())?);
        Ok(())
    }

    /// Lets the port go, and waits until it is: what is switched on next may take it.
    fn stop(&mut self) {
        if let Some(thread) = self.running.take().and_then(Local::stop) {
            let _ = thread.join();
        }
    }

    /// Switches the listener on this computer on or off, and keeps the choice. Nothing changes
    /// when it can't be kept or the port can't be had.
    pub fn switch(
        &mut self,
        on: bool,
        engine: &Arc<crate::showstate::Engine>,
        bridge: impl FnOnce() -> Bridge,
    ) -> Result<(), String> {
        if on == self.is_on() && on == self.kept.local {
            return Ok(());
        }
        let kept = Kept { local: on, ..self.kept.clone() };
        if on && !self.is_on() {
            self.start(kept.port, engine, bridge())?;
        }
        if let Err(problem) = self.keep(&kept) {
            if on && !self.kept.local {
                self.stop();
            }
            return Err(problem);
        }
        if !on {
            self.stop();
        }
        self.kept = kept;
        crate::applog::event(
            "remote",
            if on {
                "The overlay pages were switched on for this computer."
            } else {
                "The overlay pages were switched off for this computer."
            },
        );
        Ok(())
    }

    /// Listens again as it was left, once the window is there.
    pub fn start_as_kept(&mut self, engine: &Arc<crate::showstate::Engine>, bridge: impl FnOnce() -> Bridge) {
        if self.kept.local
            && !self.is_on()
            && let Err(problem) = self.start(self.kept.port, engine, bridge())
        {
            crate::applog::problem("remote", &format!("Could not switch the overlay pages on: {problem}"));
        }
    }

    /// Changes the port: kept, and listened on at once while it is on. One that can't be had
    /// changes nothing: it goes on listening where it did.
    pub fn set_port(
        &mut self,
        port: u16,
        engine: &Arc<crate::showstate::Engine>,
        bridge: impl FnOnce() -> Bridge,
    ) -> Result<(), String> {
        if (1..1024).contains(&port) || port == 0 {
            return Err(t("remote.overlays.port.low", "Choose a port from 1024 up.").to_owned());
        }
        if port == self.kept.port {
            return Ok(());
        }
        let was = self.kept.clone();
        let kept = Kept { port, ..was.clone() };
        if self.is_on() {
            // The new port is taken before the old is let go: refused, nothing has changed.
            let new = Local::start(port, engine.clone(), Box::new(bridge()), self.folder.clone(), self.custom.clone())?;
            if let Err(problem) = self.keep(&kept) {
                drop(new);
                return Err(problem);
            }
            self.stop();
            self.running = Some(new);
        } else {
            self.keep(&kept)?;
        }
        self.kept = kept;
        Ok(())
    }

    pub fn has_logo(&self) -> bool {
        self.folder.as_ref().is_some_and(|folder| folder.join(LOGO_FILE).is_file())
    }

    /// Takes the picture in `file` as the corner mark: a PNG, a JPEG or a WebP (told by its
    /// first bytes), of 2 MB at most, copied into Remote Control's own folder.
    pub fn set_logo(&mut self, file: &str) -> Result<(), String> {
        let folder = self.folder.as_ref().ok_or("There is no data folder.")?;
        let path = Path::new(file);
        if !path.is_absolute() {
            return Err("Give the picture's full path: sp remote overlays logo /path/to/logo.png".to_owned());
        }
        let size = std::fs::metadata(path).map_err(|e| format!("Could not read {file}: {e}"))?.len();
        if size > MOST_LOGO_BYTES {
            return Err(format!("{file} is larger than 2 MB: choose a smaller picture."));
        }
        let bytes = std::fs::read(path).map_err(|e| format!("Could not read {file}: {e}"))?;
        if picture_kind(&bytes).is_none() {
            return Err(format!("{file} isn't a PNG, a JPEG or a WebP picture."));
        }
        auth::write_private(folder, LOGO_FILE, &bytes)
    }

    /// Takes the corner mark away; true when there was one.
    pub fn clear_logo(&mut self) -> bool {
        self.folder.as_ref().is_some_and(|folder| std::fs::remove_file(folder.join(LOGO_FILE)).is_ok())
    }
}

/// Who wrote a song and who holds it, as the one line an overlay shows under its title: the
/// writer, then the year and the publisher. `None` when nothing is known.
pub fn song_credits(copyright: &sp_model::Copyright) -> Option<String> {
    let writer = if copyright.author.trim().is_empty() { &copyright.artist } else { &copyright.author };
    let held: Vec<&str> =
        [copyright.year.trim(), copyright.publisher.trim()].into_iter().filter(|part| !part.is_empty()).collect();
    let mut parts = Vec::new();
    if !writer.trim().is_empty() {
        parts.push(writer.trim().to_owned());
    }
    if !held.is_empty() {
        parts.push(format!("\u{a9} {}", held.join(" ")));
    }
    (!parts.is_empty()).then(|| parts.join(" \u{b7} "))
}

/// The overlay pages as their card in Settings shows them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CardView {
    /// The listener on this computer is on.
    pub local: bool,
    /// The address of its list of pages, while it is on.
    pub address: Option<String>,
    /// The address of the list of pages over Remote Control, while that is on.
    pub remote: Option<String>,
    /// The code of the pairing opened for a browser source, and the seconds it still works.
    pub pairing: Option<(String, u64)>,
}

/// What the card asks of the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Switch the listener on this computer on or off.
    Local(bool),
    /// Open a pairing for a browser source on another computer, or close it.
    Pair(bool),
}

impl Remote {
    /// The overlay pages over Remote Control: the list's address, while it is on.
    pub fn overlays_address(&self) -> Option<String> {
        self.address().map(|address| format!("{address}/overlay/"))
    }

    /// The server a browser source on another computer pairs with, or that Remote Control is off.
    fn overlays_shared(&self) -> Result<Arc<super::server::Shared>, String> {
        match (self.shared(), self.fingerprint()) {
            (Some(shared), Some(_)) => Ok(shared.clone()),
            _ => Err(t(
                "remote.overlays.pair.switch_on",
                "Turn on Remote Control first: a browser source on another computer comes in through it.",
            )
            .to_owned()),
        }
    }

    /// Refused while a browser source on another computer couldn't pair.
    pub(crate) fn overlays_may_pair(&self) -> Result<(), String> {
        self.overlays_shared().map(drop)
    }

    /// Opens a pairing to read, for a browser source; its code is kept to show in Settings.
    fn overlays_pair(&mut self) -> Result<(String, u64), String> {
        let shared = self.overlays_shared()?;
        let (code, left) = shared.open_pairing(Role::Read)?;
        crate::applog::event("remote", "A pairing was opened at the computer for an overlay: read.");
        self.overlays.code = Some(code.clone());
        Ok((code, super::whole_seconds(left)))
    }

    fn overlays_unpair(&mut self) {
        if self.overlays.code.take().is_some()
            && let Some(shared) = self.shared()
        {
            shared.close_pairing();
        }
    }

    /// The pairing opened here for a browser source, while its code still works: the code and
    /// the seconds left. Forgotten once it is used, has run out or another was opened.
    fn overlays_pairing(&mut self) -> Option<(String, u64)> {
        let left = self.pairing_left().filter(|(role, _)| *role == Role::Read).map(|(_, left)| left);
        match (self.overlays.code.clone(), left) {
            (Some(code), Some(left)) => Some((code, super::whole_seconds(left))),
            _ => {
                self.overlays.code = None;
                None
            }
        }
    }

    pub fn overlays_view(&mut self) -> CardView {
        CardView {
            local: self.overlays.is_on(),
            address: self.overlays.address(),
            remote: self.overlays_address(),
            pairing: self.overlays_pairing(),
        }
    }
}

pub(crate) const USAGE: &str =
    "remote overlays [status] | on | off | port N | pair | pair off | logo FILE | logo off | custom | custom example";

impl crate::App {
    /// Listens again for the overlay pages, if that was left on.
    pub(crate) fn overlays_start_as_kept(&mut self) {
        let (engine, bridge) = (self.remote.engine.clone(), self.remote_bridge());
        self.remote.overlays.start_as_kept(&engine, move || bridge);
    }

    /// What the card in Settings asked.
    pub(crate) fn overlays_asked(&mut self, ask: Ask) -> Result<Option<String>, String> {
        match ask {
            Ask::Local(on) => {
                let (engine, bridge) = (self.remote.engine.clone(), self.remote_bridge());
                self.remote.overlays.switch(on, &engine, move || bridge).map(|()| None)
            }
            Ask::Pair(true) => self.remote.overlays_pair().map(|_| None),
            Ask::Pair(false) => {
                self.remote.overlays_unpair();
                Ok(None)
            }
        }
    }

    /// `sp remote overlays …` (the words after `overlays`): says where the overlay pages are,
    /// switches their listener on this computer on or off, sets its port, or chooses the corner
    /// mark. At the computer only, as all of `sp remote` is. (`pair`, `pair off` and `logo off`
    /// are carried out by plan and apply: `commands::remote`.)
    pub(crate) fn remote_overlays(&mut self, words: &[String]) -> Result<Reply, String> {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let (engine, bridge) = (self.remote.engine.clone(), self.remote_bridge());
        let said = match words.as_slice() {
            [] | ["status"] => None,
            ["on"] => {
                self.remote.overlays.switch(true, &engine, move || bridge)?;
                None
            }
            ["off"] => {
                self.remote.overlays.switch(false, &engine, move || bridge)?;
                None
            }
            ["port", port] => {
                let port = port.parse::<u16>().map_err(|_| "remote overlays port N   (1024 to 65535)")?;
                self.remote.overlays.set_port(port, &engine, move || bridge)?;
                Some(format!("The overlay pages' port on this computer is {port}."))
            }
            ["custom"] | ["custom", "example"] => {
                let overlays = &self.remote.overlays;
                let mut lines = Vec::new();
                if words.len() == 2 {
                    let file = overlays.write_example()?;
                    lines.push(format!("Wrote the example page: {}", file.display()));
                }
                let folder = overlays.custom_folder().ok_or("There is no data folder to keep overlay pages in.")?;
                let pages = overlays.custom_pages();
                let base = overlays.address().map(|address| format!("{address}custom/"));
                lines.push(format!(
                    "Your own overlay pages go in {}: a folder each, with an index.html.",
                    folder.display()
                ));
                if pages.is_empty() {
                    lines.push("None yet. sp remote overlays custom example writes one to start from.".to_owned());
                }
                for page in &pages {
                    lines.push(match &base {
                        Some(base) => format!("  {page}   {base}{page}/"),
                        None => format!("  {page}"),
                    });
                }
                if base.is_none() {
                    lines
                        .push("They are served on this computer only, once it is on: sp remote overlays on".to_owned());
                }
                let listed: Vec<_> = pages
                    .iter()
                    .map(|page| {
                        serde_json::json!({"name": page, "address": base.as_ref().map(|base| format!("{base}{page}/"))})
                    })
                    .collect();
                return Ok(Reply::with(
                    lines.join("\n"),
                    serde_json::json!({"folder": folder.display().to_string(), "pages": listed}),
                ));
            }
            ["logo", file] => {
                self.remote.overlays.set_logo(file)?;
                Some("That picture is the corner mark now: /overlay/bug".to_owned())
            }
            _ => return Err(USAGE.to_owned()),
        };
        Ok(self.overlays_said(said))
    }

    /// `remote overlays pair`: the pairing opened for a browser source on another computer. Its
    /// code is said here once, as a pairing's is, and never logged.
    pub(crate) fn overlays_pair_said(&mut self) -> Result<Reply, String> {
        let (code, left) = self.remote.overlays_pair()?;
        let address = self.remote.overlays_address().unwrap_or_default();
        Ok(Reply::with(
            format!(
                "Pairing code for an overlay: {code}   (works once, for {left} s)\nOpen {address} in the browser \
                 source and type the code there (in the streaming program's Interact window). It only reads."
            ),
            serde_json::json!({"code": code, "seconds_left": left, "address": address, "role": "read"}),
        ))
    }

    /// `remote overlays pair off`: that pairing closed.
    pub(crate) fn overlays_unpair_said(&mut self) -> Reply {
        self.remote.overlays_unpair();
        self.overlays_said(Some("The overlay pairing is closed.".to_owned()))
    }

    /// `remote overlays logo off`: the corner mark's picture taken away, if one was chosen.
    pub(crate) fn overlays_logo_off(&mut self) -> Reply {
        let said = if self.remote.overlays.clear_logo() {
            "The corner mark's picture is taken away."
        } else {
            "No corner mark's picture was chosen."
        };
        self.overlays_said(Some(said.to_owned()))
    }

    /// Where the overlay pages are, after what a command did (`said`).
    fn overlays_said(&self, said: Option<String>) -> Reply {
        let overlays = &self.remote.overlays;
        let local = overlays.address();
        let remote = self.remote.overlays_address();
        let mut lines: Vec<String> = said.into_iter().collect();
        lines.push(match &local {
            Some(address) => format!("The overlay pages are on for this computer: open {address}"),
            None => "The overlay pages are off for this computer (sp remote overlays on).".to_owned(),
        });
        lines.push(match &remote {
            Some(address) => {
                format!("Over Remote Control, for another computer: {address} (pair it with sp remote overlays pair)")
            }
            None => "For another computer, switch Remote Control on (sp remote on).".to_owned(),
        });
        if overlays.is_on() {
            lines.push(format!("Pages reading now: {}", overlays.streams()));
        }
        lines.push(
            if overlays.has_logo() { "Corner mark: a picture is chosen." } else { "Corner mark: no picture." }
                .to_owned(),
        );
        Reply::with(
            lines.join("\n"),
            serde_json::json!({
                "local": {"on": overlays.is_on(), "port": overlays.port(), "address": local, "streams": overlays.streams()},
                "remote": {"address": remote},
                "logo": overlays.has_logo(),
                "pages": super::server::overlays::PAGES,
            }),
        )
    }
}

/// Overlays, in Settings › Phone remote: the pages for a streaming program on this computer
/// (their switch, and the address of their list with Copy), and the pairing for a browser
/// source on another computer.
pub fn card(ui: &mut egui::Ui, view: &mut View) {
    let about = t("remote.overlays.card.about", "For a streaming program's browser source");
    parts::card(ui, t("remote.overlays.title", "Overlays"), about, None, |ui| {
        let overlays = view.overlays.clone();
        let label = t("remote.overlays.local", "On this computer");
        let note = t(
            "remote.overlays.local.about",
            "Transparent pages of what is on screen: the words, the song, timers and live values. Only this computer can open them, without a password, and any program on it can read what they show.",
        );
        let mut clicked = false;
        parts::row(ui, label, note, parts::on_off_size(ui), |ui, place| {
            clicked = parts::on_off(ui, place, ui.scope_id().with("overlays local"), overlays.local)
                .hint(t("quickhelp.remote.overlays.local", "Serve the overlay pages to this computer only."))
                .clicked();
        });
        if clicked {
            view.request = Some(Request::Overlays(Ask::Local(!overlays.local)));
        }
        if let Some(address) = &overlays.address {
            let note = t(
                "remote.overlays.open.about",
                "The list of pages, each with an address to copy into a browser source.",
            );
            address_row(ui, "overlays copy", t("remote.open", "Open"), address, note);
        }
        let pair = t("remote.overlays.pair", "Pair an Overlay");
        let label = t("remote.overlays.remote", "On another computer");
        match (&overlays.remote, &overlays.pairing) {
            (Some(address), Some((code, left))) => {
                let close = t("remote.overlays.pair.close", "Close");
                let label = tf("remote.overlays.pair.shown", "Code {code}", &[("code", code)]);
                let note = tf(
                    "remote.overlays.pair.shown.about",
                    "Open {address} in the browser source there and type this code in its window. It works once, for {n} s more.",
                    &[("address", address), ("n", &crate::i18n::count(*left))],
                );
                parts::row(ui, &label, &note, parts::key_size(ui, close), |ui, place| {
                    if parts::key(ui, place, ui.scope_id().with("overlays pair close"), close, false)
                        .hint(t("quickhelp.remote.overlays.pair.close", "Close the pairing: the code stops working."))
                        .clicked()
                    {
                        view.request = Some(Request::Overlays(Ask::Pair(false)));
                    }
                });
            }
            (Some(address), None) => {
                let note = tf(
                    "remote.overlays.remote.about",
                    "The same pages over Remote Control, at {address}. A browser source is paired once with a code; it only reads, and is listed under Devices remembered.",
                    &[("address", address)],
                );
                parts::row(ui, label, &note, parts::key_size(ui, pair), |ui, place| {
                    if parts::key(ui, place, ui.scope_id().with("overlays pair"), pair, false)
                        .hint(t(
                            "quickhelp.remote.overlays.pair",
                            "Show a code to type in a browser source on another computer.",
                        ))
                        .clicked()
                    {
                        view.request = Some(Request::Overlays(Ask::Pair(true)));
                    }
                });
            }
            (None, _) => parts::note(
                ui,
                t(
                    "remote.overlays.remote.off",
                    "For a browser source on another computer, turn on Remote Control above.",
                ),
            ),
        }
    });
}

/// An address in the fixed-width face with Copy, as the remote page's own row has it; where
/// the two don't fit beside the row's words, the address goes on a line of its own, whole.
fn address_row(ui: &mut egui::Ui, salt: &str, label: &str, address: &str, note: &str) {
    let copy = t("remote.copy", "Copy");
    let key = parts::key_size(ui, copy);
    let font = crate::studio::fixed_semibold(12.5);
    let wide = ui.painter().layout_no_wrap(address.to_owned(), font.clone(), crate::studio::TEXT).size().x;
    let whole = vec2(wide.ceil() + 14.0, 24.0);
    let beside = whole.x + 8.0 + key.x + parts::LABEL_ROOM <= ui.available_width();
    let tag = |ui: &egui::Ui, at: Rect, font: FontId| {
        ui.painter().rect_filled(at, 6.0, crate::studio::SELECTED);
        let galley = parts::one_line(ui, address, font, crate::studio::TEXT, at.width() - 14.0);
        ui.painter().galley(pos2(at.min.x + 7.0, at.center().y - galley.size().y / 2.0), galley, crate::studio::TEXT);
    };
    let mut copied = false;
    let control = if beside { vec2(whole.x + 8.0 + key.x, 30.0) } else { key };
    parts::row(ui, label, note, control, |ui, place| {
        if beside {
            tag(ui, Rect::from_min_size(place.min + vec2(0.0, 3.0), whole), font.clone());
        }
        let key_place = Rect::from_min_size(pos2(place.max.x - key.x, place.min.y), key);
        copied = parts::key(ui, key_place, ui.scope_id().with(salt), copy, false)
            .hint(t("quickhelp.remote.overlays.copy", "Copy the address, to open it in a browser."))
            .clicked();
    });
    if !beside {
        let width = ui.available_width();
        let (line, _) = ui.allocate_exact_size(vec2(width, whole.y), egui::Sense::hover());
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

#[cfg(test)]
mod tests;
