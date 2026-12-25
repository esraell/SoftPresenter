//! The messages on plan and apply (`commands::perform`): `message show` (a message, or words
//! shown once with `--text`), `hide`, `new` and `delete`.
//!
//! Each plan reads its words as the command always did, with the same refusals, and changes
//! nothing. Carrying it out finds the message again by its id, and is refused (`changed`) when
//! it isn't as the plan found it, or when another message is up than the one the plan saw.
//! `message set` isn't on plan yet; `perform`'s table says why.
//!
//! Words no row fits (`message`, `message foo`) come through the same two halves
//! (`App::ctl_message`), so there is one way of reading them.

use serde_json::{Value, json};
use sp_model::{ShowAction, Uuid};

use super::ids::find as find_by_id;
use super::perform::{Outcome, Plan, Refusal, Run, Step};
use super::resolve::Parsed;
use crate::control::Reply;
use crate::home::HomeState;
use crate::i18n::{t, tf};
use crate::make_cli::wants_yes;
use crate::messages::{Message, quick_message_name, typed_message};

/// The message rows' two halves.
pub const RUN: Run = Run { plan, apply };

/// A message row's plan: what it does.
#[derive(Clone, Debug)]
pub struct Planned(Change);

#[derive(Clone, Debug)]
enum Change {
    Show(Named),
    /// Words shown once, kept as the message for them (`kept`; made when there is none).
    ShowText {
        text: String,
        kept: Option<Named>,
    },
    /// The message `named` taken off, or whichever is up when none is. `up`: the one up as it
    /// was planned, for what the plan says alone: a message leaves by itself, so what is up is
    /// looked at again as the plan is carried out, and never refuses it.
    Hide {
        named: Option<Named>,
        up: Option<Named>,
    },
    New {
        name: String,
        text: String,
    },
    Delete(Box<Message>),
}

/// A message as a plan names it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Named {
    id: Uuid,
    name: String,
}

impl Named {
    fn of(message: &Message) -> Named {
        Named { id: message.id, name: message.name.clone() }
    }

    fn json(&self) -> Value {
        json!({"id": self.id, "name": self.name})
    }
}

/// The message a hide takes off, of the one named (if one was) and the one up.
fn taken_off<'a>(named: Option<&Named>, up: Option<&'a Named>) -> Option<&'a Named> {
    up.filter(|up| named.is_none_or(|named| named.id == up.id))
}

impl Planned {
    pub fn words(&self) -> String {
        match &self.0 {
            Change::Show(message) => {
                tf("control.plan.message.show", "Show the message {message}.", &[("message", &message.name)])
            }
            Change::ShowText { text, kept } => tf(
                "control.plan.message.show_text",
                "Show \u{201c}{words}\u{201d}, kept as the message {message}.",
                &[
                    ("words", &one_line(text)),
                    ("message", kept.as_ref().map_or_else(|| quick_message_name(), |kept| &kept.name)),
                ],
            ),
            Change::Hide { named, up } => match (taken_off(named.as_ref(), up.as_ref()), named) {
                (Some(message), _) => tf(
                    "control.plan.message.hide",
                    "Take the message {message} off the screens.",
                    &[("message", &message.name)],
                ),
                (None, None) => {
                    t("control.plan.message.hide_none", "No message is on the screens; change nothing.").to_owned()
                }
                (None, Some(message)) => tf(
                    "control.plan.message.hide_not_up",
                    "The message {message} isn't on the screens; change nothing.",
                    &[("message", &message.name)],
                ),
            },
            Change::New { name, text } if text.trim().is_empty() => tf(
                "control.plan.message.new_empty",
                "Make the message {message}, with no words yet.",
                &[("message", name)],
            ),
            Change::New { name, text } => tf(
                "control.plan.message.new",
                "Make the message {message}: \u{201c}{words}\u{201d}.",
                &[("message", name), ("words", &one_line(text))],
            ),
            Change::Delete(message) => {
                tf("control.plan.message.delete", "Delete the message {message}.", &[("message", &message.name)])
            }
        }
    }

    /// What the question Live lock asks says of it (`mcp::outlook`), each name and the words that
    /// would go up quoted; `None` for a change with no sentence of its own there.
    pub(crate) fn asked(&self, app: &crate::App, quoted: impl Fn(&str) -> String) -> Option<String> {
        let show = |name: &str, words: String| {
            tf(
                "mcp.confirm.message",
                "Show the message {message}: {words}",
                &[("message", &quoted(name)), ("words", &words)],
            )
        };
        match &self.0 {
            Change::Show(message) => {
                let kept = app.running.as_ref()?.home_state.messages.iter().find(|kept| kept.id == message.id)?;
                let words = match kept.text.trim().is_empty() {
                    true => t("mcp.confirm.no_words", "(no words)").to_owned(),
                    false => quoted(&one_line(&kept.text)),
                };
                Some(show(&message.name, words))
            }
            Change::ShowText { text, kept } => {
                // The assistant's own words: all of them, never cut.
                let words = crate::mcp::quoted_name(&one_line(text), usize::MAX);
                Some(show(kept.as_ref().map_or_else(|| quick_message_name(), |kept| &kept.name), words))
            }
            Change::Hide { named, up } => taken_off(named.as_ref(), up.as_ref()).map(|message| {
                tf("mcp.confirm.message_off", "Take the message {message} off.", &[("message", &quoted(&message.name))])
            }),
            Change::New { .. } | Change::Delete(_) => None,
        }
    }

    /// The message (`id`, `name`; a new one's name alone), what is done with it (`does`:
    /// `nothing` when a message to take off isn't up), and the `text` it is given.
    pub fn data(&self) -> Value {
        match &self.0 {
            Change::Show(message) => json!({"does": "show", "message": message.json()}),
            Change::ShowText { text, kept } => json!({
                "does": "show",
                "message": kept.as_ref().map_or_else(|| json!({"name": quick_message_name()}), Named::json),
                "text": text.trim(),
            }),
            Change::Hide { named, up } => match taken_off(named.as_ref(), up.as_ref()) {
                Some(message) => json!({"does": "hide", "message": message.json()}),
                None => json!({"does": "nothing", "message": named.as_ref().map(Named::json)}),
            },
            Change::New { name, text } => json!({"does": "new", "message": {"name": name}, "text": text}),
            Change::Delete(message) => json!({"does": "delete", "message": Named::of(message).json()}),
        }
    }
}

/// A message's words on one line, for a sentence.
pub(crate) fn one_line(text: &str) -> String {
    text.trim().replace('\n', " / ")
}

/// Whether these are the words of `message set`, which isn't on plan yet.
pub(crate) fn sets(args: &[String]) -> bool {
    args.get(1).is_some_and(|word| word.eq_ignore_ascii_case("set"))
}

/// What a `message` command but `message set` would do, from its words (`message` first) and
/// the messages as they are; or what to say instead. Any words: those of a row, and those no
/// row fits.
pub(crate) fn read(state: &HomeState, args: &[String]) -> Result<Planned, String> {
    let words = args.get(2..).unwrap_or_default();
    let typed = words.join(" ");
    let up = state.message_live.as_ref().map(|(message, _)| Named::of(message));
    Ok(Planned(match args.get(1).map(|word| word.to_lowercase()).as_deref() {
        Some("new") => match words {
            [name, text @ ..] => {
                if taken(state, name) {
                    return Err(format!("There is a message called {name} already."));
                }
                Change::New { name: name.clone(), text: text.join(" ") }
            }
            [] => return Err("message new NAME [WORDS]   (put a name with spaces in quotes)".to_owned()),
        },
        // At once, as in the window: `sp undo` puts it back (an old --yes is let by).
        Some("delete") => {
            let (_, name) = wants_yes(words);
            let message = &state.messages[found(state, &name.join(" "))?];
            state.leaves_open_item(message.id, &message.name)?;
            Change::Delete(Box::new(message.clone()))
        }
        // `message show --text WORDS`: words shown once, kept as the message "Quick message".
        Some("show") if words.first().is_some_and(|word| word == "--text") => {
            let text = words[1..].join(" ");
            if text.trim().is_empty() {
                return Err("message show --text WORDS".to_owned());
            }
            Change::ShowText { text, kept: state.messages.iter().find(|message| message.quick).map(Named::of) }
        }
        Some("show") => Change::Show(Named::of(&state.messages[found(state, &typed)?])),
        // As the window takes a message off: a saved message's card takes off that message only,
        // and the typed field's Take off whatever message is up. Nothing up is no change, said
        // in words.
        Some("hide") if typed.trim().is_empty() => Change::Hide { named: None, up },
        Some("hide") => {
            let named = Named::of(&state.messages[found(state, &typed)?]);
            Change::Hide { named: Some(named), up }
        }
        _ => return Err("message show NAME, or message hide [NAME]".to_owned()),
    }))
}

/// The message a name, a number or an id stands for.
fn found(state: &HomeState, typed: &str) -> Result<usize, String> {
    let (names, ids): (Vec<String>, Vec<Uuid>) =
        state.messages.iter().map(|message| (message.name.clone(), message.id)).unzip();
    find_by_id("message", &names, &ids, typed)
}

fn taken(state: &HomeState, name: &str) -> bool {
    state.messages.iter().any(|message| message.name.eq_ignore_ascii_case(name))
}

fn plan(app: &crate::App, parsed: &Parsed) -> Result<Plan, Refusal> {
    let refuse = |text: String| Refusal::of(text, "message");
    let running = app.running.as_ref().ok_or_else(|| refuse("The app isn't ready.".to_owned()))?;
    let planned = read(&running.home_state, &parsed.words).map_err(refuse)?;
    Ok(Plan { id: parsed.spec.id, step: Step::Message(planned) })
}

fn apply(app: &mut crate::App, plan: Plan, _by: &crate::By) -> Outcome {
    match plan.step {
        Step::Message(planned) => carry_out(app, planned),
        _ => Err(Refusal(Reply::failed(format!("{} isn't a message row.", plan.id)))),
    }
}

/// Carries out what [`read`] found, and its reply.
pub(crate) fn carry_out(app: &mut crate::App, planned: Planned) -> Outcome {
    let Some(running) = app.running.as_mut() else {
        return Err(Refusal::of("The app isn't ready.".to_owned(), "message"));
    };
    let (action, reply) = change(&mut running.home_state, planned.0)?;
    // Shown or taken off as a slide or a macro does it.
    if let Some(action) = action {
        app.run_action(action).map_err(|text| Refusal::of(text, "message"))?;
    }
    Ok(reply)
}

/// Changes the list of messages as planned; the action left to do on the screens, if there is
/// one, and the reply.
fn change(state: &mut HomeState, change: Change) -> Result<(Option<ShowAction>, Reply), Refusal> {
    Ok(match change {
        Change::Show(planned) => {
            // By its id alone: whatever else changed since, it is the message asked for.
            let message = state.messages.iter().find(|message| message.id == planned.id);
            let message = message.ok_or_else(|| Refusal::moved("message", &planned.name))?;
            let reply = Reply::done(format!("Showing the message {}.", message.name));
            (Some(ShowAction::Message { id: message.id, show: true }), reply)
        }
        Change::ShowText { text, .. } => {
            // As the Messages tab's field shows them: in the band, staying until taken off.
            let at = typed_message(&mut state.messages, &text.replace("\\n", "\n"));
            state.messages_changed = true;
            let kept = &state.messages[at];
            let said = format!("Showing \u{201c}{}\u{201d} (kept as the message {}).", text.trim(), kept.name);
            (Some(ShowAction::Message { id: kept.id, show: true }), Reply::done(said))
        }
        Change::Hide { named, .. } => {
            let up = state.message_live.as_ref().map(|(message, _)| Named::of(message));
            match (taken_off(named.as_ref(), up.as_ref()), named) {
                (Some(message), named) => {
                    let name = named.as_ref().map_or(&message.name, |named| &named.name);
                    let reply = Reply::done(format!("Took the message {name} off the screens."));
                    (Some(ShowAction::Message { id: message.id, show: false }), reply)
                }
                (None, Some(message)) => {
                    (None, Reply::done(format!("The message {} isn't on the screens.", message.name)))
                }
                (None, None) => (None, Reply::done("No message is on the screens.")),
            }
        }
        Change::New { name, text } => {
            if taken(state, &name) {
                return Err(Refusal::moved("message", &name));
            }
            let mut message = Message::new(name.clone());
            message.text = text.replace("\\n", "\n");
            let made = Named::of(&message).json();
            state.messages.push(message);
            state.messages_changed = true;
            let words = if text.trim().is_empty() {
                "no words yet".to_owned()
            } else {
                format!("\u{201c}{}\u{201d}", text.trim())
            };
            // Its id, to name it by from now on.
            (None, Reply::with(format!("Made the message {name}: {words}."), json!({"message": made})))
        }
        Change::Delete(message) => {
            let at = state.messages.iter().position(|have| *have == *message);
            let at = at.ok_or_else(|| Refusal::moved("message", &message.name))?;
            state.leaves_open_item(message.id, &message.name).map_err(|text| Refusal::of(text, "message"))?;
            let gone =
                state.delete_message(at).ok_or_else(|| Refusal::of("That message is gone.".to_owned(), "message"))?;
            (None, Reply::done(format!("Deleted the message {}.", gone.name)))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::perform::tests_of::{area_on_plan, resolved};

    fn a_message(name: &str, text: &str) -> Message {
        let mut message = Message::new(name.to_owned());
        message.text = text.to_owned();
        message
    }

    fn a_state() -> HomeState {
        HomeState { messages: vec![a_message("Welcome", "Hello"), a_message("Parking", "")], ..HomeState::default() }
    }

    const ROWS: &[(&str, &[&str], &str)] = &[
        ("message.show", &["message", "show", "Welcome"], "Show the message Welcome."),
        ("message.hide", &["message", "hide", "Welcome"], "The message Welcome isn't on the screens; change nothing."),
        ("message.hide", &["message", "hide"], "No message is on the screens; change nothing."),
        ("message.new", &["message", "new", "Later", "See you"], "Make the message Later: \u{201c}See you\u{201d}."),
        ("message.new", &["message", "new", "Later"], "Make the message Later, with no words yet."),
        (
            "message.show-text",
            &["message", "show", "--text", "Car lights"],
            "Show \u{201c}Car lights\u{201d}, kept as the message",
        ),
        ("message.delete", &["message", "delete", "Parking"], "Delete the message Parking."),
    ];

    /// Each row's plan says what it would do and changes nothing; carried out, the messages are
    /// as it said, and what goes on the screens is left to the app (`App::run_action`).
    #[test]
    fn a_message_row_is_planned_and_then_carried_out() {
        let mut tried = std::collections::BTreeSet::new();
        for (id, words, says) in ROWS {
            let mut state = a_state();
            let before = state.messages.clone();
            let parsed = resolved(words);
            assert_eq!(parsed.spec.id, *id, "{words:?}");
            let planned = read(&state, &parsed.words).unwrap_or_else(|refused| panic!("{words:?}: {refused}"));
            assert!(planned.words().starts_with(says), "{words:?}: {}", planned.words());
            assert!(planned.data()["does"].is_string(), "{words:?}: {}", planned.data());
            assert!(state.messages == before && !state.messages_changed, "{words:?}: a plan changes nothing");
            let (action, reply) = change(&mut state, planned.0).unwrap_or_else(|refused| panic!("{}", refused.0.text));
            assert_eq!(action.is_some(), id.starts_with("message.show"), "{words:?}: {}", reply.text);
            let keeps = matches!(*id, "message.show" | "message.hide");
            assert_eq!(state.messages == before, keeps, "{words:?}: {}", reply.text);
            tried.insert(*id);
        }
        assert_eq!(tried, area_on_plan("message."), "each message row on plan and apply is tried here");
    }

    /// A message whose name or words are being typed isn't deleted by a command; another is.
    #[test]
    fn a_message_being_typed_is_not_deleted_by_a_command() {
        let mut state = a_state();
        let planned = |state: &HomeState, name: &str| read(state, &resolved(&["message", "delete", name]).words);
        let early = planned(&state, "Parking").expect("planned").0;
        state.typing_field = Some(egui::Id::unique(("message words", state.messages[1].id)));
        let why = planned(&state, "Parking").expect_err("refused");
        assert!(why.starts_with("Parking is being edited at the computer"), "{why}");
        let Err(Refusal(refused)) = change(&mut state, early) else { panic!("done") };
        assert_eq!((refused.text, refused.code.as_deref()), (why, Some("editing_at_computer")));
        let other = planned(&state, "Welcome").expect("planned").0;
        assert!(change(&mut state, other).is_ok());
        assert_eq!(state.messages.len(), 1);
    }

    /// A plan for a message gone since, or a name taken since, does nothing.
    #[test]
    fn a_stale_message_plan_is_refused() {
        for words in
            [&["message", "show", "Welcome"][..], &["message", "new", "Later"], &["message", "delete", "Parking"]]
        {
            let mut state = a_state();
            let planned = read(&state, &resolved(words).words).unwrap_or_else(|refused| panic!("{refused}"));
            state.messages = vec![a_message("Later", "")];
            let now = state.messages.clone();
            let Err(Refusal(reply)) = change(&mut state, planned.0) else { panic!("{words:?}: done") };
            assert_eq!(reply.code.as_deref(), Some("changed"), "{words:?}: {}", reply.text);
            assert!(state.messages == now, "{words:?}: nothing done");
        }
    }

    /// The remote page names the message it read by its id: when another has gone up since, that
    /// one stays, and one deleted since takes none with a like name off.
    #[test]
    fn hide_by_id_takes_off_no_other_message() {
        let words = |words: &[&str]| resolved(words).words;
        let mut state = a_state();
        let id = state.messages[0].id.to_string();
        for (up, does) in [(0, true), (1, false)] {
            state.message_live = Some((state.messages[up].clone(), std::time::Instant::now()));
            let planned = read(&state, &words(&["message", "hide", &id])).expect("found by its id");
            let (action, reply) = change(&mut state, planned.0).unwrap_or_else(|refused| panic!("{}", refused.0.text));
            assert_eq!(action.is_some(), does, "{}", reply.text);
            assert_eq!(reply.text.ends_with("isn't on the screens."), !does, "{}", reply.text);
        }
        state.messages[0] = a_message("Welcome back", "Hello again");
        state.message_live = Some((state.messages[0].clone(), std::time::Instant::now()));
        assert!(read(&state, &words(&["message", "hide", &id])).is_err(), "deleted since");
        assert!(read(&state, &words(&["message", "hide"])).is_ok_and(|planned| planned.words().contains("back")));
    }

    /// A message that leaves by itself, or goes up, between the plan and its being carried out
    /// refuses nothing: what is up is looked at again, and the reply says what was done.
    #[test]
    fn a_message_that_leaves_meanwhile_refuses_no_show_or_hide() {
        let words = |words: &[&str]| resolved(words).words;
        for named in [&["message", "hide", "Welcome"][..], &["message", "hide"]] {
            let mut state = a_state();
            let up = Some((state.messages[0].clone(), std::time::Instant::now()));
            state.message_live = up.clone();
            let planned = read(&state, &words(named)).expect("planned");
            assert_eq!(planned.words(), "Take the message Welcome off the screens.");
            state.message_live = None;
            let (action, reply) = change(&mut state, planned.0).unwrap_or_else(|refused| panic!("{}", refused.0.text));
            assert!(action.is_none() && reply.ok && reply.text.ends_with("on the screens."), "{}", reply.text);

            let planned = read(&state, &words(named)).expect("planned");
            state.message_live = up;
            let (action, reply) = change(&mut state, planned.0).unwrap_or_else(|refused| panic!("{}", refused.0.text));
            assert!(action.is_some(), "{}", reply.text);
            assert_eq!(reply.text, "Took the message Welcome off the screens.");
        }
        let mut state = a_state();
        state.message_live = Some((state.messages[0].clone(), std::time::Instant::now()));
        let planned = read(&state, &words(&["message", "show", "Welcome"])).expect("planned");
        state.message_live = None;
        assert!(change(&mut state, planned.0).is_ok_and(|(action, _)| action.is_some()));
    }
}
