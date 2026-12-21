//! The Updates row's keys on plan and apply (`commands::perform`): `update agree [on|off]`,
//! `update cancel` and `update daily on|off`. What each would do is worked out from the state the
//! updater is in now (`updates/cli.rs`): a plan starts, checks and stops nothing. The updater goes on
//! by itself, so carrying it out works it out again, and does what the key does then.
//!
//! `update check` and `update install` have no plan: what a check finds, and whether the version
//! ready goes in, are known only once they are tried.

use serde_json::{Value, json};

use super::perform::{Outcome, Plan, Refusal, Run, Step};
use super::resolve::Parsed;
use crate::control::Reply;
use crate::i18n::t;

/// The keys' two halves.
pub const RUN: Run = Run { plan, apply };

/// What one of the keys would do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Planned {
    /// Update When I Quit (`yes`), or Don't Update; `said_already` when that was the last answer.
    Agree { yes: bool, said_already: bool },
    /// The download under way stopped; `asked_already` when it is stopping.
    Cancel { asked_already: bool },
    /// The daily check, on or off.
    Daily(bool),
    /// A testing aid shows the row in this state: nothing is done.
    Staged,
}

impl Planned {
    /// What it would do, for a person.
    pub fn words(&self) -> String {
        match self {
            Planned::Agree { said_already: true, .. } | Planned::Cancel { asked_already: true } => {
                t("control.plan.update.already", "That was asked already: nothing changes.")
            }
            Planned::Agree { yes: true, .. } => {
                t("control.plan.update.agree", "Put the new version in when SoftPresenter quits.")
            }
            Planned::Agree { yes: false, .. } => {
                t("control.plan.update.disagree", "Leave the new version out when SoftPresenter quits.")
            }
            Planned::Cancel { .. } => {
                t("control.plan.update.cancel", "Stop the download under way, and delete what came down.")
            }
            Planned::Daily(true) => t("control.plan.update.daily", "Check for a newer version once a day."),
            Planned::Daily(false) => t("control.plan.update.daily_off", "Check for a newer version only when asked."),
            Planned::Staged => crate::updates::SHOWN_ONLY,
        }
        .to_owned()
    }

    /// The same for a program.
    pub fn data(&self) -> Value {
        match self {
            Planned::Agree { yes, said_already } => json!({"at_quit": yes, "already": said_already}),
            Planned::Cancel { asked_already } => json!({"already": asked_already}),
            Planned::Daily(on) => json!({"daily": on}),
            Planned::Staged => json!({}),
        }
    }
}

fn plan(app: &crate::App, parsed: &Parsed) -> Result<Plan, Refusal> {
    app.update_key_plan(parsed.words.get(1..).unwrap_or_default())
        .map(|planned| Plan { id: parsed.spec.id, step: Step::Updates(planned) })
        .map_err(|text| Refusal::of(text, "update"))
}

fn apply(app: &mut crate::App, plan: Plan, _by: &crate::By) -> Outcome {
    let Step::Updates(planned) = plan.step else {
        return Err(Refusal(Reply::failed(format!("{} isn't one of the updater's rows.", plan.id))));
    };
    // The updater goes on by itself (a download ends, a check finds a version), so what the key
    // does is worked out again: it is what pressing it now does, or its refusal now.
    let words: &[&str] = match &planned {
        Planned::Agree { yes: true, .. } => &["agree"],
        Planned::Agree { yes: false, .. } => &["agree", "off"],
        Planned::Cancel { .. } => &["cancel"],
        Planned::Daily(_) | Planned::Staged => &[],
    };
    let planned = if words.is_empty() {
        planned
    } else {
        let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
        app.update_key_plan(&words).map_err(|text| Refusal::of(text, "update"))?
    };
    app.update_key(planned).map_err(|text| Refusal::of(text, "update"))
}
