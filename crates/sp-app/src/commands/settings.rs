//! The settings rows on plan and apply (`commands::perform`), a file for each group: the choices
//! kept between runs, `settings set key=value…` ([`choices`]); the keys that run the show,
//! `keys set|add|remove|reset|layout|click` ([`keys`]); the studio's sound desk and video
//! switcher, `mixer …` and `atem …` ([`studio`]); and the connected services' own small commands
//! ([`services`]).
//!
//! Each group reads its words in one place, which finds the change, or refuses it as the command
//! always did, and changes nothing; and makes a change found in one other. The two halves here
//! are those, and so are the handlers', which still take the words no row on plan fits (`keys
//! layout other`, `settings set … start_at_login=on`): there is one way of making each change.
//!
//! What a plan says of a setting is what the command that reads it (`settings`, `keys`, `mixer`) says to
//! whoever may change it. Nothing here opens a connection, reads a file or asks the system.

use serde_json::Value;

use super::perform::{Outcome, Plan, Refusal, Run, Step};
use super::resolve::Parsed;

pub(crate) mod choices;
pub(crate) mod keys;
pub(crate) mod services;
pub(crate) mod studio;

/// The settings rows' two halves.
pub const RUN: Run = Run { plan, apply };

/// A settings row's plan, by group.
#[derive(Clone, Debug)]
pub enum Planned {
    Choices(choices::Planned),
    Keys(keys::Planned),
    Mixer(studio::Desk),
    Atem(studio::Switcher),
    Service(services::Planned),
}

impl Planned {
    /// What it would do, for a person.
    pub fn words(&self) -> String {
        match self {
            Planned::Choices(planned) => planned.words(),
            Planned::Keys(planned) => planned.words(),
            Planned::Mixer(planned) => planned.words(),
            Planned::Atem(planned) => planned.words(),
            Planned::Service(planned) => planned.words(),
        }
    }

    /// The same for a program: what is set, and what it was.
    pub fn data(&self) -> Value {
        match self {
            Planned::Choices(planned) => planned.data(),
            Planned::Keys(planned) => planned.data(),
            Planned::Mixer(planned) => planned.data(),
            Planned::Atem(planned) => planned.data(),
            Planned::Service(planned) => planned.data(),
        }
    }

    /// What it would change of what `data.changed` names: the main theme, whose end of song look
    /// is set. No other setting is a song, playlist, theme, screen or layout.
    pub(crate) fn changed(&self) -> Vec<Value> {
        match self {
            Planned::Choices(planned) => planned.changed(),
            Planned::Keys(_) | Planned::Mixer(_) | Planned::Atem(_) | Planned::Service(_) => Vec::new(),
        }
    }
}

/// The command a row belongs to, as its refusals name it.
fn command_of(id: &str) -> &'static str {
    match id.split('.').next() {
        Some("keys") => "keys",
        Some("mixer") => "mixer",
        Some("atem") => "atem",
        Some("notices") => "notices",
        Some("mirror") => "mirror",
        Some("voxlive") => "voxlive",
        Some("canva") => "canva",
        Some("timelychurch") => "timelychurch",
        Some("reports") => "reports",
        _ => "settings",
    }
}

fn plan(app: &crate::App, parsed: &Parsed) -> Result<Plan, Refusal> {
    let state = app.running.as_ref().map(|running| &running.home_state);
    let not_ready = || "The app isn't ready.".to_owned();
    let command = command_of(parsed.spec.id);
    let planned = match command {
        "keys" => state.ok_or_else(not_ready).and_then(|state| keys::plan_on(state, &parsed.words)).map(Planned::Keys),
        "mixer" => return desk(&app.gear.mixer, parsed, app.mcp_call),
        "atem" => studio::plan_switcher(&app.gear.atem, &parsed.words).map(Planned::Atem),
        "settings" => choices::plan_on(app, parsed.rest()).map(Planned::Choices),
        _ => services::plan_on(app, &parsed.words).map(Planned::Service),
    };
    planned
        .map(|planned| Plan { id: parsed.spec.id, step: Step::Settings(planned) })
        .map_err(|text| Refusal::of(text, command))
}

/// The sound desk's plan. An assistant's is refused where it would move the microphone a camera's
/// rule opens: the never-list's refusal (`mcp::grant`), known only with the rule in hand.
pub(crate) fn desk(mixer: &crate::mixer::Connection, parsed: &Parsed, assistant: bool) -> Result<Plan, Refusal> {
    let planned =
        studio::plan_desk(mixer, &parsed.words).map_err(|text| Refusal::of(text, command_of(parsed.spec.id)))?;
    if assistant && planned.moves_a_rules_microphone(mixer) {
        let refused = crate::mcp::OPENS_A_MIC.to_owned();
        return Err(Refusal(crate::control::Reply::refused(super::codes::Code::RefusedAssistant, refused)));
    }
    Ok(Plan { id: parsed.spec.id, step: Step::Settings(Planned::Mixer(planned)) })
}

fn apply(app: &mut crate::App, plan: Plan, _by: &crate::By) -> Outcome {
    let command = command_of(plan.id);
    let Step::Settings(planned) = plan.step else {
        return Err(Refusal::of(format!("{} isn't a settings command.", plan.id), command));
    };
    match planned {
        Planned::Choices(planned) => choices::apply_on(app, planned),
        Planned::Keys(planned) => {
            let Some(running) = app.running.as_mut() else {
                return Err(Refusal::of("The app isn't ready.".to_owned(), command));
            };
            keys::apply_on(&mut running.home_state, planned)
        }
        Planned::Mixer(planned) => {
            let reply = studio::apply_desk(&mut app.gear.mixer, planned)?;
            app.saves_due.extend(app.gear.mixer.saver().map(crate::gear::here::Saver::saving));
            Ok(reply)
        }
        Planned::Atem(planned) => studio::apply_switcher(&mut app.gear.atem, planned),
        Planned::Service(planned) => {
            let reply = services::apply_on(app, planned, command)?;
            if command == "mirror" {
                app.saves_due.extend(app.mirror.saver().map(crate::gear::here::Saver::saving));
            }
            Ok(reply)
        }
    }
}
