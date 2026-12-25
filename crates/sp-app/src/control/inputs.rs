//! `inputs` and `media input …`: the video inputs the window's Add a video input lists (NDI
//! sources on the network first, then this computer's cameras and capture cards), and the media
//! bin's input tiles made, given another input, renamed and muted as the window does each, by
//! its own requests (`MediaRequest`) carried out by its own handler.

use serde_json::json;
use sp_model::{InputKind, input_kind};

use crate::control::{Reply, find};
use crate::home::MediaRequest;
use crate::ndi_in::{NdiView, Why};

pub(crate) const USAGE: &str = "media input add INPUT | media input set ITEM to INPUT | media input rename ITEM [to NAME] | media input mute ITEM on|off";

/// How an input comes in, as a word: `ndi`, or how its device is connected (`usb`, `card`,
/// `builtin`, `other`), or `airplay`.
fn kind_of(source: &str) -> &str {
    match input_kind(source) {
        InputKind::Network => "ndi",
        InputKind::Device(input) => input.how,
        InputKind::AirPlay => "airplay",
    }
}

/// The input as a command names it, and `inputs` gives it as `source`: an NDI source's whole
/// name ("STREAM-PC (Camera 1)"), a device's name ("USB Capture HDMI"). What a capture input is
/// kept as inside is the app's, and never said.
fn source_name(source: &str) -> &str {
    match input_kind(source) {
        InputKind::Network => source,
        InputKind::Device(input) => input.name,
        InputKind::AirPlay => sp_model::ndi_short_name(source),
    }
}

fn why_word(why: Why) -> &'static str {
    match why {
        Why::NotConnected => "not_connected",
        Why::NoSignal => "no_signal",
        Why::InUse => "in_use",
        Why::Refused => "refused",
        Why::Restricted => "restricted",
        Why::Asking => "asking",
        Why::Failed => "failed",
    }
}

/// Why an input that is wanted gives no picture now, as a word and as the tile's badge says it:
/// a device's trouble, or an NDI source that stopped sending.
fn trouble(view: &NdiView, source: &str) -> Option<(&'static str, String)> {
    if let Some(airplay) = view.airplay.as_ref().filter(|airplay| airplay.source == source) {
        return match (airplay.on, &airplay.device) {
            (false, _) => Some(("off", "AirPlay is off".to_owned())),
            (true, None) => Some(("waiting", airplay.how())),
            (true, Some(_)) => None,
        };
    }
    if let Some(why) = view.why(source) {
        return Some((why_word(why), crate::video_inputs::why_words(why).to_owned()));
    }
    view.is_stopped(source).then(|| ("not_sending", "Not sending".to_owned()))
}

/// NDI here, in a word: `installed`, `not_installed`, `getting_ready` (the app is fetching it by
/// itself) or `failed` (its finder couldn't run).
fn ndi_word(view: &NdiView) -> &'static str {
    if view.getting_ready() {
        "getting_ready"
    } else if view.not_installed() {
        "not_installed"
    } else if view.finder_failure.is_some() {
        "failed"
    } else {
        "installed"
    }
}

/// The inputs offered: the network's sources, then, with `devices`, this computer's own cameras
/// and capture cards.
fn offered(view: &NdiView, devices: bool) -> impl Iterator<Item = &String> {
    view.inputs().filter(move |source| devices || !crate::ndi_in::is_device(source))
}

/// What `inputs` says: each input the window that adds one offers, numbered in its order, with
/// how it comes in, the tiles already made for it and its trouble; then whether the app is still
/// looking, and NDI's state, in the window's words. Without `devices` (a room phone's), what
/// comes over the network alone, which is numbered first.
pub(crate) fn listing(view: &NdiView, media: &[sp_model::MediaItem], devices: bool) -> Reply {
    let mut lines = Vec::new();
    let mut rows = Vec::new();
    for (at, source) in offered(view, devices).enumerate() {
        let tiles: Vec<&str> = media
            .iter()
            .filter(|item| item.ndi_source() == Some(source.as_str()))
            .map(|item| item.name.as_str())
            .collect();
        let short = sp_model::ndi_short_name(source);
        let comes = match crate::video_inputs::how_words(source) {
            Some(how) => how.to_owned(),
            None => crate::video_inputs::comes_from(source),
        };
        let trouble = trouble(view, source);
        let mut line = format!("{:>3}. {short} ({comes})", at + 1);
        if !tiles.is_empty() {
            line.push_str(&format!(", in the media bin as {}", tiles.join(", ")));
        }
        if let Some((word, says)) = &trouble {
            // (AirPlay's says a name.)
            let says = if *word == "waiting" { says.clone() } else { says.to_lowercase() };
            line.push_str(&format!(": {says}"));
        }
        lines.push(line);
        rows.push(json!({
            "number": at + 1,
            "name": short,
            "source": source_name(source),
            "kind": kind_of(source),
            "computer": sp_model::ndi_computer(source),
            "tiles": tiles,
            "trouble": trouble.as_ref().map(|(word, _)| *word),
            "says": trouble.as_ref().filter(|_| crate::ndi_in::is_airplay(source)).map(|(_, says)| says),
        }));
    }
    let looking = !view.looked && !view.unavailable();
    let head = if !rows.is_empty() {
        format!("Video inputs ({}):", rows.len())
    } else if view.not_installed() || view.looked || view.finder_failure.is_some() {
        "No video inputs yet.".to_owned()
    } else {
        "Looking for video inputs\u{2026}".to_owned()
    };
    let mut text = vec![head];
    text.extend(lines);
    if looking && !rows.is_empty() {
        text.push("Still looking on the network\u{2026} Ask again in a few seconds for what it finds.".to_owned());
    }
    if view.getting_ready() {
        text.push(crate::ndi_in::getting_ready_words().to_owned());
    } else if view.not_installed() {
        text.push(
            "NDI isn\u{2019}t installed, so cameras and computers on the network don\u{2019}t show here.".to_owned(),
        );
    } else if let Some(reason) = &view.finder_failure {
        text.push(format!("NDI can\u{2019}t look on the network: {reason}"));
    }
    Reply::with(
        text.join("\n"),
        json!({
            "inputs": rows,
            "looking": looking,
            "devices_looking": devices && !view.devices_looked,
            "ndi": ndi_word(view),
        }),
    )
}

/// The input these words name, of those [`offered`] ([`crate::App::input_typed`]).
fn named(view: &NdiView, devices: bool, typed: &str) -> Result<String, String> {
    let sources: Vec<&String> = offered(view, devices).collect();
    if let Some(source) = sources.iter().find(|source| crate::ndi_in::page_id(source) == typed.trim()) {
        return Ok((*source).clone());
    }
    let names: Vec<String> = sources.iter().map(|source| source_name(source).to_owned()).collect();
    let still_looking = !view.looked && !view.unavailable();
    match find("input", &names, typed) {
        Ok(at) => Ok(sources[at].clone()),
        Err(why) if still_looking && names.is_empty() => {
            Err(format!("{why} Still looking for video inputs\u{2026} ask again in a few seconds (sp inputs)."))
        }
        Err(why) => Err(format!("{why} sp inputs lists them.")),
    }
}

/// The words before the first `to` (any case) and after: `None` without it. A name with the
/// word in it is given quoted, and comes as one word.
fn split_to(words: &[String]) -> Option<(String, String)> {
    let at = words.iter().position(|word| word.eq_ignore_ascii_case("to"))?;
    Some((words[..at].join(" "), words[at + 1..].join(" ")))
}

impl crate::App {
    /// `inputs`: the video inputs the window would offer now. Asking looks for them, on the
    /// network and on this computer, as the window that chooses one does while it is open
    /// (and a while after), so a second ask a few seconds later has what was found.
    pub(crate) fn ctl_inputs(&mut self, args: &[String]) -> Result<Reply, String> {
        if args.len() > 1 {
            return Err("inputs".to_owned());
        }
        self.look_for_inputs();
        let devices = self.inputs_with_devices();
        if devices {
            self.look_at_camera(false, false);
        }
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        let media = self.show.media();
        let said = crate::i18n::with_language(crate::i18n::Language::English, || listing(&state.ndi, media, devices));
        // (This list names no camera to whoever is offered none, so it leaves out how they stand
        // too. The notices, and the reply to a camera's tile shown, still say why one is black.)
        Ok(if devices { crate::camera_access::say_in(said, &state.camera) } else { said })
    }

    /// Whether whoever sent this command is offered this computer's own cameras and capture cards:
    /// everyone but a room phone (anyone who scanned the room's code), which is offered what comes
    /// over the network, so it can't switch on a camera in the room.
    fn inputs_with_devices(&self) -> bool {
        !(self.remote_call && self.remote_from.is_some_and(|(role, _)| role == crate::remote::policy::Role::Room))
    }

    /// The finder looks for a while from now (`ndi_in::ASKED_LOOKS`), as it does while the window
    /// that chooses an input is open.
    fn look_for_inputs(&mut self) {
        let until = std::time::Instant::now() + crate::ndi_in::ASKED_LOOKS;
        self.with_state(|state| state.ndi_asked_until = Some(until));
        self.sync_ndi();
    }

    /// An input as `inputs` lists it to whoever asks, by its number there, its whole name or its
    /// own, or the id a page has for it (`ndi_in::page_id`): refused, naming `inputs`, when none
    /// is, or while the app is still looking for it.
    fn input_typed(&mut self, typed: &str) -> Result<String, String> {
        self.look_for_inputs();
        let devices = self.inputs_with_devices();
        let view = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state.ndi;
        named(view, devices, typed)
    }

    /// The media bin's tile for a video input, by its name or number: refused for a picture or
    /// a video.
    fn input_tile(&self, typed: &str) -> Result<(sp_model::Uuid, sp_model::MediaItem), String> {
        crate::commands::media::input_tile(self.show.media(), typed)
    }

    /// Carries out a request as the window makes it, by its own handler.
    fn media_request(&mut self, request: MediaRequest) {
        self.with_state(|state| state.media_request = Some(request));
        self.handle_media_request();
    }

    /// `ndi status`: NDI on this computer, as Settings › Integrations' NDI card says it. It is
    /// installed, updated and removed there, at the computer, where NDI's licence is read and
    /// accepted by a person.
    pub(crate) fn ctl_ndi(&mut self, args: &[String]) -> Result<Reply, String> {
        match (args.get(1).map(|word| word.to_lowercase()).as_deref(), args.len()) {
            (Some("status"), 2) => {}
            (Some("install" | "update" | "remove"), _) => {
                let why = "NDI is installed, updated and removed in Settings \u{203a} Integrations, where its \
                           licence is read and accepted; sp ndi status says how it stands.";
                crate::control::note_refusal(why, crate::commands::codes::Code::RefusedHere, json!({}));
                return Err(why.to_owned());
            }
            _ => return Err("ndi status".to_owned()),
        }
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let found = state.ndi_available;
        let download = &mut state.ndi_download;
        let (row, version) = crate::i18n::with_language(crate::i18n::Language::English, || {
            (crate::ndi_download::row::row(download, found), download.version())
        });
        let removable = download.removable();
        let way = match crate::ndi_download::way() {
            crate::ndi_download::Way::Sdk => "sdk",
            crate::ndi_download::Way::Package => "package",
            crate::ndi_download::Way::Sdk5 => "sdk5",
            crate::ndi_download::Way::Installer => "installer",
        };
        let text = if row.under.is_empty() { row.line.clone() } else { format!("{}\n{}", row.line, row.under) };
        Ok(Reply::with(
            text,
            json!({
                "installed": found,
                "version": version,
                "way": way,
                "removable": removable,
                "line": row.line,
                "under": row.under,
            }),
        ))
    }

    /// The reply to a tile made for this input, given it, or there already: with AirPlay still off, it says who
    /// switches it on, in its words and as a warning, which a page shows.
    fn saying_airplay_is_off(&self, mut reply: Reply, source: &str) -> Reply {
        if crate::ndi_in::is_airplay(source)
            && let Some(said) = self.airplay_still_off()
        {
            let english = crate::i18n::with_language(crate::i18n::Language::English, || self.airplay_still_off());
            reply.text.push(' ');
            reply.text.push_str(english.unwrap_or(said));
            reply.warn(crate::commands::codes::Warning::AirplayOff, said);
        }
        reply
    }

    /// `media input add|set`; `rename` and `mute` are carried out by plan and apply
    /// (`commands::media`).
    pub(crate) fn ctl_media_input(&mut self, args: &[String]) -> Result<Reply, String> {
        let words = args.get(3..).unwrap_or_default();
        match args.get(2).map(|word| word.to_lowercase()).as_deref() {
            // Add a video input: a new tile, at the end of the bin (and of the media playlist
            // shown, if it is arranged by hand), named after its input and showing it. A card
            // already in the strip makes a second tile, as a click on it does.
            Some("add") if !words.is_empty() => {
                let source = self.input_typed(&words.join(" "))?;
                // One device shows its screen at a time, so AirPlay has one tile.
                if crate::ndi_in::is_airplay(&source)
                    && let Some(at) =
                        self.show.media().iter().position(|item| item.ndi_source() == Some(source.as_str()))
                {
                    let item = &self.show.media()[at];
                    let data = json!({"item": item.name, "number": at + 1, "id": item.id.to_string(), "source": source_name(&source)});
                    let mut words =
                        format!("AirPlay is in the media bin already, as {} (number {}).", item.name, at + 1);
                    // At a Room box, its admin adding it again switches it on.
                    let was_off = self.airplay_still_off().is_some();
                    self.airplay_for_tile(true);
                    if was_off && self.airplay_still_off().is_none() {
                        words.push_str(" AirPlay is switched on now.");
                    }
                    return Ok(self.saying_airplay_is_off(Reply::with(words, data), &source));
                }
                let before: Vec<&str> = self
                    .show
                    .media()
                    .iter()
                    .filter(|item| item.ndi_source() == Some(source.as_str()))
                    .map(|item| item.name.as_str())
                    .collect();
                let already = if before.is_empty() {
                    String::new()
                } else {
                    format!(" It was in the bin already, as {}: there is one tile more for it now.", before.join(", "))
                };
                let count = self.show.media().len();
                self.media_request(MediaRequest::AddInput(source.clone()));
                let item = self.show.media().get(count).filter(|item| item.ndi_source() == Some(source.as_str()));
                let item = item.ok_or("The input wasn\u{2019}t added.")?;
                let said = Reply::with(
                    format!(
                        "Added the video input {} to the media bin as {} (number {}).{already}",
                        source_name(&source),
                        item.name,
                        count + 1
                    ),
                    json!({"item": item.name, "number": count + 1, "id": item.id.to_string(), "source": source_name(&source)}),
                );
                let said = self.saying_airplay_is_off(said, &source);
                Ok(self.with_camera_access(said, &source))
            }
            // Choose the input for a tile: its picture follows, on the screens too if it is
            // up; its name follows only if it was still the old input's.
            Some("set") => {
                let (item, input) =
                    split_to(words).filter(|(item, input)| !item.is_empty() && !input.is_empty()).ok_or(USAGE)?;
                let (id, item) = self.input_tile(&item)?;
                let source = self.input_typed(&input)?;
                let data = |name: &str| json!({"item": name, "id": id.to_string(), "source": source_name(&source)});
                if item.ndi_source() == Some(source.as_str()) {
                    return Ok(Reply::with(
                        format!("{} shows {} already.", item.name, source_name(&source)),
                        data(&item.name),
                    ));
                }
                self.media_request(MediaRequest::NdiSource(id, source.clone()));
                let name = self
                    .show
                    .media()
                    .iter()
                    .find(|kept| kept.id == id)
                    .map(|kept| kept.name.clone())
                    .unwrap_or_default();
                let renamed = if name == item.name { String::new() } else { format!(", named {name} after it") };
                let said =
                    Reply::with(format!("{} shows {} now{renamed}.", item.name, source_name(&source)), data(&name));
                let said = self.saying_airplay_is_off(said, &source);
                Ok(self.with_camera_access(said, &source))
            }
            _ => Err(USAGE.to_owned()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn english(view: &NdiView, media: &[sp_model::MediaItem]) -> Reply {
        crate::i18n::with_language(crate::i18n::Language::English, || listing(view, media, true))
    }

    /// The network's sources first, then this computer's devices, each numbered, with how it
    /// comes in; a device by its name, never as the app keeps it inside.
    #[test]
    fn the_inputs_are_listed_in_the_windows_order_with_how_each_comes_in() {
        let usb = sp_model::capture_source("usb", "USB Capture HDMI", "0x1234");
        let view = NdiView {
            sources: vec!["STREAM-PC (Camera 1)".to_owned()],
            devices: vec![usb.clone()],
            looked: true,
            devices_looked: true,
            troubled: vec![(usb.clone(), Why::NoSignal)],
            ..NdiView::default()
        };
        let reply = english(&view, &[]);
        assert_eq!(
            reply.text,
            "Video inputs (2):\n  1. Camera 1 (NDI \u{b7} STREAM-PC)\n  2. USB Capture HDMI (USB): no signal",
        );
        let rows = reply.data["inputs"].as_array().unwrap();
        assert_eq!(rows[0]["source"], "STREAM-PC (Camera 1)");
        assert_eq!((&rows[0]["kind"], &rows[0]["computer"]), (&"ndi".into(), &"STREAM-PC".into()));
        assert_eq!((&rows[1]["source"], &rows[1]["kind"]), (&"USB Capture HDMI".into(), &"usb".into()));
        assert_eq!(rows[1]["trouble"], "no_signal");
        assert!(!reply.data.to_string().contains('\u{1}'), "nothing as the app keeps it: {}", reply.data);
        assert_eq!((&reply.data["looking"], &reply.data["ndi"]), (&false.into(), &"installed".into()));
    }

    /// A room phone is offered what comes over the network, never this computer's own cameras and
    /// capture cards, by whatever words; a page's id names a source whatever its name holds.
    #[test]
    fn a_room_phone_is_offered_the_networks_inputs_alone() {
        let camera = sp_model::capture_source("builtin", "FaceTime Camera", "0x99");
        let odd = "PC: a, b/c (Camera 1)";
        let view = NdiView {
            sources: vec![odd.to_owned()],
            devices: vec![camera.clone()],
            looked: true,
            devices_looked: true,
            ..NdiView::default()
        };
        let reply = crate::i18n::with_language(crate::i18n::Language::English, || listing(&view, &[], false));
        assert_eq!(reply.data["inputs"].as_array().map(Vec::len), Some(1), "{}", reply.data);
        assert!(!reply.text.contains("FaceTime"), "{}", reply.text);
        assert_eq!(english(&view, &[]).data["inputs"].as_array().map(Vec::len), Some(2));
        for typed in [camera.as_str(), "FaceTime Camera", "2", &crate::ndi_in::page_id(&camera)] {
            assert!(named(&view, false, typed).is_err(), "{typed}");
        }
        assert_eq!(named(&view, true, "FaceTime Camera").as_deref(), Ok(camera.as_str()));
        for devices in [true, false] {
            assert_eq!(named(&view, devices, &crate::ndi_in::page_id(odd)).as_deref(), Ok(odd));
            assert_eq!(named(&view, devices, "1").as_deref(), Ok(odd));
        }
    }

    /// Two computers have a Camera 1: that name alone names neither, and each one's id does.
    #[test]
    fn an_input_named_by_two_computers_is_named_by_its_id() {
        let view = NdiView {
            sources: vec!["STREAM-PC (Camera 1)".to_owned(), "LOBBY-MAC (Camera 1)".to_owned()],
            looked: true,
            devices_looked: true,
            ..NdiView::default()
        };
        assert!(named(&view, false, "Camera 1").is_err());
        for source in &view.sources {
            let id = crate::ndi_in::page_id(source);
            assert!(id.chars().all(|c| c.is_ascii_alphanumeric()) && id.len() <= 64, "{id}");
            assert_eq!(named(&view, false, &id).as_ref(), Ok(source));
        }
    }

    /// Still looking, and NDI not here: said as the window says them.
    #[test]
    fn looking_and_no_ndi_are_said() {
        let looking = english(&NdiView::default(), &[]);
        assert_eq!(looking.text, "Looking for video inputs\u{2026}");
        assert_eq!(looking.data["looking"], true);
        let found = NdiView { sources: vec!["A (B)".to_owned()], ..NdiView::default() };
        assert!(
            english(&found, &[])
                .text
                .ends_with("Still looking on the network\u{2026} Ask again in a few seconds for what it finds.")
        );
        let none = NdiView { not_installed: true, devices_looked: true, ..NdiView::default() };
        let reply = english(&none, &[]);
        assert!(reply.text.starts_with("No video inputs yet.\nNDI isn\u{2019}t installed"), "{}", reply.text);
        assert_eq!((&reply.data["ndi"], &reply.data["looking"]), (&"not_installed".into(), &false.into()));
    }

    #[test]
    fn to_splits_the_item_from_what_it_gets() {
        let words = |line: &str| line.split(' ').map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(
            split_to(&words("Camera 1 to STREAM-PC (Camera 2)")),
            Some(("Camera 1".into(), "STREAM-PC (Camera 2)".into()))
        );
        assert_eq!(split_to(&words("Camera TO Pulpit")), Some(("Camera".into(), "Pulpit".into())));
        assert_eq!(split_to(&words("Camera 1")), None);
        let quoted = vec!["Walk to Church".to_owned(), "to".to_owned(), "Wide".to_owned()];
        assert_eq!(split_to(&quoted), Some(("Walk to Church".into(), "Wide".into())));
    }
}
