//! Command-line commands for screens (adding, changing, deleting), the settings kept between
//! runs, and Edit Words. Each changes the window's own state, which is saved as the
//! window saves it, and says what it did.

use crate::commands::ids::find as find_by_id;
use crate::control::{Reply, find};
use crate::mcp::policy::ScreenSetting;
use crate::screens::{DeckLinkOut, Keyer, Kind, Output, Screen};

/// A change to the window's state, made once every setting asked for has been read.
type Change = Box<dyn FnOnce(&mut crate::home::HomeState)>;

fn on_off(key: &str, value: &str) -> Result<bool, String> {
    match value.to_lowercase().as_str() {
        "on" | "yes" | "true" => Ok(true),
        "off" | "no" | "false" => Ok(false),
        other => Err(format!("{key} is on or off, not {other}.")),
    }
}

/// `screen SCREEN voxlive on|off`, the short way to switch a screen's VoxLive captions, as the
/// `screen set` it is carried out as: `screen set SCREEN voxlive=on|off`. `None` for anything
/// else: a sub-command (`add`, `set`, `delete`) where the screen would be, no screen named, or a
/// screen named with a word holding `=` (which `screen set` would read as another setting, so
/// the short way never carries more than the one). The remote page's policy reads a command
/// through this too (`remote::policy`), so it weighs exactly what is carried out.
pub(crate) fn short_form(args: &[String]) -> Option<Vec<String>> {
    let [first, name @ .., switch, value] = args else { return None };
    let sub = name.first()?.to_lowercase();
    let value = value.to_lowercase();
    let short = first.eq_ignore_ascii_case("screen")
        && !["add", "set", "delete"].contains(&sub.as_str())
        && switch.eq_ignore_ascii_case("voxlive")
        && (value == "on" || value == "off")
        && !name.iter().any(|word| word.contains('='));
    short.then(|| {
        let mut set = vec![first.clone(), "set".to_owned()];
        set.extend(name.iter().cloned());
        set.push(format!("voxlive={value}"));
        set
    })
}

/// Where a screen goes, as typed: `display NAME`, `window`, `ndi NAME`, `decklink NAME|NUMBER`,
/// `automatic` or `off`. A DeckLink output is one of `found`'s, by its name or its number in
/// `sp decklink`; `current` is the output the screen has, whose format is kept when it names
/// the same device.
fn parse_output(words: &[String], found: &sp_decklink::Found, current: Option<&Output>) -> Result<Output, String> {
    let usage = "display NAME | window | ndi NAME | decklink NAME|NUMBER | automatic | off";
    let rest = words.get(1..).map(|w| w.join(" ")).unwrap_or_default();
    match words.first().map(|w| w.to_lowercase()).as_deref() {
        Some("display") if !rest.trim().is_empty() => Ok(Output::Display(rest.trim().to_owned())),
        Some("window") => Ok(Output::Window),
        Some("ndi") if !rest.trim().is_empty() => Ok(Output::Ndi(rest.trim().to_owned())),
        Some("decklink") if !rest.trim().is_empty() => decklink_output(rest.trim(), found, current),
        Some("automatic" | "auto") => Ok(Output::Automatic),
        Some("off") => Ok(Output::Off),
        _ => Err(usage.to_owned()),
    }
}

/// `output=`: where the screen goes, switched on; or `off`, the screen's own switch, which keeps
/// where it goes for when it is on again. What was done, in words.
fn set_output(screen: &mut Screen, words: &[String], found: &sp_decklink::Found) -> Result<String, String> {
    let output = parse_output(words, found, Some(&screen.output))?;
    if output == Output::Off && screen.output != Output::Off {
        screen.on = false;
        return Ok(format!("switched off, keeping {} for when it is on again", output_words(&screen.output, found)));
    }
    screen.go_to(output);
    Ok(format!("on {}", output_words(&screen.output, found)))
}

/// Where a screen goes, in words; a DeckLink output's format with where it comes from ("at
/// 1080p30, as Desktop Video Setup has it").
/// How many audience screens there are.
fn audience_screens(screens: &[Screen]) -> usize {
    screens.iter().filter(|screen| screen.kind == Kind::Audience).count()
}

/// The refusal of taking away the only audience screen (`bad_request`: the Screens window greys
/// its − for it, as "There is always one audience screen").
fn always_one_audience_screen(name: &str) -> String {
    let said = format!("There is always one audience screen, and {name} is the only one; add another first.");
    crate::control::note_refusal(&said, crate::commands::codes::Code::BadRequest, serde_json::json!({}));
    said
}

fn output_words(output: &Output, found: &sp_decklink::Found) -> String {
    match output {
        Output::Automatic => "the first other display (or a window)".to_owned(),
        Output::Display(name) => format!("the display {name}"),
        Output::Window => "a window".to_owned(),
        Output::Ndi(name) => format!("NDI as {name}"),
        Output::DeckLink(out) => match out.format_from(found) {
            Some((words, _)) => format!("{} at {words}", out.device),
            None => format!("{} at {}", out.device, out.mode),
        },
        Output::Off => "nowhere (off)".to_owned(),
    }
}

/// The DeckLink output typed: a device that can play now, by its number in `sp decklink` or its
/// name, in the format a new output starts in (the card's own, as Desktop Video Setup sets it,
/// where it can be used), or the screen's own format when it is already on that device.
fn decklink_output(typed: &str, found: &sp_decklink::Found, current: Option<&Output>) -> Result<Output, String> {
    if !matches!(found.driver, sp_decklink::Driver::Ready(_)) {
        return Err(found.driver.in_words());
    }
    let names: Vec<String> = found.devices.iter().map(|device| device.name.clone()).collect();
    if names.is_empty() {
        return Err("There are no DeckLink devices: Desktop Video sees no card.".to_owned());
    }
    let at = find("DeckLink output", &names, typed)?;
    let device = &found.devices[at];
    if !device.usable() {
        return Err(format!("{} can't play out in its card's present profile.", device.name));
    }
    let mode = device.default_mode().map(|mode| mode.name.clone()).unwrap_or_default();
    let new = DeckLinkOut { device: device.name.clone(), id: device.id, mode, keyer: Keyer::Off };
    Ok(Output::DeckLink(match current {
        Some(Output::DeckLink(have)) if have.same_device(&new) && device.mode(&have.mode).is_some() => have.clone(),
        _ => new,
    }))
}

fn decklink_mode<'a>(
    out: &DeckLinkOut,
    value: &str,
    found: &'a sp_decklink::Found,
) -> Result<&'a sp_decklink::Mode, String> {
    let device = found
        .find(out.id, &out.device)
        .ok_or_else(|| format!("{} isn't connected now, so its formats aren't known.", out.device))?;
    device.mode(value).ok_or_else(|| {
        let modes: Vec<&str> = device.offered().map(|mode| mode.name.as_str()).collect();
        format!("{} has no format {value}. Its formats: {}.", device.name, modes.join(", "))
    })
}

/// Work out the proposed changes without touching the screen. Only the assistant's allowed
/// fields are changed, including when the screen already sends black.
pub(crate) fn assistant_screen_setup(
    screens: &[Screen],
    at: usize,
    settings: Vec<ScreenSetting<'_>>,
    found: &sp_decklink::Found,
) -> Result<(Screen, String), String> {
    let screen = &screens[at];
    let quote = |name: &str| crate::mcp::quoted_name(name, usize::MAX);
    let output = match &screen.output {
        Output::Display(name) => format!("the display {}", quote(name)),
        Output::Ndi(name) => format!("NDI as {}", quote(name)),
        Output::DeckLink(out) => format!("DeckLink {}", quote(&out.device)),
        Output::Off => "no output".to_owned(),
        _ => output_words(&screen.output, found),
    };
    let name = format!("{} (screen {}, on {output})", quote(&screen.name), at + 1);
    let mut next = screen.clone();
    let mut questions = Vec::new();
    for setting in settings {
        let question = match setting {
            ScreenSetting::Name(value) => {
                if value.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(
                        "Choose a name with more than digits so it can't be mistaken for a screen number.".to_owned()
                    );
                }
                let folded = value.to_lowercase();
                if screens.iter().enumerate().any(|(other, screen)| {
                    other != at && screen.name.to_lowercase().split_whitespace().eq(folded.split_whitespace())
                }) {
                    return Err("Another screen already has that name, ignoring case and spacing.".to_owned());
                }
                next.name = value.to_owned();
                format!("Rename the screen {name} to {}?", quote(value))
            }
            ScreenSetting::NdiName(value) => {
                let Output::Ndi(ndi_name) = &mut next.output else {
                    return Err("Only a screen already on NDI can have its NDI name changed.".to_owned());
                };
                *ndi_name = value.to_owned();
                format!("Set the NDI name of the screen {name} to {}?", quote(value))
            }
            ScreenSetting::Off => {
                next.on = false;
                format!("Switch the screen {name} off?")
            }
            ScreenSetting::Rate(rate) => {
                if !matches!(next.output, Output::Ndi(_)) {
                    return Err("Only a screen already on NDI can have its NDI rate changed.".to_owned());
                }
                next.rate = rate;
                format!("Set the NDI screen {name} to {} frames a second?", rate.name())
            }
            ScreenSetting::Mode(value) => {
                let Output::DeckLink(out) = &mut next.output else {
                    return Err("Only a screen already on DeckLink can have its DeckLink format changed.".to_owned());
                };
                let mode = decklink_mode(out, value, found)?;
                if out.keyer != Keyer::Off && !mode.keying {
                    return Err(format!(
                        "The screen {name} uses its card's keyer, which can't be used in {}.",
                        mode.name
                    ));
                }
                crate::mcp::policy::check_screen_value(&mode.name)?;
                out.mode = mode.name.clone();
                format!("Set the DeckLink screen {name} to {}?", quote(&mode.name))
            }
        };
        questions.push(question);
    }
    Ok((next, questions.join("\n")))
}

/// Weighs the background, the alpha and the keyer given to `screen set` together, once every
/// setting is read (a keyer given is already set on the screen's DeckLink output), and says
/// what was set. Keying and the background are one choice: a keyer turned on makes the screen
/// see-through, premultiplied unless `alpha=` says otherwise, as a switcher's keyer usually
/// expects; `keyer=off` makes it solid, unless `background=see-through` says otherwise. A keyed
/// screen can't be made solid but by turning its keyer off.
fn weigh_background(
    screen: &mut Screen,
    keyer: Option<Keyer>,
    background: Option<bool>,
    alpha: Option<crate::screens::Alpha>,
) -> Result<Vec<String>, String> {
    let keyed_solid =
        || format!("{} is keyed by its DeckLink card, so it is see-through; keyer=off makes it solid.", screen.name);
    let mut said = Vec::new();
    // A keyer given for a screen that isn't on a DeckLink output by the end (output= after it
    // in the same command) has gone with that output.
    let keyer = keyer.filter(|_| matches!(screen.output, Output::DeckLink(_)));
    match keyer {
        Some(keyer @ (Keyer::External | Keyer::Internal)) => {
            if screen.kind != Kind::Audience {
                return Err(format!(
                    "{} is a stage screen; only an audience screen is keyed by its card.",
                    screen.name
                ));
            }
            if background == Some(false) {
                return Err(keyed_solid());
            }
            screen.set_keyer(keyer, alpha);
            let alpha = screen.look.see_through.unwrap_or_default();
            said.push(format!(
                "{}, see-through, {} alpha",
                if keyer == Keyer::External {
                    "fill and key from the card's keyer"
                } else {
                    "keyed by the card over its input"
                },
                alpha.name()
            ));
            return Ok(said);
        }
        Some(Keyer::Off) => {
            screen.set_keyer(Keyer::Off, None);
            said.push("keyer off".to_owned());
            if background.is_none() && alpha.is_none() {
                said.push("solid".to_owned());
                return Ok(said);
            }
        }
        None if screen.keyed() && background == Some(false) => return Err(keyed_solid()),
        // Made a stage screen (kind=stage) while keyed: a stage screen is never keyed.
        None if screen.kind != Kind::Audience
            && matches!(&screen.output, Output::DeckLink(out) if out.keyer != Keyer::Off) =>
        {
            screen.set_keyer(Keyer::Off, None);
            said.push("keyer off, as a stage screen is never keyed".to_owned());
        }
        None => {}
    }
    match (background, alpha) {
        (Some(false), Some(_)) => {
            return Err("A solid screen has no alpha; alpha is for background=see-through.".to_owned());
        }
        (Some(false), None) => {
            screen.look.see_through = None;
            said.push("solid".to_owned());
        }
        (Some(true), _) => {
            let alpha = alpha.or(screen.look.see_through).unwrap_or_default();
            screen.look.see_through = Some(alpha);
            said.push(format!("see-through, {} alpha", alpha.name()));
        }
        (None, Some(alpha)) if screen.look.see_through.is_some() => {
            screen.look.see_through = Some(alpha);
            said.push(format!("{} alpha", alpha.name()));
        }
        (None, Some(_)) => {
            return Err(format!(
                "{} is solid; add background=see-through to send it see-through with that alpha.",
                screen.name
            ));
        }
        (None, None) => {}
    }
    Ok(said)
}

impl crate::App {
    /// Check, or apply, a screen change from an assistant. Compare the approved plan on the
    /// app's thread, where the screen cannot change between that comparison and the edit.
    pub(crate) fn mcp_screen_setup(
        &mut self,
        args: &[String],
        call: &crate::control::McpCall,
    ) -> Result<Reply, String> {
        let (typed, settings) = crate::mcp::policy::screen_setup(args)?;
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let names: Vec<String> = state.screens.iter().map(|screen| screen.name.clone()).collect();
        let ids: Vec<sp_model::Uuid> = state.screens.iter().map(|screen| screen.id).collect();
        let at = find_by_id("screen", &names, &ids, typed)?;
        let before = &state.screens[at];
        let (after, question) = assistant_screen_setup(&state.screens, at, settings, &state.decklink)?;
        let binding = serde_json::json!([
            before.id,
            before.name,
            before.kind,
            before.output,
            before.on,
            before.rate,
            after.name,
            after.output,
            after.on,
            after.rate,
            args,
            question,
        ])
        .to_string();
        if call.check {
            return Ok(Reply::with(question, serde_json::json!({"binding": binding})));
        }
        if call.screen_setup.as_deref() != Some(binding.as_str()) {
            // What it acts on changed since it was read: `changed`.
            let moved = "The screen setup changed while you were asked. Nothing was done. Ask again.";
            crate::control::note_refusal(
                moved,
                crate::commands::codes::Code::Changed,
                serde_json::json!({"moved": ["screens"]}),
            );
            return Err(moved.to_owned());
        }
        let said = format!("Updated the screen {}.", crate::mcp::quoted_name(&before.name, 200));
        state.screens[at] = after;
        state.screens_changed = true;
        Ok(Reply::done(said))
    }

    /// `screen add|set|delete …`, and `screen SCREEN voxlive on|off` (see [`short_form`]).
    pub(crate) fn ctl_screen(&mut self, args: &[String]) -> Result<Reply, String> {
        let usage = "screen add audience|stage NAME [on display NAME|window|ndi NAME|decklink NAME|automatic] | screen set SCREEN key=value… | screen SCREEN voxlive on|off | screen delete SCREEN --yes";
        if let Some(set) = short_form(args) {
            return self.screen_set(&set[2..]);
        }
        let words = &args[2.min(args.len())..];
        match args.get(1).map(|w| w.to_lowercase()).as_deref() {
            Some("add") => self.screen_add(words),
            Some("set") => self.screen_set(words),
            Some("delete") => {
                let yes = words.iter().any(|w| w == "--yes");
                let typed = words.iter().filter(|w| *w != "--yes").cloned().collect::<Vec<_>>().join(" ");
                let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
                let names: Vec<String> = state.screens.iter().map(|s| s.name.clone()).collect();
                let ids: Vec<sp_model::Uuid> = state.screens.iter().map(|s| s.id).collect();
                let at = find_by_id("screen", &names, &ids, &typed)?;
                // As the Screens window's −, greyed for the only audience screen: a stage screen
                // may go, even the last.
                if state.screens[at].kind == Kind::Audience && audience_screens(&state.screens) <= 1 {
                    return Err(always_one_audience_screen(&names[at]));
                }
                if !yes {
                    return Err(format!("This deletes the screen {}. Add --yes to do it.", names[at]));
                }
                state.screens.remove(at);
                state.screen_selected = state.screen_selected.min(state.screens.len() - 1);
                state.screens_changed = true;
                Ok(Reply::done(format!("Deleted the screen {}.", names[at])))
            }
            _ => Err(usage.to_owned()),
        }
    }

    fn screen_add(&mut self, words: &[String]) -> Result<Reply, String> {
        let usage = "screen add audience|stage NAME [on display NAME|window|ndi NAME|decklink NAME|automatic]";
        let [kind, rest @ ..] = words else { return Err(usage.to_owned()) };
        let stage = match kind.to_lowercase().as_str() {
            "audience" => false,
            "stage" => true,
            _ => return Err(usage.to_owned()),
        };
        let found = self.decklink_found();
        // As the Screens window's + adds one: going nowhere until it is told where, so nothing
        // changes on any display by surprise.
        let (name, output) = match rest.iter().position(|w| w.eq_ignore_ascii_case("on")) {
            Some(at) => (rest[..at].join(" "), parse_output(&rest[at + 1..], &found, None)?),
            None => (rest.join(" "), Output::Off),
        };
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err(usage.to_owned());
        }
        let connected = self.connected_displays();
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        if state.screens.iter().any(|s| s.name.eq_ignore_ascii_case(&name)) {
            return Err(format!("There is a screen called {name} already."));
        }
        let mut said = output_words(&output, &found);
        if let Output::Display(display) = &output
            && !connected.iter().any(|d| d.is_named(display))
        {
            let names: Vec<&str> = connected.iter().map(|d| d.name.as_str()).collect();
            said.push_str(&format!(
                " (not connected now; the screen waits for it; connected: {})",
                if names.is_empty() { "none".to_owned() } else { names.join(", ") }
            ));
        }
        let screen = if stage { Screen::stage(name.clone(), output) } else { Screen::new(name.clone(), output) };
        let off = screen.output == Output::Off;
        state.screens.push(screen);
        state.screens_changed = true;
        let kind = if stage { "stage" } else { "audience" };
        if off {
            return Ok(Reply::done(format!(
                "Added the {kind} screen {name}. It goes nowhere yet: say where with screen set \"{name}\" output=display:NAME|window|ndi:NAME|decklink:NAME|automatic."
            )));
        }
        Ok(Reply::done(format!("Added the {kind} screen {name}, on {said}.")))
    }

    /// `screen set SCREEN key=value…`: name, output, kind, layers, voxlive, color, edges, theme,
    /// layout, background, alpha, key.
    fn screen_set(&mut self, words: &[String]) -> Result<Reply, String> {
        let usage = "screen set SCREEN name=… output=display:NAME|window|ndi:NAME|decklink:NAME|automatic|off mode=FORMAT keyer=off|external|internal kind=audience|stage \
                     layers=slides,media,props,messages,announcements voxlive=on|off color=#RRGGBB edges=LEFT,TOP,RIGHT,BOTTOM theme=THEME|main layout=STAGE-LAYOUT \
                     background=solid|see-through alpha=straight|premultiplied key=SCREEN|none sound=on|off rate=29.97|30|59.94|60|25|50 \
                     on=on|off";
        let at = words.iter().position(|w| w.contains('=')).filter(|at| *at > 0).ok_or(usage)?;
        let theme_names: Vec<(sp_model::Uuid, String)> = self.themes.iter().map(|t| (t.id, t.name.clone())).collect();
        let connected = self.connected_displays();
        let found = self.decklink_found();
        // Sending over NDI is turned on at the computer (`AtComputer::Ndi`); `on=on` brings back
        // an NDI screen as `output=ndi:` would, so it is refused where that is.
        let ndi_elsewhere = self.only_at_the_computer(crate::remote::policy::AtComputer::Ndi).err();
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let names: Vec<String> = state.screens.iter().map(|s| s.name.clone()).collect();
        let ids: Vec<sp_model::Uuid> = state.screens.iter().map(|s| s.id).collect();
        let index = find_by_id("screen", &names, &ids, &words[..at].join(" "))?;
        let layouts: Vec<(sp_model::Uuid, String)> =
            state.stage_layouts.iter().map(|l| (l.id, l.name.clone())).collect();
        let mut screen = state.screens[index].clone();
        let mut said = Vec::new();
        // Solid or see-through, the alpha and the keyer are weighed together once all are read.
        let (mut background, mut alpha): (Option<bool>, Option<crate::screens::Alpha>) = (None, None);
        let mut keyer_given = None;
        let mut voxlive_given = false;
        let mut switched = None;
        for setting in &words[at..] {
            let (key, value) = setting.split_once('=').ok_or(usage)?;
            match key.to_lowercase().as_str() {
                "background" => {
                    background = Some(match value.to_lowercase().replace([' ', '_'], "-").as_str() {
                        "solid" => false,
                        "see-through" | "seethrough" | "transparent" | "clear" => true,
                        other => return Err(format!("background is solid or see-through, not {other}.")),
                    });
                }
                "alpha" => {
                    alpha = Some(
                        crate::screens::Alpha::parse(value)
                            .ok_or_else(|| format!("alpha is straight or premultiplied, not {value}."))?,
                    );
                }
                "key" | "key_of" | "key-of" => {
                    if ["none", "off", "no"].contains(&value.to_lowercase().as_str()) {
                        screen.look.key_of = None;
                        said.push("not a key".to_owned());
                    } else {
                        let fill = find_by_id("screen", &names, &ids, value)?;
                        let of = &state.screens[fill];
                        if fill == index {
                            return Err(format!("{} can't be its own key.", names[index]));
                        }
                        if of.kind != Kind::Audience {
                            return Err(format!("{} is a stage screen, which has no key.", of.name));
                        }
                        if of.look.key_of.is_some() {
                            return Err(format!(
                                "{} is a key itself; a key is of a screen that shows the show.",
                                of.name
                            ));
                        }
                        screen.look.key_of = Some(of.id);
                        said.push(format!("the key of {}", of.name));
                    }
                }
                "name" => {
                    screen.name = value.trim().to_owned();
                    said.push(format!("called {}", screen.name));
                }
                // The screen's own switch, as on its card in Settings › Screens: off, it keeps
                // where it goes (a display or window screen shows nothing, an NDI or DeckLink one
                // sends black); on, it is back as it was. One with nowhere to go yet (a new one)
                // is told where first, as the switch is greyed for it.
                "on" => {
                    let on = on_off(key, value)?;
                    if on && screen.output == Output::Off {
                        return Err(format!(
                            "{} goes nowhere yet: say where first (output=display:NAME|window|ndi:NAME|decklink:NAME|automatic).",
                            screen.name
                        ));
                    }
                    if on
                        && !screen.on
                        && matches!(screen.output, Output::Ndi(_))
                        && let Some(why) = &ndi_elsewhere
                    {
                        crate::control::note_refusal(
                            why,
                            crate::commands::codes::Code::RefusedHere,
                            serde_json::json!({}),
                        );
                        return Err(why.clone());
                    }
                    said.push(match (on, screen.on == on) {
                        (true, true) => "on already".to_owned(),
                        (false, true) => "off already".to_owned(),
                        (true, false) => format!("switched on, {}", output_words(&screen.output, &found)),
                        (false, false) => "switched off, keeping where it goes".to_owned(),
                    });
                    screen.on = on;
                    switched = Some(on);
                }
                "sound" => {
                    screen.sound = on_off(key, value)?;
                    said.push(if screen.sound { "sound on" } else { "sound off" }.to_owned());
                }
                "rate" => {
                    screen.rate = crate::screens::NdiRate::parse(value)
                        .ok_or_else(|| format!("rate is 29.97, 30, 59.94, 60, 25 or 50, not {value}."))?;
                    said.push(format!("{} pictures a second over NDI", screen.rate.name()));
                }
                "output" => {
                    let words: Vec<String> = match value.split_once(':') {
                        Some((kind, name)) => vec![kind.to_owned(), name.to_owned()],
                        None => vec![value.to_owned()],
                    };
                    said.push(set_output(&mut screen, &words, &found)?);
                    // A display not connected now is kept (the screen waits for it), and said.
                    if screen.on
                        && let Output::Display(name) = &screen.output
                        && !connected.iter().any(|display| display.is_named(name))
                    {
                        let connected: Vec<&str> = connected.iter().map(|d| d.name.as_str()).collect();
                        said.push(format!(
                            "but no display called {name} is connected now, so the screen waits for it (connected: {})",
                            if connected.is_empty() { "none".to_owned() } else { connected.join(", ") }
                        ));
                    }
                }
                // A display's format, on a box with no window system: "1080p23.98", "auto", or
                // "usual" for none chosen.
                "mode" | "format" if matches!(screen.output, Output::Display(_) | Output::Automatic) => {
                    let named = value.trim().to_lowercase();
                    if ["usual", "default", "none"].contains(&named.as_str()) {
                        screen.format = None;
                        said.push("its display at its usual format".to_owned());
                    } else {
                        let format = sp_kms::plan::Format::parse(&named).and_then(|format| format.name()).ok_or_else(|| {
                            format!(
                                "{value} is no display format. A display's format is auto (the one the device asks for), \
                                 usual, or a size and rate such as 1080p23.98, 1080p24, 1080p29.97, 1080p59.94, 1080p60 or 720p60."
                            )
                        })?;
                        said.push(format!(
                            "its display at {format} (on a box with no window system; anywhere else a display keeps its own format)"
                        ));
                        screen.format = Some(format);
                    }
                }
                "mode" | "format" => {
                    let Output::DeckLink(out) = &mut screen.output else {
                        return Err("mode is for a screen on a DeckLink output (output=decklink:NAME), or one that \
                                    fills a display (output=display:NAME)."
                            .to_owned());
                    };
                    let mode = decklink_mode(out, value, &found)?;
                    out.mode = mode.name.clone();
                    said.push(format!("in {}", out.mode));
                }
                "keyer" => {
                    let Output::DeckLink(out) = &mut screen.output else {
                        return Err("keyer is for a screen on a DeckLink output (output=decklink:NAME).".to_owned());
                    };
                    let keyer = Keyer::parse(value)
                        .ok_or_else(|| format!("keyer is off, external or internal, not {value}."))?;
                    if keyer != Keyer::Off {
                        let device = found
                            .find(out.id, &out.device)
                            .ok_or_else(|| format!("{} isn't connected now, so its keyer isn't known.", out.device))?;
                        let can = match keyer {
                            Keyer::External => device.external_keying,
                            Keyer::Internal => device.internal_keying,
                            Keyer::Off => true,
                        };
                        if !can {
                            return Err(format!(
                                "{} can't do {} keying in its card's present profile (it can do {}).",
                                device.name,
                                keyer.name(),
                                device.keying_in_words()
                            ));
                        }
                        if !device.mode(&out.mode).is_some_and(|mode| mode.keying) {
                            let keyed: Vec<&str> =
                                device.offered().filter(|mode| mode.keying).map(|mode| mode.name.as_str()).collect();
                            return Err(format!(
                                "{} can't key in {}. It can key in: {}.",
                                device.name,
                                out.mode,
                                keyed.join(", ")
                            ));
                        }
                    }
                    out.keyer = keyer;
                    keyer_given = Some(keyer);
                }
                "kind" => {
                    screen.kind = match value.to_lowercase().as_str() {
                        "audience" => Kind::Audience,
                        "stage" => Kind::Stage,
                        other => return Err(format!("kind is audience or stage, not {other}.")),
                    };
                    // There is always one audience screen, as in the Screens window.
                    if screen.kind == Kind::Stage
                        && state.screens[index].kind == Kind::Audience
                        && audience_screens(&state.screens) <= 1
                    {
                        return Err(always_one_audience_screen(&names[index]));
                    }
                    said.push(format!(
                        "a{} {value} screen",
                        if value.eq_ignore_ascii_case("audience") { "n" } else { "" }
                    ));
                }
                "layers" => {
                    let wanted: Vec<String> =
                        value.split(',').map(|w| w.trim().to_lowercase()).filter(|w| !w.is_empty()).collect();
                    let known = ["slides", "media", "props", "messages", "announcements"];
                    if let Some(bad) = wanted.iter().find(|w| !known.contains(&w.as_str()) && w.as_str() != "all") {
                        return Err(format!(
                            "{bad} isn't a layer: slides, media, props, messages, announcements (or all)."
                        ));
                    }
                    let has = |layer: &str| wanted.iter().any(|w| w == layer || w == "all");
                    screen.look.slides = has("slides");
                    screen.look.media = has("media");
                    screen.look.props = has("props");
                    screen.look.messages = has("messages");
                    screen.look.announcements = has("announcements");
                    said.push(format!("shows {}", wanted.join(", ")));
                }
                "voxlive" => {
                    screen.look.voxlive = on_off(key, value)?;
                    said.push(
                        if screen.look.voxlive {
                            "shows VoxLive's captions while they are on screen"
                        } else {
                            "shows nothing in place of VoxLive's captions while they are on screen"
                        }
                        .to_owned(),
                    );
                    voxlive_given = true;
                }
                "color" | "colour" => {
                    screen.look.color = crate::slide_cli::parse_color(value)
                        .ok_or_else(|| format!("{value} isn't a colour: #RRGGBB, #RRGGBBAA or a colour's name."))?;
                    said.push(format!("colour {value}"));
                }
                "edges" | "mask" => {
                    let numbers: Vec<f32> = value
                        .split(',')
                        .map(|n| n.trim().parse::<f32>())
                        .collect::<Result<_, _>>()
                        .map_err(|_| "edges are four numbers, in slide pixels: left,top,right,bottom".to_owned())?;
                    let [left, top, right, bottom] = numbers.as_slice() else {
                        return Err("edges are four numbers, in slide pixels: left,top,right,bottom".to_owned());
                    };
                    if numbers.iter().any(|n| !(0.0..=540.0).contains(n)) {
                        return Err("Each edge covers 0 to 540 slide pixels.".to_owned());
                    }
                    screen.look.mask = [*left, *top, *right, *bottom];
                    said.push(format!("edges covered {left},{top},{right},{bottom}"));
                }
                "theme" => {
                    screen.theme = if value.eq_ignore_ascii_case("main") || value.eq_ignore_ascii_case("none") {
                        None
                    } else {
                        let (ids, names): (Vec<sp_model::Uuid>, Vec<String>) = theme_names.iter().cloned().unzip();
                        Some(theme_names[find_by_id("theme", &names, &ids, value)?].0)
                    };
                    said.push(format!("theme {value}"));
                }
                "layout" => {
                    let (ids, names): (Vec<sp_model::Uuid>, Vec<String>) = layouts.iter().cloned().unzip();
                    let which = find_by_id("stage layout", &names, &ids, value)
                        .map_err(|problem| format!("{problem} The stage layouts: {}.", names.join(", ")))?;
                    screen.stage_layout = Some(layouts[which].0);
                    said.push(format!("stage layout {}", names[which]));
                }
                other => return Err(format!("{other} isn't a screen setting. {usage}")),
            }
        }
        said.extend(weigh_background(&mut screen, keyer_given, background, alpha)?);
        if (background == Some(true) || screen.look.key_of.is_some()) && screen.kind != Kind::Audience {
            return Err(format!("{} is a stage screen; only an audience screen is see-through or a key.", screen.name));
        }
        // A stage screen shows the words on screen, never VoxLive's captions.
        if voxlive_given && screen.kind != Kind::Audience {
            return Err(format!(
                "{} is a stage screen, which never shows VoxLive's captions; the switch is for an audience screen.",
                screen.name
            ));
        }
        if background == Some(true) && screen.look.key_of.is_some() {
            said.push("(a key shows its screen's key, not a background of its own)".to_owned());
        }
        // Sound goes with a screen sent over NDI; the choice is kept for one that isn't.
        if words[at..].iter().any(|setting| setting.to_lowercase().starts_with("sound="))
            && !matches!(screen.output, Output::Ndi(_))
        {
            said.push("(sound goes out with a screen sent over NDI; this one isn't)".to_owned());
        }
        if words[at..].iter().any(|setting| setting.to_lowercase().starts_with("rate="))
            && !matches!(screen.output, Output::Ndi(_))
        {
            said.push("(the rate is for a screen sent over NDI; this one isn't)".to_owned());
        }
        let was = std::mem::replace(&mut state.screens[index], screen);
        // Switched off, a name being typed for an NDI output in the Screens window is let go,
        // as the card's switch lets it go.
        if switched == Some(false) {
            state.ndi_draft = None;
        }
        state.screens_changed = true;
        Ok(Reply::done(format!("The screen {}: {}.", was.name, said.join(", "))))
    }

    /// The displays connected now, as the operator's window sees them (the event loop's own list
    /// can be empty in a quiet run), else as the screens were last placed.
    pub(crate) fn connected_displays(&self) -> Vec<crate::displays::DisplayInfo> {
        let Some(running) = self.running.as_ref() else { return Vec::new() };
        // (A screens-only copy has no window: the screens as last placed.)
        let window = running.home_window.window();
        let monitors: Vec<_> = window.map(|window| window.available_monitors().collect()).unwrap_or_default();
        if let Some(window) = window
            && !monitors.is_empty()
        {
            return crate::display_list(monitors.into_iter(), window.primary_monitor());
        }
        if !running.home_state.displays.is_empty() {
            return running.home_state.displays.clone();
        }
        // Where even that is empty (a run started where the system lists no monitors), at least
        // the display the window is on.
        window
            .and_then(|window| {
                let monitor = window.current_monitor()?;
                Some(crate::display_list(std::iter::once(monitor), window.primary_monitor()))
            })
            .unwrap_or_default()
    }

    /// The DeckLink devices as last found, and how the driver stands.
    fn decklink_found(&self) -> sp_decklink::Found {
        self.running
            .as_ref()
            .map_or(sp_decklink::Found { driver: sp_decklink::Driver::Looking, devices: Vec::new() }, |running| {
                running.home_state.decklink.clone()
            })
    }

    /// `decklink`: the DeckLink devices, the formats each plays out in and whether each can key,
    /// numbered for `screen set SCREEN output=decklink:NUMBER`. Asks for them to be listed again
    /// too (a card's profile may have changed, which the driver doesn't tell of).
    pub(crate) fn ctl_decklink(&self) -> Result<Reply, String> {
        if let Some(discovery) = self.running.as_ref().and_then(|running| running.decklink.as_ref()) {
            discovery.refresh();
        }
        let found = self.decklink_found();
        if !matches!(found.driver, sp_decklink::Driver::Ready(_)) {
            let words = found.driver.in_words();
            return Ok(Reply::with(words.clone(), serde_json::json!({"driver": words, "devices": []})));
        }
        if found.devices.is_empty() {
            let words = "No DeckLink devices: Desktop Video sees no card.".to_owned();
            return Ok(Reply::with(words, serde_json::json!({"driver": found.driver.in_words(), "devices": []})));
        }
        let lines: Vec<String> = found
            .devices
            .iter()
            .map(|device| {
                if !device.usable() {
                    return format!("{} (can't play out in its card's present profile)", device.name);
                }
                let modes: Vec<&str> = device.offered().map(|mode| mode.name.as_str()).collect();
                let start = device
                    .start(false)
                    .map_or(String::new(), |start| format!("; a new output starts in {}", start.in_words()));
                format!(
                    "{}: {}, {}; formats {}{start}",
                    device.name,
                    device.connections_in_words(),
                    device.keying_in_words(),
                    modes.join(", ")
                )
            })
            .collect();
        let data: Vec<serde_json::Value> = found
            .devices
            .iter()
            .map(|device| {
                serde_json::json!({
                    "name": device.name,
                    "model": device.model,
                    "id": device.id,
                    "usable": device.usable(),
                    "connections": device.connections_in_words(),
                    "external_keying": device.external_keying,
                    "internal_keying": device.internal_keying,
                    "formats": device.offered().map(|mode| mode.name.clone()).collect::<Vec<_>>(),
                    "keyed_formats": device.offered().filter(|mode| mode.keying).map(|mode| mode.name.clone()).collect::<Vec<_>>(),
                    "default_format": device.default_mode().map(|mode| mode.name.clone()),
                    "default_format_from": device.start(false).map(|start| if start.from_card() { "card" } else { "usual" }),
                    "default_format_words": device.start(false).map(|start| start.in_words()),
                    "card_format": device.card_format(false).name(),
                })
            })
            .collect();
        Ok(Reply::with(
            crate::control::numbered(&lines),
            serde_json::json!({"driver": found.driver.in_words(), "devices": data}),
        ))
    }

    /// `displays`: the displays connected now, by name, with their size and which is the main one.
    pub(crate) fn ctl_displays(&self) -> Result<Reply, String> {
        let displays = self.connected_displays();
        let lines: Vec<String> = displays
            .iter()
            .map(|d| format!("{} ({}x{}){}", d.name, d.w, d.h, if d.main { ", the main display" } else { "" }))
            .collect();
        let data: Vec<serde_json::Value> = displays
            .iter()
            .map(|d| serde_json::json!({"name": d.name, "width": d.w, "height": d.h, "main": d.main}))
            .collect();
        Ok(Reply::with(crate::control::numbered(&lines), serde_json::json!(data)))
    }

    /// `settings`, and `settings set key=value…`: the choices kept between runs.
    pub(crate) fn ctl_settings(&mut self, args: &[String]) -> Result<Reply, String> {
        let usage = "settings | settings set transition=KIND[:SECONDS] media_transition=… copyright=never|first|last|every \
                     end_look_mark=star|dash|degree|bullet|dot|small-square|square end_look_size=40-160 \
                     end_look_colour=words|#RRGGBB end_look_place=under|bottom end_look_under=each|last \
                     church_languages=CODE,… \
                     ccli_licence=TEXT continuous=on|off end_mark=on|off view=grid|words|table \
                     slide_size=small|medium|large columns=2-7 \
                     language=auto|en|es|ru|uk|de interface_size=auto|80|90|100|125|150|175 room_name=NAME \
                     keys_on_buttons=on|off live_edit=on|off start_at_login=on|off";
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        if args.get(1).is_none() {
            let prefs = state.prefs();
            // Read from the system, never remembered.
            let start_at_login = crate::start_at_login::is_on();
            let transition = |t: Option<sp_model::Transition>| {
                t.map_or("Dissolve".to_owned(), |t| crate::service_cli::transition_words(Some(&t)))
            };
            let lines = [
                format!("transition: {}", transition(prefs.transition)),
                format!("media transition: {}", transition(prefs.media_transition)),
                format!("copyright line: {}", prefs.copyright_show.name()),
                format!("CCLI licence: {}", if prefs.ccli_licence.is_empty() { "(none)" } else { &prefs.ccli_licence }),
                format!(
                    "audience screens at start: {}",
                    if crate::macros::starts_with_audience_off(&state.macros) {
                        "off (a macro run when SoftPresenter opens switches them off)"
                    } else {
                        "on"
                    }
                ),
                format!("continuous: {}", if prefs.continuous { "on" } else { "off" }),
                format!("end mark: {}", if prefs.end_mark { "on" } else { "off" }),
                crate::settings_cli::end_look_words(&self.end_look_now()),
                format!(
                    "church languages: {}",
                    if state.church_languages.is_empty() {
                        "(not chosen: the computer's)".to_owned()
                    } else {
                        state.church_languages.join(", ")
                    }
                ),
                format!(
                    "slides: {}, {}",
                    view_words(&prefs.slide_view),
                    slide_size_words(prefs.slide_size, prefs.columns)
                ),
                format!("language: {}", prefs.language),
                interface_size_words(state.interface_size, state.zoom_now),
                format!(
                    "room name: {}",
                    if prefs.room_name.is_empty() { "(none: the computer's name)" } else { &prefs.room_name }
                ),
                format!("keys on buttons: {}", if prefs.keys_on_buttons { "on" } else { "off" }),
                format!(
                    "live edit: {}",
                    if state.live_edit {
                        "on (a change to a slide on screen shows there at once; off again when SoftPresenter quits)"
                    } else {
                        "off (a change to a slide on screen shows there when it is next shown)"
                    }
                ),
                start_at_login_words(&start_at_login),
            ];
            let mut data = serde_json::to_value(&prefs).unwrap_or_default();
            // The size as View › Size names it (`null` when `columns` says how many go across).
            data["slide_size"] = serde_json::json!(prefs.slide_size.map(|size| SLIDE_SIZE_NAMES[size_step(size)]));
            data["end_look"] = serde_json::to_value(self.end_look_now()).unwrap_or_default();
            // The Edit view's Live Edit: the window's own, until the app quits, not kept with the
            // settings.
            data["live_edit"] = serde_json::json!(state.live_edit);
            // Settings › About's Start when this computer starts, as the system has it (`null`
            // when it can't be read).
            data["start_at_login"] = serde_json::json!(start_at_login.ok());
            return Ok(Reply::with(lines.join("\n"), data));
        }
        if !args[1].eq_ignore_ascii_case("set") || args.len() < 3 {
            return Err(usage.to_owned());
        }
        let mut said = Vec::new();
        let mut changes: Vec<Change> = Vec::new();
        // The main theme's end of song look, and the church's languages: not the window's own
        // choices but a theme's and the setup's, given once all the settings are read.
        let (mut end_look, mut end_look_changed, mut church) = (self.end_look_now(), false, None);
        // Start when this computer starts: the system's own, changed once every key is read.
        let mut start_at_login = None;
        for setting in args.get(2..).unwrap_or_default() {
            let (key, value) = setting.split_once('=').ok_or_else(|| format!("{setting} isn't key=value. {usage}"))?;
            match key.to_lowercase().as_str() {
                "transition" | "media_transition" => {
                    let words: Vec<String> =
                        value.split([':', ' ']).filter(|w| !w.is_empty()).map(str::to_owned).collect();
                    let media = key.eq_ignore_ascii_case("media_transition");
                    // The direction not typed is the one it has, as Settings › Slides keeps it.
                    let was = if media { state.media_transition } else { state.transition };
                    let transition = crate::service_cli::parse_transition(&words, Some(was))?.unwrap_or_default();
                    said.push(format!(
                        "{} {}",
                        if media { "media transition" } else { "transition" },
                        crate::service_cli::transition_words(Some(&transition))
                    ));
                    changes.push(Box::new(move |state| {
                        if media {
                            state.media_transition = transition;
                        } else {
                            state.transition = transition;
                        }
                    }));
                }
                "copyright" => {
                    let show = match value.to_lowercase().as_str() {
                        "never" | "off" => crate::service::CopyrightShow::Never,
                        "first" => crate::service::CopyrightShow::FirstSlide,
                        "last" => crate::service::CopyrightShow::LastSlide,
                        "every" | "all" => crate::service::CopyrightShow::EverySlide,
                        other => return Err(format!("copyright is never, first, last or every, not {other}.")),
                    };
                    said.push(format!("copyright line {}", show.name().to_lowercase()));
                    changes.push(Box::new(move |state| state.copyright_show = show));
                }
                // Any text on one line, as Settings › Slides' field takes it (a licence may have
                // letters: CSPL-12345).
                "ccli_licence" | "ccli" | "licence" | "license" => {
                    if value.contains(['\n', '\r']) {
                        let said = "A CCLI licence is one line.";
                        crate::control::note_refusal(
                            said,
                            crate::commands::codes::Code::BadRequest,
                            serde_json::json!({}),
                        );
                        return Err(said.to_owned());
                    }
                    let value = value.trim().to_owned();
                    said.push(format!("CCLI licence {value}"));
                    changes.push(Box::new(move |state| state.ccli_licence = value));
                }
                "start_audience" => {
                    return Err("Starting with the audience screens off is a macro step now: macro new NAME, macro \
                                add NAME audience off, then macro startup NAME on."
                        .to_owned());
                }
                "continuous" => {
                    let on = on_off(key, value)?;
                    said.push(format!("continuous {}", if on { "on" } else { "off" }));
                    changes.push(Box::new(move |state| state.continuous = on));
                }
                "end_mark" => {
                    let on = on_off(key, value)?;
                    said.push(format!("end mark {}", if on { "on" } else { "off" }));
                    changes.push(Box::new(move |state| state.end_mark = on));
                }
                // Settings › Keys › Show keys on buttons (and the switch at the foot of the key
                // list): a small tag beside each button with its key, all the time.
                "keys_on_buttons" => {
                    let on = on_off(key, value)?;
                    said.push(format!("keys on buttons {}", if on { "on" } else { "off" }));
                    changes.push(Box::new(move |state| state.keys_on_buttons = on));
                }
                // The Edit view's Live Edit checkbox, which follows it: with it on, a change to a
                // slide on screen (from the window, `sp`, a page or an assistant) shows there at
                // once; off, when the slide is next shown. Off again at every start, as the
                // checkbox is.
                "live_edit" => {
                    let on = on_off(key, value)?;
                    said.push(format!("Live Edit {}", if on { "on" } else { "off" }));
                    changes.push(Box::new(move |state| state.live_edit = on));
                }
                "start_with" => {
                    return Err("What plays when SoftPresenter opens is a macro now: macro new NAME, macro add NAME \
                                announce SONG (or announce media ITEM, announce media-playlist NAME), then macro \
                                startup NAME on."
                        .to_owned());
                }
                "view" => {
                    // `easy` is the old word for Words Only, kept for scripts.
                    let (view, word) = match value.to_lowercase().as_str() {
                        "grid" => (crate::home::SlideView::Grid, "grid"),
                        "words" | "easy" => (crate::home::SlideView::Easy, "easy"),
                        "table" => (crate::home::SlideView::Table, "table"),
                        other => return Err(format!("view is grid, words or table, not {other}.")),
                    };
                    said.push(view_words(word).to_owned());
                    changes.push(Box::new(move |state| state.slide_view = view));
                }
                // As View › Size: the slides' size, so as many go across as fit.
                "slide_size" => {
                    let typed = value.to_lowercase();
                    let step = SLIDE_SIZE_NAMES
                        .iter()
                        .position(|name| *name == typed)
                        .ok_or_else(|| format!("slide_size is small, medium or large, not {value}."))?;
                    let size = crate::media_row::SLIDE_SIZES[step];
                    said.push(format!("{typed} slides"));
                    changes.push(Box::new(move |state| state.slide_size = Some(size)));
                }
                "columns" => {
                    // The slides are drawn two to seven across, whatever is kept.
                    let columns =
                        value.parse::<usize>().ok().filter(|c| (2..=7).contains(c)).ok_or("columns is 2 to 7.")?;
                    said.push(format!("{columns} slides across"));
                    // So many across, whatever size View › Size had chosen.
                    changes.push(Box::new(move |state| {
                        state.columns = columns;
                        state.slide_size = None;
                    }));
                }
                // As Settings › Language: the app's own words, now (remote pages are
                // sent the change, in their words too).
                "language" => {
                    let typed = value.to_lowercase();
                    let choice = crate::i18n::Choice::ALL
                        .into_iter()
                        .find(|choice| choice.code() == typed)
                        .ok_or_else(|| format!("language is auto, en, es, ru, uk or de, not {value}."))?;
                    said.push(format!("language {}", choice.code()));
                    changes.push(Box::new(move |_| crate::i18n::set_choice(choice)));
                }
                // As Settings › Slides › In your window: how large the windows draw everything.
                "interface_size" | "size" => {
                    use crate::interface_size::InterfaceSize;
                    let size = interface_size_typed(value)?;
                    said.push(match size {
                        InterfaceSize::Automatic => "interface size automatic".to_owned(),
                        InterfaceSize::Percent(n) => format!("interface size {n}%"),
                    });
                    changes.push(Box::new(move |state| state.interface_size = size));
                }
                // The name on the waiting screen of a copy that runs its screens only.
                "room_name" | "room" => {
                    let name = crate::room_screen::name_typed(value)?;
                    said.push(if name.is_empty() {
                        "room name the computer's".to_owned()
                    } else {
                        format!("room name {name}")
                    });
                    changes.push(Box::new(move |state| state.room_name = name));
                }
                // As Settings › Slides › Change how it looks…: the main theme's look.
                look if look.starts_with("end_look_") => {
                    let set = crate::settings_cli::end_look_set(end_look, look, value);
                    let (changed, words) = set.unwrap_or_else(|| Err(format!("{look} isn't a setting. {usage}")))?;
                    (end_look, end_look_changed) = (changed, true);
                    said.push(words);
                }
                // As the setup's Languages step: the church's languages, top first.
                "church_languages" => {
                    let languages = crate::settings_cli::church_languages_typed(value)?;
                    said.push(format!("church languages {}", languages.join(", ")));
                    church = Some(languages);
                }
                // Settings › About › Start when this computer starts: the computer's sign-in
                // items, which a test copy, or one not installed, leaves as they are.
                "start_at_login" => start_at_login = Some(on_off(key, value)?),
                other => return Err(format!("{other} isn't a setting. {usage}")),
            }
        }
        // The system's first: when it refuses, nothing else is changed either.
        if let Some(on) = start_at_login {
            let now = crate::start_at_login::set(on)?;
            let words = if now { "on" } else { "off" };
            let kept = if now == on { "" } else { " (the computer kept it so)" };
            said.push(format!("start with the computer {words}{kept}"));
            if let Some(running) = self.running.as_mut() {
                running.home_state.start_at_login = None;
            }
        }
        if let Some(running) = self.running.as_mut() {
            for change in changes {
                change(&mut running.home_state);
            }
            running.home_window.request_redraw();
        }
        if end_look_changed {
            self.give_end_look(end_look);
        }
        if let Some(languages) = church {
            self.keep_church_languages(languages);
        }
        Ok(Reply::done(format!("Settings: {}.", said.join(", "))))
    }

    /// `view words [SONG]` (or `view reflow`): Edit Words, the song's words as text to change.
    pub(crate) fn view_words(&mut self, typed: &str) -> Result<Reply, String> {
        let at = if typed.trim().is_empty() { self.show.selected() } else { self.find_song(typed)? };
        let song = self.show.presentations().get(at).cloned().ok_or("That song is gone.")?;
        let text = sp_model::to_song_text(&song);
        // Testing aid: SOFTPRESENTER_WORDS_TYPED=<words> puts these after the song's words, as
        // if typed there, to try what keeps words typed and never finished with Done.
        let typed = crate::testing_aids::var("SOFTPRESENTER_WORDS_TYPED");
        self.with_state(|state| {
            // Words being typed for another song are left first (`leave_words`), and words left
            // for this one come back; the song's own words take the place of those being typed
            // for this one.
            if state.reflow.as_ref().is_some_and(|(open, _)| *open == at) {
                state.reflow = None;
                state.reflow_from = None;
            }
            state.open_words(at, || text);
            if let (Some(typed), Some((_, words))) = (typed, state.reflow.as_mut()) {
                words.push_str(&typed);
            }
        });
        Ok(Reply::done(format!("Editing the words of {}.", song.title)))
    }
}

/// The Interface size `sp settings set interface_size=` was given: `auto` (or `automatic`), or
/// one of the percentages, with or without its `%`.
fn interface_size_typed(value: &str) -> Result<crate::interface_size::InterfaceSize, String> {
    use crate::interface_size::InterfaceSize;
    let typed = value.trim().trim_end_matches('%').to_lowercase();
    InterfaceSize::ALL
        .into_iter()
        .find(|size| size.code() == typed || (typed == "automatic" && *size == InterfaceSize::Automatic))
        .ok_or_else(|| format!("interface_size is auto, 80, 90, 100, 125, 150 or 175, not {value}."))
}

/// The Interface size setting as `sp settings` says it, with what the home window draws at now:
/// "interface size: automatic (160% now)".
/// `settings`' line for Start when this computer starts: as the system has it, and why this
/// copy can't change it, when it can't.
fn start_at_login_words(on: &Result<bool, String>) -> String {
    let now = match on {
        Ok(true) => "on".to_owned(),
        Ok(false) => "off".to_owned(),
        Err(why) => format!("not known ({why})"),
    };
    let refused = crate::start_at_login::refusal().map_or(String::new(), |why| format!(" ({})", why.reply()));
    format!("start with the computer: {now}{refused}")
}

fn interface_size_words(size: crate::interface_size::InterfaceSize, now: f32) -> String {
    let now = (now * 100.0).round();
    match size {
        crate::interface_size::InterfaceSize::Automatic => format!("interface size: automatic ({now}% now)"),
        crate::interface_size::InterfaceSize::Percent(n) if f32::from(n) > now => {
            format!("interface size: {n}% ({now}% now, as large as the window has room for)")
        }
        crate::interface_size::InterfaceSize::Percent(n) => format!("interface size: {n}%"),
    }
}

/// The words `settings` names View › Size's sizes by, in the order of
/// [`crate::media_row::SLIDE_SIZES`].
const SLIDE_SIZE_NAMES: [&str; 3] = ["small", "medium", "large"];

/// Which of View › Size's sizes a kept size is: the nearest.
fn size_step(size: u16) -> usize {
    crate::media_row::nearest_size(f32::from(size))
}

/// How big the slides are, as `settings` says it: the size View › Size chose, else so many
/// across.
fn slide_size_words(size: Option<u16>, columns: usize) -> String {
    match size {
        Some(size) => format!("{} slides", SLIDE_SIZE_NAMES[size_step(size)]),
        None => format!("{columns} across"),
    }
}

/// How the slides' view is said, by the word the settings keep it by: "grid view", "Words
/// Only", "table view".
fn view_words(kept: &str) -> &'static str {
    match kept {
        "easy" => "Words Only",
        "table" => "table view",
        _ => "grid view",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::Alpha;

    fn on_card(keyer: Keyer, see_through: Option<Alpha>) -> Screen {
        let mut screen = Screen::new(
            "Switcher".to_owned(),
            Output::DeckLink(DeckLinkOut {
                device: "DeckLink Duo (1)".to_owned(),
                id: None,
                mode: "1080p29.97".to_owned(),
                keyer: Keyer::Off,
            }),
        );
        // As the loop leaves it: the keyer set on the output, the background not yet weighed.
        if let Output::DeckLink(out) = &mut screen.output {
            out.keyer = keyer;
        }
        screen.look.see_through = see_through;
        screen
    }

    fn args(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn the_short_way_to_switch_voxlives_captions_is_one_screen_set_with_one_setting() {
        let short = |line: &str| short_form(&args(line)).map(|set| set.join(" "));
        assert_eq!(short("screen Stream voxlive off").as_deref(), Some("screen set Stream voxlive=off"));
        assert_eq!(short("screen 2 VoxLive ON").as_deref(), Some("screen set 2 voxlive=on"));
        assert_eq!(short("screen Live Stream voxlive off").as_deref(), Some("screen set Live Stream voxlive=off"));
        // A name sent as one word, spaces and all (the remote page sends its words so).
        let one = vec!["screen".to_owned(), "Live Stream".to_owned(), "voxlive".to_owned(), "on".to_owned()];
        assert_eq!(
            short_form(&one),
            Some(vec!["screen".into(), "set".into(), "Live Stream".into(), "voxlive=on".into()])
        );
        // Anything else is left as it is: a sub-command, no screen, another value, or a name
        // holding a setting (`screen set` would read it as one).
        for line in [
            "screen set Stream voxlive off",
            "screen add audience voxlive on",
            "screen delete voxlive on",
            "screen voxlive off",
            "screen Stream voxlive maybe",
            "screen Stream voxlive=off",
            "screen Front output=ndi:Church voxlive on",
            "screen output=ndi:Church voxlive on",
            "screens Stream voxlive off",
            "screen Stream sound off",
        ] {
            assert_eq!(short(line), None, "{line}");
        }
    }

    #[test]
    fn sp_takes_every_interface_size_and_says_a_smaller_one_as_chosen() {
        use crate::interface_size::InterfaceSize;
        // Every choice the setting offers, by the code the settings file keeps it by, with a
        // `%` too: the usage and the refusal name them all.
        for size in InterfaceSize::ALL {
            assert_eq!(interface_size_typed(&size.code()), Ok(size));
            assert_eq!(InterfaceSize::from_code(&size.code()), size, "kept in the settings file as it was typed");
            if let InterfaceSize::Percent(n) = size {
                assert_eq!(interface_size_typed(&format!("{n}%")), Ok(size));
                let refused = interface_size_typed("70").unwrap_err();
                assert!(refused.contains(&format!(" {n}")), "{refused}");
            }
        }
        assert_eq!(interface_size_typed("80"), Ok(InterfaceSize::Percent(80)));
        assert_eq!(interface_size_typed(" 90% "), Ok(InterfaceSize::Percent(90)));
        assert_eq!(interface_size_typed("Automatic"), Ok(InterfaceSize::Automatic));
        for odd in ["70", "85", "0.8", "small", ""] {
            assert!(interface_size_typed(odd).is_err(), "{odd:?}");
        }
        // Said as chosen: a smaller size always has room, so there is no "now" to add.
        assert_eq!(interface_size_words(InterfaceSize::Percent(80), 0.8), "interface size: 80%");
        assert_eq!(interface_size_words(InterfaceSize::Percent(90), 0.9), "interface size: 90%");
        assert_eq!(
            interface_size_words(InterfaceSize::Percent(150), 1.1),
            "interface size: 150% (110% now, as large as the window has room for)"
        );
    }

    #[test]
    fn output_off_switches_a_screen_off_and_naming_its_output_brings_it_back() {
        let found = sp_decklink::Found { driver: sp_decklink::Driver::Looking, devices: Vec::new() };
        let words = |typed: &str| typed.split(' ').map(str::to_owned).collect::<Vec<_>>();
        let mut stream = Screen::new("Stream".to_owned(), Output::Ndi("Church Stream".to_owned()));
        let said = set_output(&mut stream, &words("off"), &found).unwrap();
        assert_eq!(said, "switched off, keeping NDI as Church Stream for when it is on again");
        assert!(!stream.on && stream.output == Output::Ndi("Church Stream".to_owned()));
        assert_eq!(set_output(&mut stream, &words("ndi Church Stream"), &found).unwrap(), "on NDI as Church Stream");
        assert!(stream.on);
        // A DeckLink screen keeps its format and keyer while off.
        let mut switcher = on_card(Keyer::External, Some(Alpha::Premultiplied));
        let before = switcher.output.clone();
        set_output(&mut switcher, &words("off"), &found).unwrap();
        assert!(!switcher.on && switcher.output == before);
        // One going nowhere stays so.
        let mut spare = Screen::new("Spare".to_owned(), Output::Off);
        set_output(&mut spare, &words("off"), &found).unwrap();
        assert!(spare.is_off() && spare.output == Output::Off);
    }

    #[test]
    fn a_keyer_given_to_sp_sets_the_background_too_and_an_alpha_given_with_it_wins() {
        // Keyed: see-through, premultiplied, and said.
        let mut screen = on_card(Keyer::External, None);
        let said = weigh_background(&mut screen, Some(Keyer::External), None, None).unwrap();
        assert_eq!(said, ["fill and key from the card's keyer, see-through, premultiplied alpha"]);
        assert_eq!(screen.look.see_through, Some(Alpha::Premultiplied));
        // An alpha in the same command wins, typed before the keyer or after it.
        let mut screen = on_card(Keyer::Internal, None);
        let said = weigh_background(&mut screen, Some(Keyer::Internal), None, Some(Alpha::Straight)).unwrap();
        assert_eq!(said, ["keyed by the card over its input, see-through, straight alpha"]);
        assert_eq!(screen.look.see_through, Some(Alpha::Straight));
        // Off: solid.
        let mut screen = on_card(Keyer::Off, Some(Alpha::Premultiplied));
        assert_eq!(weigh_background(&mut screen, Some(Keyer::Off), None, None).unwrap(), ["keyer off", "solid"]);
        assert_eq!(screen.look.see_through, None);
        // Off, but see-through asked for too (a fill whose key goes out on another output).
        let mut screen = on_card(Keyer::Off, Some(Alpha::Premultiplied));
        let said = weigh_background(&mut screen, Some(Keyer::Off), Some(true), None).unwrap();
        assert_eq!(said, ["keyer off", "see-through, straight alpha"]);
        let mut screen = on_card(Keyer::Off, None);
        let refused = weigh_background(&mut screen, Some(Keyer::Off), None, Some(Alpha::Straight)).unwrap_err();
        assert!(refused.contains("is solid"), "{refused}");
    }

    #[test]
    fn a_keyed_screen_cant_be_made_solid_but_by_turning_its_keyer_off() {
        let mut screen = on_card(Keyer::External, Some(Alpha::Premultiplied));
        let refused = weigh_background(&mut screen, None, Some(false), None).unwrap_err();
        assert!(refused.contains("keyer=off makes it solid"), "{refused}");
        let refused = weigh_background(&mut screen, Some(Keyer::External), Some(false), None).unwrap_err();
        assert!(refused.contains("keyer=off makes it solid"), "{refused}");
        // Its soft edges can still change.
        assert_eq!(weigh_background(&mut screen, None, None, Some(Alpha::Straight)).unwrap(), ["straight alpha"]);
        assert_eq!(screen.look.see_through, Some(Alpha::Straight));
        assert!(weigh_background(&mut screen, None, None, None).unwrap().is_empty(), "nothing asked, nothing said");
        // A stage screen isn't keyed: its picture is always solid, so its key would be all white.
        let mut stage = Screen { kind: Kind::Stage, ..on_card(Keyer::External, None) };
        let refused = weigh_background(&mut stage, Some(Keyer::External), None, None).unwrap_err();
        assert!(refused.contains("stage screen"), "{refused}");
        // A keyed screen made a stage screen (kind=stage) has its keyer turned off.
        let said = weigh_background(&mut stage, None, None, None).unwrap();
        assert_eq!(said, ["keyer off, as a stage screen is never keyed"]);
        assert!(matches!(&stage.output, Output::DeckLink(out) if out.keyer == Keyer::Off));
        // A screen not on a DeckLink output by the end of the command keeps its background.
        let mut window = Screen::new("Window".to_owned(), Output::Window);
        assert!(weigh_background(&mut window, Some(Keyer::External), None, None).unwrap().is_empty());
        assert_eq!(window.look.see_through, None);
    }
}
