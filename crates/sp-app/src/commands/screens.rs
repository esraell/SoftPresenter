//! The screens on plan and apply (`commands::perform`): `test` and `identify`, `screen add`
//! (`screen add stream`, a screen for the stream in one step, among it),
//! `set` (its short way `screen SCREEN voxlive on|off` too) and `delete`.
//!
//! Each plan reads its words as the command always did, with the same refusals, and changes
//! nothing: a screen's new settings are weighed on a copy of it, from the screens, the displays
//! connected and the DeckLink outputs as last found. No display, NDI output or card is opened,
//! asked or closed for a plan, and carrying one out only puts the screens' settings down, as the
//! Screens window does: the outputs follow them from there. It is refused (`changed`) when the
//! screens aren't as the plan found them.
//!
//! An AI assistant's `screen set` never comes here, planned or carried out, at any level: what
//! it may set is carried out by its own rules (`App::mcp_screen_setup`), under Full control too,
//! and any other setting is refused before a plan is made (`mcp::policy`).
//!
//! Words no row fits (`screen`, `screen foo`, `test zzz`) come through the same two halves
//! (`App::ctl_screen`, `App::ctl_test`), so there is one way of reading them.

use serde_json::{Value, json};
use sp_model::{Keep, Placing, Uuid};

use super::codes::Code;
use super::ids::find as find_by_id;
use super::perform::{Outcome, Plan, Refusal, Run, Step};
use super::resolve::Parsed;
use crate::control::Reply;
use crate::displays::DisplayInfo;
use crate::home::HomeState;
use crate::i18n::{t, tf};
use crate::props::TestPattern;
use crate::screen_cli::{
    always_one_audience_screen, audience_screens, decklink_mode, on_off, output_words, parse_output, set_output,
    short_form, weigh_background,
};
use crate::screens::{Keyer, Kind, Output, Screen, free_ndi_name, next_stream_name};

/// The screen rows' two halves.
pub const RUN: Run = Run { plan, apply };

/// A screen row's plan: what it does.
#[derive(Clone, Debug)]
pub struct Planned(Change);

#[derive(Clone, Debug)]
enum Change {
    /// A test pattern on the audience screens, or none.
    Test(Option<TestPattern>),
    /// The wall test picture on every screen, or on the one named.
    Wall(Option<(Uuid, String)>),
    Identify(bool),
    /// A new screen; it gets its id as it is made. `said`: where it goes, in the reply's words;
    /// `waits`: that is a display not connected as it was planned.
    Add {
        kind: Kind,
        name: String,
        output: Output,
        said: String,
        waits: bool,
    },
    /// A new screen for the stream ([`Screen::stream`]), sent over NDI as `ndi`. `theme`: its
    /// theme isn't among the themes yet, and is added with it.
    AddStream {
        name: String,
        ndi: String,
        theme: bool,
    },
    /// The screen at `at` as it will be, with what the reply says of it, and the settings given.
    Set {
        against: Vec<Screen>,
        at: usize,
        after: Box<Screen>,
        said: Vec<String>,
        keys: Vec<String>,
        switched_off: bool,
    },
    /// The screen at `at` deleted; done only with `--yes`.
    Delete {
        against: Vec<Screen>,
        at: usize,
        yes: bool,
    },
}

/// What a screen's words are read against.
pub(crate) struct Look<'a> {
    screens: &'a [Screen],
    /// How large each one's display is, where it is known.
    sizes: &'a [Option<(u32, u32)>],
    themes: Vec<(Uuid, String)>,
    layouts: Vec<(Uuid, String)>,
    /// The displays connected now, listed only for a screen that goes to one.
    connected: Box<dyn Fn() -> Vec<DisplayInfo> + 'a>,
    /// The DeckLink outputs as last found.
    found: &'a sp_decklink::Found,
    /// Sending over NDI is turned on at the computer (`AtComputer::Ndi`); `on=on` brings back an
    /// NDI screen as `output=ndi:` would, so it is refused where that is: the refusal, for a
    /// command that came from elsewhere.
    ndi_elsewhere: Option<String>,
}

impl<'a> Look<'a> {
    pub(crate) fn of(app: &'a crate::App) -> Result<Look<'a>, String> {
        let state = &app.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        Ok(Look {
            screens: &state.screens,
            sizes: &state.screen_sizes,
            themes: app.themes.iter().map(|theme| (theme.id, theme.name.clone())).collect(),
            layouts: state.stage_layouts.iter().map(|layout| (layout.id, layout.name.clone())).collect(),
            connected: Box::new(|| app.connected_displays()),
            found: &state.decklink,
            ndi_elsewhere: app.only_at_the_computer(crate::remote::policy::AtComputer::Ndi).err(),
        })
    }

    /// The screen a name, a number or an id stands for.
    fn screen(&self, typed: &str) -> Result<usize, String> {
        let (names, ids): (Vec<String>, Vec<Uuid>) =
            self.screens.iter().map(|screen| (screen.name.clone(), screen.id)).unzip();
        find_by_id("screen", &names, &ids, typed)
    }
}

/// The displays connected now, in words, when the one called `name` isn't among them.
fn not_connected(look: &Look<'_>, name: &str) -> Option<String> {
    let connected = (look.connected)();
    if connected.iter().any(|display| display.is_named(name)) {
        return None;
    }
    let names: Vec<&str> = connected.iter().map(|display| display.name.as_str()).collect();
    Some(if names.is_empty() { "none".to_owned() } else { names.join(", ") })
}

impl Planned {
    pub fn words(&self) -> String {
        match &self.0 {
            Change::Test(Some(TestPattern::ColorBars)) => {
                t("control.plan.screen.test_bars", "Show colour bars on the audience screens.").to_owned()
            }
            Change::Test(Some(TestPattern::Grid)) => {
                t("control.plan.screen.test_grid", "Show a grid on the audience screens.").to_owned()
            }
            Change::Test(Some(TestPattern::White)) => {
                t("control.plan.screen.test_white", "Show white on the audience screens.").to_owned()
            }
            Change::Test(None) => {
                t("control.plan.screen.test_off", "Take the test pattern off the audience screens.").to_owned()
            }
            Change::Wall(None) => {
                t("control.plan.screen.test_wall", "Show the wall test picture on every screen.").to_owned()
            }
            Change::Wall(Some((_, name))) => tf(
                "control.plan.screen.test_wall_one",
                "Show the wall test picture on the screen {screen}.",
                &[("screen", name)],
            ),
            Change::Identify(true) => t("control.plan.screen.identify_on", "Show each screen's name on it.").to_owned(),
            Change::Identify(false) => {
                t("control.plan.screen.identify_off", "Stop showing each screen's name on it.").to_owned()
            }
            Change::Add { kind, name, output, waits, .. } => {
                let made = if *kind == Kind::Stage {
                    tf("control.plan.screen.add_stage", "Add the stage screen {screen}.", &[("screen", name)])
                } else {
                    tf("control.plan.screen.add_audience", "Add the audience screen {screen}.", &[("screen", name)])
                };
                let goes = if *output == Output::Off {
                    t("control.plan.screen.goes_nowhere", "It goes nowhere until it is told where.")
                } else if *waits {
                    t("control.plan.screen.waits", "The display named isn't connected now, so the screen waits for it.")
                } else {
                    t("control.plan.screen.goes_out", "It is assigned to the output named.")
                };
                format!("{made} {goes}")
            }
            Change::AddStream { name, .. } => tf(
                "control.plan.screen.add_stream",
                "Add the screen {screen} for the stream, sent over NDI. The other screens stay as they are.",
                &[("screen", name)],
            ),
            Change::Set { against, at, keys, .. } => tf(
                "control.plan.screen.set",
                "Change the screen {screen}: {settings}.",
                &[("screen", &against[*at].name), ("settings", &keys.join(", "))],
            ),
            Change::Delete { against, at, .. } => {
                tf("control.plan.screen.delete", "Delete the screen {screen}.", &[("screen", &against[*at].name)])
            }
        }
    }

    /// What is done (`does`), with the test pattern (`pattern`, null for none), whether the names
    /// are shown (`on`), or the `screen` (`id`, `name`; a new one's `name` and `kind`) with
    /// where a new one goes (`output`) or what each setting makes of it (`settings`), as the
    /// reply says them. One to delete says whether `--yes` was given (`yes`): the real call
    /// refuses without it.
    pub fn data(&self) -> Value {
        match &self.0 {
            Change::Test(pattern) => json!({"does": "test", "pattern": pattern.map(pattern_word)}),
            Change::Wall(one) => json!({
                "does": "test",
                "pattern": "wall",
                "screen": one.as_ref().map(|(id, name)| json!({"id": id, "name": name})),
            }),
            Change::Identify(on) => json!({"does": "identify", "on": on}),
            Change::Add { kind, name, output, said, .. } => json!({
                "does": "add",
                "screen": {"name": name, "kind": if *kind == Kind::Stage { "stage" } else { "audience" }},
                "output": (*output != Output::Off).then_some(said),
            }),
            Change::AddStream { name, ndi, .. } => json!({
                "does": "add",
                "screen": {"name": name, "kind": "audience"},
                "output": format!("NDI as {ndi}"),
            }),
            Change::Set { against, at, said, .. } => {
                json!({"does": "set", "screen": named(&against[*at]), "settings": said})
            }
            Change::Delete { against, at, yes } => {
                json!({"does": "delete", "screen": named(&against[*at]), "yes": yes})
            }
        }
    }

    /// The screen made (without the id and revision it gets as it is made), changed or deleted,
    /// as the real call names it.
    pub fn changed(&self) -> Vec<Value> {
        match &self.0 {
            Change::Test(_) | Change::Wall(_) | Change::Identify(_) => Vec::new(),
            Change::Add { name, .. } => vec![json!({"kind": "screen", "name": name})],
            Change::AddStream { name, theme, .. } => {
                let screen = json!({"kind": "screen", "name": name});
                let brought = theme.then(|| json!({"kind": "theme", "name": sp_model::STREAM_THEME.1}));
                std::iter::once(screen).chain(brought).collect()
            }
            Change::Set { against, at, after, .. } => {
                let mut screens = against.clone();
                screens[*at] = (**after).clone();
                crate::control::revs::screens_changed(against, &screens)
            }
            Change::Delete { against, at, .. } => {
                let mut screens = against.clone();
                screens.remove(*at);
                crate::control::revs::screens_changed(against, &screens)
            }
        }
    }
}

fn named(screen: &Screen) -> Value {
    json!({"id": screen.id, "name": screen.name})
}

const TEST_USAGE: &str = "test bars | grid | white | wall [SCREEN] | off";

fn pattern_word(pattern: TestPattern) -> &'static str {
    match pattern {
        TestPattern::ColorBars => "bars",
        TestPattern::Grid => "grid",
        TestPattern::White => "white",
    }
}

/// `test bars|grid|white|off` (a test pattern on the audience screens, for lining up a
/// projector), `test wall [SCREEN]` (the wall test picture, on every screen or one, which `find`
/// looks up) and `identify on|off`.
pub(crate) fn read_live(
    args: &[String],
    find: impl Fn(&str) -> Result<(Uuid, String), String>,
) -> Result<Planned, String> {
    let word = args.get(1);
    if args.first().is_some_and(|first| first.eq_ignore_ascii_case("identify")) {
        return crate::control::on_off(word).map(|on| Planned(Change::Identify(on)));
    }
    let screen = args.get(2..).unwrap_or_default().join(" ");
    if word.is_some_and(|word| word.eq_ignore_ascii_case("wall")) {
        let one = if screen.is_empty() { None } else { Some(find(&screen)?) };
        return Ok(Planned(Change::Wall(one)));
    }
    if !screen.is_empty() {
        return Err(TEST_USAGE.to_owned());
    }
    Ok(Planned(Change::Test(match word.map(|word| word.to_lowercase()).as_deref() {
        Some("bars" | "colorbars" | "colourbars") => Some(TestPattern::ColorBars),
        Some("grid") => Some(TestPattern::Grid),
        Some("white") => Some(TestPattern::White),
        Some("off") => None,
        _ => return Err(TEST_USAGE.to_owned()),
    })))
}

/// What a `screen` command would do, from its words (`screen` first) and the screens as they
/// are; or what to say instead. Any words: those of a row, and those no row fits.
pub(crate) fn read(look: &Look<'_>, args: &[String]) -> Result<Planned, String> {
    let usage = "screen add audience|stage NAME [on display NAME|window|ndi NAME|decklink NAME|automatic] | screen add stream [NAME] | screen set SCREEN key=value… | screen SCREEN voxlive on|off | screen delete SCREEN --yes";
    let short = short_form(args);
    let args = short.as_deref().unwrap_or(args);
    let words = args.get(2..).unwrap_or_default();
    match args.get(1).map(|word| word.to_lowercase()).as_deref() {
        Some("add") => add(look, words),
        Some("set") => set(look, words),
        Some("delete") => {
            let yes = words.iter().any(|word| word == "--yes");
            let typed = words.iter().filter(|word| *word != "--yes").cloned().collect::<Vec<_>>().join(" ");
            let at = look.screen(&typed)?;
            // As the Screens window's −, greyed for the only audience screen: a stage screen may
            // go, even the last.
            if look.screens[at].kind == Kind::Audience && audience_screens(look.screens) <= 1 {
                return Err(always_one_audience_screen(&look.screens[at].name));
            }
            Ok(Planned(Change::Delete { against: look.screens.to_vec(), at, yes }))
        }
        _ => Err(usage.to_owned()),
    }
}

/// `screen add audience|stage NAME [on …]`, or `screen add stream [NAME]`.
fn add(look: &Look<'_>, words: &[String]) -> Result<Planned, String> {
    let usage = "screen add audience|stage NAME [on display NAME|window|ndi NAME|decklink NAME|automatic] | screen add stream [NAME]";
    let [kind, rest @ ..] = words else { return Err(usage.to_owned()) };
    let kind = match kind.to_lowercase().as_str() {
        "audience" => Kind::Audience,
        "stage" => Kind::Stage,
        // It goes over NDI and nowhere else, so it takes no `on …`.
        "stream" if !rest.iter().any(|word| word.eq_ignore_ascii_case("on")) => return add_stream(look, rest),
        _ => return Err(usage.to_owned()),
    };
    // As the Screens window's + adds one: going nowhere until it is told where, so nothing
    // changes on any display by surprise.
    let (name, output) = match rest.iter().position(|word| word.eq_ignore_ascii_case("on")) {
        Some(at) => (rest[..at].join(" "), parse_output(&rest[at + 1..], look.found, None)?),
        None => (rest.join(" "), Output::Off),
    };
    let name = name.trim().to_owned();
    if name.is_empty() {
        return Err(usage.to_owned());
    }
    if taken(look.screens, &name) {
        return Err(format!("There is a screen called {name} already."));
    }
    let mut said = output_words(&output, look.found);
    let mut waits = false;
    if let Output::Display(display) = &output
        && let Some(connected) = not_connected(look, display)
    {
        waits = true;
        said.push_str(&format!(" (not connected now; the screen waits for it; connected: {connected})"));
    }
    Ok(Planned(Change::Add { kind, name, output, said, waits }))
}

/// `screen add stream [NAME]`: a name that is free when none is given.
fn add_stream(look: &Look<'_>, words: &[String]) -> Result<Planned, String> {
    let typed = words.join(" ").trim().to_owned();
    let name = if typed.is_empty() { next_stream_name(look.screens) } else { typed };
    if taken(look.screens, &name) {
        return Err(format!("There is a screen called {name} already."));
    }
    let ndi = free_ndi_name(look.screens, &name);
    let theme = look.themes.iter().all(|(id, _)| *id != sp_model::STREAM_THEME.0);
    Ok(Planned(Change::AddStream { name, ndi, theme }))
}

fn taken(screens: &[Screen], name: &str) -> bool {
    screens.iter().any(|screen| screen.name.eq_ignore_ascii_case(name))
}

/// `screen set SCREEN key=value…`: name, output, kind, layers, voxlive, color, edges, part,
/// picture, keep, theme,
/// layout, background, alpha, key.
fn set(look: &Look<'_>, words: &[String]) -> Result<Planned, String> {
    let usage = "screen set SCREEN name=… output=display:NAME|window|ndi:NAME|decklink:NAME|automatic|off mode=FORMAT keyer=off|external|internal kind=audience|stage \
                 layers=slides,media,props,messages,announcements voxlive=on|off color=#RRGGBB edges=LEFT,TOP,RIGHT,BOTTOM part=WIDE,HIGH,LEFT,TOP|on|off picture=whole|fill keep=top|middle|bottom|left|right theme=THEME|main layout=STAGE-LAYOUT \
                 background=solid|see-through alpha=straight|premultiplied key=SCREEN|none sound=on|off rate=29.97|30|59.94|60|25|50 \
                 on=on|off";
    let at = words.iter().position(|w| w.contains('=')).filter(|at| *at > 0).ok_or(usage)?;
    let screens = look.screens;
    let (names, ids): (Vec<String>, Vec<Uuid>) = screens.iter().map(|s| (s.name.clone(), s.id)).unzip();
    let index = look.screen(&words[..at].join(" "))?;
    let mut screen = screens[index].clone();
    let mut said = Vec::new();
    // Solid or see-through, the alpha and the keyer are weighed together once all are read.
    let (mut background, mut alpha): (Option<bool>, Option<crate::screens::Alpha>) = (None, None);
    let mut keyer_given = None;
    let mut voxlive_given = false;
    let mut kept = None;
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
                    let of = &screens[fill];
                    if fill == index {
                        return Err(format!("{} can't be its own key.", names[index]));
                    }
                    if of.kind != Kind::Audience {
                        return Err(format!("{} is a stage screen, which has no key.", of.name));
                    }
                    if of.look.key_of.is_some() {
                        return Err(format!("{} is a key itself; a key is of a screen that shows the show.", of.name));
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
                    && let Some(why) = &look.ndi_elsewhere
                {
                    crate::control::note_refusal(why, Code::RefusedHere, json!({}));
                    return Err(why.clone());
                }
                said.push(match (on, screen.on == on) {
                    (true, true) => "on already".to_owned(),
                    (false, true) => "off already".to_owned(),
                    (true, false) => format!("switched on, {}", output_words(&screen.output, look.found)),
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
                said.push(set_output(&mut screen, &words, look.found)?);
                // A display not connected now is kept (the screen waits for it), and said.
                if screen.on
                    && let Output::Display(name) = &screen.output
                    && let Some(connected) = not_connected(look, name)
                {
                    said.push(format!(
                        "but no display called {name} is connected now, so the screen waits for it (connected: {connected})"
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
                let mode = decklink_mode(out, value, look.found)?;
                out.mode = mode.name.clone();
                said.push(format!("in {}", out.mode));
            }
            "keyer" => {
                let Output::DeckLink(out) = &mut screen.output else {
                    return Err("keyer is for a screen on a DeckLink output (output=decklink:NAME).".to_owned());
                };
                let keyer =
                    Keyer::parse(value).ok_or_else(|| format!("keyer is off, external or internal, not {value}."))?;
                if keyer != Keyer::Off {
                    let device = look
                        .found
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
                if screen.kind == Kind::Stage && screens[index].kind == Kind::Audience && audience_screens(screens) <= 1
                {
                    return Err(always_one_audience_screen(&names[index]));
                }
                said.push(format!("a{} {value} screen", if value.eq_ignore_ascii_case("audience") { "n" } else { "" }));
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
            // The part of its display it uses, in the display's pixels; its numbers are kept
            // while it is off.
            "part" => {
                let asked = match (value.to_lowercase().as_str(), screen.part) {
                    ("off" | "whole", part) => part.map(|part| crate::screens::Part { used: false, ..part }),
                    ("on", Some(part)) => Some(crate::screens::Part { used: true, ..part }),
                    ("on", None) => {
                        return Err(format!(
                            "{} was never given a part of its display: say part=WIDE,HIGH,LEFT,TOP.",
                            screen.name
                        ));
                    }
                    (numbers, _) => Some(crate::screens::Part::parse(numbers)?),
                };
                screen.part = asked;
                said.push(match screen.used_part() {
                    Some(part) => format!(
                        "uses only {} x {} of its display, {} from the left and {} from the top",
                        part.wide, part.high, part.left, part.top
                    ),
                    None => "uses the whole of its display".to_owned(),
                });
            }
            // For a screen of another shape than the slides: the whole slide, or the screen
            // filled, and which part of the slide is then kept.
            "picture" => {
                screen.picture = match value.to_lowercase().as_str() {
                    "whole" => Placing::Whole,
                    "fill" => Placing::Fill(match screen.picture {
                        Placing::Fill(keep) => keep,
                        Placing::Whole => Keep::default(),
                    }),
                    _ => return Err(format!("picture is whole or fill, not {value}.")),
                };
                said.push(match screen.picture {
                    Placing::Whole => "shows the whole slide".to_owned(),
                    Placing::Fill(_) => "the slide fills it".to_owned(),
                });
            }
            "keep" => {
                kept = Some(crate::screens::parse_keep(value).ok_or_else(|| {
                    format!("keep is top, middle or bottom (left, middle or right for a tall screen), not {value}.")
                })?);
                said.push(format!("keeping the {}", value.trim().to_lowercase()));
            }
            "theme" => {
                screen.theme = if value.eq_ignore_ascii_case("main") || value.eq_ignore_ascii_case("none") {
                    None
                } else {
                    let (ids, names): (Vec<Uuid>, Vec<String>) = look.themes.iter().cloned().unzip();
                    Some(look.themes[find_by_id("theme", &names, &ids, value)?].0)
                };
                said.push(format!("theme {value}"));
            }
            "layout" => {
                let (ids, names): (Vec<Uuid>, Vec<String>) = look.layouts.iter().cloned().unzip();
                let which = find_by_id("stage layout", &names, &ids, value)
                    .map_err(|problem| format!("{problem} The stage layouts: {}.", names.join(", ")))?;
                screen.stage_layout = Some(look.layouts[which].0);
                said.push(format!("stage layout {}", names[which]));
            }
            other => return Err(format!("{other} isn't a screen setting. {usage}")),
        }
    }
    if let Some(keep) = kept {
        if screen.picture.is_whole() {
            return Err(format!(
                "{} shows the whole slide, so nothing is cut off: say picture=fill with keep=.",
                screen.name
            ));
        }
        screen.picture = Placing::Fill(keep);
    }
    // A part its display has no room for is moved or made smaller: said, with where it is then.
    // (Not on an output given in the same words, whose size isn't known yet.)
    if screen.part != screens[index].part
        && screen.output == screens[index].output
        && let Some(part) = screen.used_part()
        && let Some(size) = look.sizes.get(index).copied().flatten()
        && !part.fits(size)
    {
        let [left, top, wide, high] = part.on(size);
        said.push(format!(
            "but that doesn't fit on its display ({} x {}), so it is {wide} x {high}, {left} from the left and {top} from the top",
            size.0, size.1
        ));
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
    let keys = words[at..].iter().filter_map(|word| word.split_once('=')).map(|(key, _)| key.to_lowercase()).collect();
    Ok(Planned(Change::Set {
        against: screens.to_vec(),
        at: index,
        after: Box::new(screen),
        said,
        keys,
        switched_off: switched == Some(false),
    }))
}

fn plan(app: &crate::App, parsed: &Parsed) -> Result<Plan, Refusal> {
    let word = parsed.spec.words.first().copied().unwrap_or_default();
    let planned = match word {
        "test" | "identify" => read_live(&parsed.words, |name| screen_named(app, name)),
        _ => Look::of(app).and_then(|look| read(&look, &parsed.words)),
    };
    let planned = planned.map_err(|text| Refusal::of(text, word))?;
    Ok(Plan { id: parsed.spec.id, step: Step::Screen(planned) })
}

/// A screen by its name or number, as every screen command finds one.
pub(crate) fn screen_named(app: &crate::App, name: &str) -> Result<(Uuid, String), String> {
    let look = Look::of(app)?;
    let at = look.screen(name)?;
    Ok((look.screens[at].id, look.screens[at].name.clone()))
}

fn apply(app: &mut crate::App, plan: Plan, _by: &crate::By) -> Outcome {
    match plan.step {
        Step::Screen(planned) => carry_out(app, planned),
        _ => Err(Refusal(Reply::failed(format!("{} isn't a screen row.", plan.id)))),
    }
}

/// Carries out what [`read`] or [`read_live`] found, and its reply.
pub(crate) fn carry_out(app: &mut crate::App, planned: Planned) -> Outcome {
    match planned.0 {
        Change::Test(pattern) => {
            app.with_state(|state| {
                state.test_pattern = pattern;
                state.wall_test = None;
            });
            app.sync_overlay();
            Ok(Reply::done(match pattern {
                Some(TestPattern::ColorBars) => "Colour bars on the audience screens.",
                Some(TestPattern::Grid) => "A grid on the audience screens.",
                Some(TestPattern::White) => "White on the audience screens.",
                None => "The test pattern is off.",
            }))
        }
        Change::Wall(one) => {
            use crate::wall_test::WallTest;
            app.with_state(|state| {
                state.test_pattern = None;
                state.wall_test = Some(one.as_ref().map_or(WallTest::All, |(id, _)| WallTest::One(*id)));
            });
            app.sync_overlay();
            Ok(Reply::done(match one {
                None => "The wall test picture is on every screen.".to_owned(),
                Some((_, name)) => format!("The wall test picture is on the screen {name}."),
            }))
        }
        Change::Identify(on) => {
            app.with_state(|state| state.identify = on);
            Ok(Reply::done(if on { "Identifying the screens." } else { "Stopped identifying the screens." }))
        }
        planned => {
            let stream = matches!(planned, Change::AddStream { .. });
            let running = app.running.as_mut();
            let running = running.ok_or_else(|| Refusal::of("The app isn't ready.".to_owned(), "screen"))?;
            let done = change(&mut running.home_state, planned)?;
            if stream {
                bring_stream_theme(app);
            }
            Ok(done)
        }
    }
}

impl crate::App {
    /// Add a Screen for the Stream in the window has asked for one: added by the same step as
    /// `screen add stream`, and the window is told which it is. Refused, that window closes.
    pub(crate) fn handle_stream_request(&mut self) {
        let Some(state) = self.running.as_mut().map(|running| &mut running.home_state) else { return };
        if !std::mem::take(&mut state.stream_request) {
            return;
        }
        let before = state.screens.len();
        let words = ["screen", "add", "stream"].map(str::to_owned);
        if let Err(why) = self.ctl_screen(&words) {
            crate::applog::problem("screens", &why);
        }
        let Some(running) = self.running.as_mut() else { return };
        let state = &mut running.home_state;
        let added = state.screens.get(before).map(|screen| screen.id);
        if let (Some(id), Some(adding)) = (added, state.stream_adding.as_mut()) {
            adding.screen = Some(id);
        } else {
            state.stream_adding = None;
        }
        running.home_window.request_redraw();
    }
}

/// The theme a screen for the stream is drawn with, put last among the themes where it isn't
/// there yet: the main theme and every other stay as they are, and one the church has changed is
/// used as it is.
fn bring_stream_theme(app: &mut crate::App) {
    if app.themes.iter().any(|theme| theme.id == sp_model::STREAM_THEME.0) {
        return;
    }
    app.themes.push(sp_model::Theme::builtin_stream());
    app.write_theme(app.themes.len() - 1, false);
    app.themes_changed();
}

/// Changes the list of screens as planned; the outputs follow it.
fn change(state: &mut HomeState, change: Change) -> Outcome {
    let moved = |name: &str| Refusal::moved("screens", name);
    match change {
        Change::Test(_) | Change::Wall(_) | Change::Identify(_) => {
            Err(Refusal(Reply::failed("The app shows that itself.")))
        }
        Change::Add { kind, name, output, said, .. } => {
            if taken(&state.screens, &name) {
                return Err(moved(&name));
            }
            let stage = kind == Kind::Stage;
            let off = output == Output::Off;
            let screen = if stage { Screen::stage(name.clone(), output) } else { Screen::new(name.clone(), output) };
            state.screens.push(screen);
            state.screens_changed = true;
            let kind = if stage { "stage" } else { "audience" };
            Ok(Reply::done(if off {
                format!(
                    "Added the {kind} screen {name}. It goes nowhere yet: say where with screen set \"{name}\" output=display:NAME|window|ndi:NAME|decklink:NAME|automatic."
                )
            } else {
                format!("Added the {kind} screen {name}, on {said}.")
            }))
        }
        // Last in the list: the first audience screen going out is the room's (`room_look`).
        Change::AddStream { name, ndi, .. } => {
            if taken(&state.screens, &name) || free_ndi_name(&state.screens, &name) != ndi {
                return Err(moved(&name));
            }
            let mut said = format!(
                "Added the screen {name} for the stream, on NDI as {ndi}: the words low on a see-through picture, to lay over the camera in your streaming program."
            );
            if !state.ndi_available {
                said.push_str(&format!(" {}", sp_ndi::NOT_INSTALLED));
            }
            state.screens.push(Screen::stream(name, ndi));
            state.screens_changed = true;
            Ok(Reply::done(said))
        }
        Change::Set { against, at, after, said, switched_off, .. } => {
            if state.screens != against {
                return Err(moved(&against[at].name));
            }
            let was = std::mem::replace(&mut state.screens[at], *after);
            // Switched off, a name being typed for an NDI output in the Screens window is let
            // go, as the card's switch lets it go.
            if switched_off {
                state.ndi_draft = None;
            }
            state.screens_changed = true;
            Ok(Reply::done(format!("The screen {}: {}.", was.name, said.join(", "))))
        }
        Change::Delete { against, at, yes } => {
            let name = &against[at].name;
            if state.screens != against {
                return Err(moved(name));
            }
            if !yes {
                let text = format!("This deletes the screen {name}. Add --yes to do it.");
                return Err(Refusal::of(text, "screen"));
            }
            state.screens.remove(at);
            state.screen_selected = state.screen_selected.min(state.screens.len() - 1);
            state.screens_changed = true;
            Ok(Reply::done(format!("Deleted the screen {name}.")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::perform::tests_of::{area_on_plan, resolved};

    /// A look at `state`'s screens, with no display connected; `ndi_elsewhere` when the command
    /// came from a page.
    fn look<'a>(state: &'a HomeState, ndi_elsewhere: Option<&str>) -> Look<'a> {
        Look {
            screens: &state.screens,
            sizes: &state.screen_sizes,
            themes: vec![(sp_model::STREAM_THEME.0, "Ours".to_owned())],
            layouts: Vec::new(),
            connected: Box::new(Vec::new),
            found: &state.decklink,
            ndi_elsewhere: ndi_elsewhere.map(str::to_owned),
        }
    }

    /// The audience screens Main (a window) and Stream (NDI, switched off), and the stage screen
    /// Band (going nowhere).
    fn a_state() -> HomeState {
        let mut stream = Screen::new("Stream".to_owned(), Output::Ndi("Stream".to_owned()));
        stream.on = false;
        HomeState {
            screens: vec![
                Screen::new("Main".to_owned(), Output::Window),
                stream,
                Screen::stage("Band".to_owned(), Output::Off),
            ],
            ..HomeState::default()
        }
    }

    const ROWS: &[(&str, &[&str], &str)] = &[
        ("screen.add", &["screen", "add", "stage", "Choir"], "Add the stage screen Choir. It goes nowhere until"),
        (
            "screen.add",
            &["screen", "add", "audience", "Foyer", "on", "window"],
            "Add the audience screen Foyer. It is assigned to the output named.",
        ),
        ("screen.add-ndi", &["screen", "add", "audience", "Web", "on", "ndi", "Web"], "Add the audience screen Web."),
        (
            "screen.add-stream",
            &["screen", "add", "stream", "Web"],
            "Add the screen Web for the stream, sent over NDI. The other screens stay as they are.",
        ),
        (
            "screen.set",
            &["screen", "set", "Main", "name=Hall", "color=#000000"],
            "Change the screen Main: name, color.",
        ),
        ("screen.set-ndi", &["screen", "set", "Main", "output=ndi:Hall"], "Change the screen Main: output."),
        ("screen.voxlive", &["screen", "Main", "voxlive", "off"], "Change the screen Main: voxlive."),
        ("screen.delete", &["screen", "delete", "Band", "--yes"], "Delete the screen Band."),
    ];

    /// Each row's plan says what it would do, names the screen it changes as the real call does,
    /// and changes nothing; carried out, the screens are as it said.
    #[test]
    fn a_screen_row_is_planned_and_then_carried_out() {
        let mut tried = std::collections::BTreeSet::new();
        for (id, words, says) in ROWS {
            let mut state = a_state();
            let before = state.screens.clone();
            let parsed = resolved(words);
            assert_eq!(parsed.spec.id, *id, "{words:?}");
            let planned =
                read(&look(&state, None), &parsed.words).unwrap_or_else(|refused| panic!("{words:?}: {refused}"));
            assert!(planned.words().starts_with(says), "{words:?}: {}", planned.words());
            assert!(planned.data()["does"].is_string(), "{words:?}: {}", planned.data());
            assert!(state.screens == before && !state.screens_changed, "{words:?}: a plan changes nothing");
            let names = planned.changed();
            let done = change(&mut state, planned.0).unwrap_or_else(|refused| panic!("{}", refused.0.text));
            assert!(state.screens != before && state.screens_changed, "{words:?}: {}", done.text);
            let mut named = crate::control::revs::screens_changed(&before, &state.screens);
            if id.starts_with("screen.add") {
                for thing in named.iter_mut().filter_map(Value::as_object_mut) {
                    assert!(thing.remove("id").is_some() && thing.remove("rev").is_some(), "{words:?}");
                }
            }
            assert_eq!(names, named, "{words:?}");
            tried.insert(*id);
        }
        assert_eq!(tried, area_on_plan("screen."), "each screen row on plan and apply is tried here");
    }

    /// A plan made from the screens as they were is refused once any changed.
    #[test]
    fn a_stale_screen_plan_is_refused() {
        for (_, words, _) in ROWS {
            let mut state = a_state();
            let planned =
                read(&look(&state, None), &resolved(words).words).unwrap_or_else(|refused| panic!("{refused}"));
            for name in ["Choir", "Foyer", "Web"] {
                state.screens.push(Screen::new(name.to_owned(), Output::Window));
            }
            let now = state.screens.clone();
            let Err(Refusal(reply)) = change(&mut state, planned.0) else { panic!("{words:?}: done") };
            assert_eq!(reply.code.as_deref(), Some("changed"), "{words:?}: {}", reply.text);
            assert!(state.screens == now, "{words:?}: nothing done");
        }
    }

    /// `screen add stream`: last in the list with a free name and NDI name, its theme named as
    /// brought only where it isn't there yet, and nothing about the other screens changed: the
    /// room is the screen it was, and each lamp says what it said.
    #[test]
    fn a_screen_for_the_stream_goes_last_and_changes_no_other() {
        let lamps = |screens: &[Screen]| -> Vec<Value> {
            let placed = crate::screens::place_all(screens, &[], &[]);
            let shown = screens.iter().zip(&placed);
            shown
                .map(|(screen, placed)| crate::screens::health(screen, screen.on, placed, &[], false, None).json())
                .collect()
        };
        let words = |words: &[&str]| resolved(words).words;
        let mut state = a_state();
        let before = state.screens.clone();
        // Stream is a screen's name already.
        let typed: [(&[&str], &str); 2] =
            [(&["screen", "add", "stream"], "Stream 2"), (&["Screen", "ADD", "Stream"], "Stream 3")];
        for (typed, name) in typed {
            let planned = crate::i18n::with_language(crate::i18n::Language::English, || {
                read(&look(&state, None), &words(typed)).expect("planned")
            });
            assert_eq!(planned.data()["screen"]["name"], name);
            assert_eq!(planned.data()["output"], format!("NDI as SoftPresenter {name}"));
            assert_eq!(planned.changed(), [json!({"kind": "screen", "name": name})], "its theme is here already");
            assert!(change(&mut state, planned.0).is_ok());
            assert_eq!(state.screens.last().map(|screen| screen.name.as_str()), Some(name));
        }
        assert_eq!(state.screens[..3], before[..]);
        assert_eq!(lamps(&state.screens)[..3], lamps(&before)[..]);
        assert_eq!(crate::screens::room_look(&state.screens), crate::screens::room_look(&before));
        // Without its theme among the themes, that is brought with it.
        let planned =
            read(&Look { themes: Vec::new(), ..look(&state, None) }, &words(&["screen", "add", "stream", "Web"]));
        let changed = planned.expect("planned").changed();
        assert_eq!(changed[1], json!({"kind": "theme", "name": sp_model::STREAM_THEME.1}));
        // A name in use, and somewhere else to go, are refused; and without NDI the reply says so.
        for refused in [&["screen", "add", "stream", "main"][..], &["screen", "add", "stream", "Web", "on", "window"]] {
            assert!(read(&look(&state, None), &words(refused)).is_err(), "{refused:?}");
        }
        state.ndi_available = false;
        let planned = read(&look(&state, None), &words(&["screen", "add", "stream", "Web"])).expect("planned");
        let Ok(reply) = change(&mut state, planned.0) else { panic!("refused") };
        assert!(reply.text.contains("NDI isn't installed"), "{}", reply.text);
    }

    /// A plan is refused as the command is: a delete without `--yes` only when it is carried
    /// out, the only audience screen, and an NDI screen switched on from a page.
    #[test]
    fn a_screen_plan_is_refused_as_its_command_is() {
        let mut state = a_state();
        let words = |words: &[&str]| resolved(words).words;
        let planned = read(&look(&state, None), &words(&["screen", "delete", "Stream"])).expect("planned");
        assert_eq!(planned.data()["yes"], false, "a dry run shows that the real call would refuse");
        let Err(Refusal(reply)) = change(&mut state, planned.0) else { panic!("deleted") };
        assert!(reply.text.contains("Add --yes") && state.screens.len() == 3, "{}", reply.text);
        let on = words(&["screen", "set", "Stream", "on=on"]);
        assert!(read(&look(&state, None), &on).is_ok());
        assert_eq!(read(&look(&state, Some("At the computer.")), &on).map(|_| ()), Err("At the computer.".to_owned()));
        state.screens.remove(1);
        assert!(read(&look(&state, None), &words(&["screen", "delete", "Main", "--yes"])).is_err());
    }

    /// A screen added on a display that isn't connected waits for it, and its plan says so.
    #[test]
    fn a_screen_added_on_a_display_not_connected_is_planned_to_wait() {
        let state = a_state();
        let add = |on: &[&str]| {
            let words = [&["screen", "add", "audience", "Foyer", "on"], on].concat();
            read(&look(&state, None), &resolved(&words).words).expect("planned")
        };
        assert_eq!(
            add(&["display", "Nowhere"]).words(),
            "Add the audience screen Foyer. The display named isn't connected now, so the screen waits for it."
        );
        assert_eq!(add(&["window"]).words(), "Add the audience screen Foyer. It is assigned to the output named.");
    }

    /// How a screen shows the slide: whole or filled, and the part kept, whichever order they
    /// are given in; a part to keep of a slide shown whole is refused, and says what to add.
    #[test]
    fn a_screens_picture_is_set_by_its_words() {
        let state = a_state();
        let set = |words: &[&str]| {
            let words = [&["screen", "set", "Main"], words].concat();
            read(&look(&state, None), &resolved(&words).words).map(|planned| match planned.0 {
                Change::Set { after, .. } => after.picture,
                other => panic!("{other:?}"),
            })
        };
        assert_eq!(set(&["picture=fill"]), Ok(Placing::Fill(Keep::Middle)));
        assert_eq!(set(&["picture=fill", "keep=top"]), Ok(Placing::Fill(Keep::Start)));
        assert_eq!(set(&["keep=right", "picture=fill"]), Ok(Placing::Fill(Keep::End)));
        assert_eq!(set(&["picture=whole"]), Ok(Placing::Whole));
        assert_eq!(set(&["part=1920,384,0,348"]), Ok(Placing::Whole));
        assert!(set(&["part=1920,384"]).unwrap_err().contains("wide,high,left,top"));
        assert!(set(&["part=on"]).unwrap_err().contains("part=WIDE,HIGH,LEFT,TOP"));
        assert_eq!(set(&["part=off"]), Ok(Placing::Whole));
        // One its display has no room for is taken, and the reply says where it is then.
        let mut state = a_state();
        state.screen_sizes = vec![Some((1920, 1080))];
        let said = |part: &str| {
            let words = ["screen", "set", "Main", part];
            match read(&look(&state, None), &resolved(&words).words).expect("planned").0 {
                Change::Set { said, .. } => said.join(", "),
                other => panic!("{other:?}"),
            }
        };
        assert!(!said("part=1920,384,0,348").contains("fit"));
        assert!(
            said("part=2432,640,0,800")
                .ends_with("(1920 x 1080), so it is 1920 x 640, 0 from the left and 440 from the top")
        );
        assert!(set(&["keep=top"]).unwrap_err().contains("picture=fill"));
        assert!(set(&["picture=wide"]).unwrap_err().contains("whole or fill"));
        assert!(set(&["picture=fill", "keep=up"]).unwrap_err().contains("top, middle or bottom"));
    }

    /// `test` and `identify` are read from their words alone: nothing else is looked at.
    #[test]
    fn the_test_pattern_and_identify_are_planned_from_their_words() {
        for (id, words, says) in [
            ("test", ["test", "bars"], "Show colour bars on the audience screens."),
            ("test", ["test", "off"], "Take the test pattern off the audience screens."),
            ("identify", ["identify", "on"], "Show each screen's name on it."),
            ("identify", ["identify", "off"], "Stop showing each screen's name on it."),
        ] {
            let parsed = resolved(&words);
            assert_eq!(parsed.spec.id, id);
            let planned = read_live(&parsed.words, |_| panic!("no screen is named")).expect("planned");
            assert_eq!(planned.words(), says);
            assert!(planned.changed().is_empty());
        }
    }

    /// `test wall` is every screen's, `test wall SCREEN` the one named; a screen that isn't there
    /// is refused, and so is one after any other pattern.
    #[test]
    fn the_wall_test_picture_is_planned_for_every_screen_or_one() {
        let wall = Uuid::from_u128(7);
        let find = |name: &str| {
            if name == "Main Wall" { Ok((wall, name.to_owned())) } else { Err(format!("no screen {name}")) }
        };
        let read = |words: &[&str]| read_live(&resolved(words).words, find).map(|planned| planned.words());
        assert_eq!(read(&["test", "wall"]).as_deref(), Ok("Show the wall test picture on every screen."));
        assert_eq!(
            read(&["test", "wall", "Main", "Wall"]).as_deref(),
            Ok("Show the wall test picture on the screen Main Wall.")
        );
        assert_eq!(read(&["test", "wall", "Lobby"]).unwrap_err(), "no screen Lobby");
        let after = ["test", "grid", "Main"].map(str::to_owned);
        assert_eq!(read_live(&after, find).unwrap_err(), TEST_USAGE);
    }
}
