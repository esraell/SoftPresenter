//! `keys set|add|remove|reset|layout|click`: Settings › Keys' table changed as the card changes
//! it (`control::show_keys` says what the commands keep to). The words are read into a change,
//! refused as the command says it ([`found`]); the change is made, and says what it did
//! ([`carry_out`]). Both in English whatever the window speaks, as `keys` always is; what a plan
//! says is in the window's language.

use serde_json::{Value, json};

use crate::commands::perform::Outcome;
use crate::control::Reply;
use crate::control::show_keys::{USAGE, action_of, click_words, entry, key_of, layout_of, layout_word};
use crate::home::HomeState;
use crate::home::settings::keys_card;
use crate::i18n::{Language, t, tf, with_language};
use crate::key_table::{KeyAction, KeyStyle, KeyTable, Names, Refusal, ShowKey, SlideClick};

/// A change to the table, found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    /// What a key listed does.
    Does(ShowKey, KeyAction),
    /// A key added at the top of the list.
    Add(ShowKey),
    /// A key added taken out again.
    Remove(ShowKey),
    /// Every key as its layout has it, the keys added taken out.
    Reset,
    Layout(KeyStyle),
    /// What puts a slide on screen with the pointer.
    Click(SlideClick),
}

/// The change `keys …` asks for (`args` from `keys` on), its refusals in English. Nothing is
/// changed.
pub(crate) fn found(state: &HomeState, args: &[String]) -> Result<Change, String> {
    with_language(Language::English, || found_in_english(state, args))
}

fn found_in_english(state: &HomeState, args: &[String]) -> Result<Change, String> {
    let word = |at: usize| args.get(at).map(|word| word.to_lowercase());
    let rest = |from: usize| args.get(from..).unwrap_or_default().join(" ");
    let f_keys = state.keys_card.f_keys();
    let mac = !f_keys;
    match (word(1).as_deref(), args.len()) {
        (Some("set"), 4..) => {
            let key = key_of(&args[2], mac)?;
            let action = action_of(&rest(3), &Names::of(state))?;
            // Settings › Keys has a chooser for the rows it lists only.
            if !state.keys.is_listed(key, f_keys) {
                return Err(format!(
                    "{} has no row on this computer: keys add {} first.",
                    key.said_for(mac),
                    key.name()
                ));
            }
            Ok(Change::Does(key, action))
        }
        (Some("add"), 3..) => {
            let key = key_of(&rest(2), mac)?;
            // As the table refuses it (`KeyTable::add_key`), tried on a copy.
            let refused = |refusal: Refusal| refusal.reason(mac).unwrap_or_else(|| "No key to add.".to_owned());
            state.keys.clone().add_key(key, f_keys).map(Change::Add).map_err(refused)
        }
        (Some("remove"), 3..) => {
            let key = key_of(&rest(2), mac)?;
            if state.keys.is_added(key) {
                return Ok(Change::Remove(key));
            }
            let said = key.said_for(mac);
            Err(if state.keys.is_listed(key, f_keys) {
                format!(
                    "{said} is one of the rows every layout lists: it can't be taken out (keys set {} nothing makes it do nothing).",
                    key.name()
                )
            } else {
                format!("{said} isn't in the list.")
            })
        }
        (Some("reset"), 2) => Ok(Change::Reset),
        (Some("layout"), 3) => {
            layout_of(&args[2]).map(Change::Layout).ok_or_else(|| "keys layout standard|alternative".to_owned())
        }
        (Some("click"), 3) => SlideClick::from_code(&args[2].to_lowercase())
            .map(Change::Click)
            .ok_or_else(|| "keys click one|double".to_owned()),
        _ => Err(USAGE.to_owned()),
    }
}

/// Makes the change, through the table's own methods and the card's own functions, and says what
/// it did.
pub(crate) fn carry_out(state: &mut HomeState, change: Change) -> Reply {
    with_language(Language::English, || carry_out_in_english(state, change))
}

fn carry_out_in_english(state: &mut HomeState, change: Change) -> Reply {
    let f_keys = state.keys_card.f_keys();
    let mac = !f_keys;
    let names = Names::of(state);
    match change {
        Change::Does(key, action) => {
            let said = key.said_for(mac);
            let data = |table: &KeyTable| entry(table, key, mac, &names);
            if state.keys.action(key) == action {
                return Reply::with(format!("{said} does {} already.", names.says(action)), data(&state.keys));
            }
            state.keys.set(key, action);
            let default = KeyTable::default_action(state.keys.style, key);
            let note = if state.keys.is_changed(key) && !state.keys.is_added(key) {
                format!(" (the layout's: {})", default.words())
            } else {
                String::new()
            };
            Reply::with(format!("{said} does {} now{note}.", names.says(action)), data(&state.keys))
        }
        Change::Add(key) => {
            // Found not to be in the list: it can't be refused now.
            let _ = state.keys.add_key(key, f_keys);
            Reply::with(
                format!(
                    "Added {} at the top of the list, doing {}: keys set {} ACTION says what it does.",
                    key.said_for(mac),
                    names.says(state.keys.action(key)),
                    key.name()
                ),
                entry(&state.keys, key, mac, &names),
            )
        }
        Change::Remove(key) => {
            let did = state.keys.action(key);
            state.keys.remove(key);
            state.keys_card.say.clear();
            Reply::with(
                format!("Took {} out of the list (it did {}).", key.said_for(mac), names.says(did)),
                json!({"key": key.name(), "removed": true}),
            )
        }
        Change::Reset => {
            let layout = layout_word(state.keys.style);
            if !keys_card::differs(&state.keys, f_keys) {
                return Reply::with(
                    format!("Every key is as the {layout} layout has it already."),
                    json!({"layout": layout, "reset": false}),
                );
            }
            let added = added(&state.keys, f_keys);
            keys_card::reset(state);
            let gone = if added.is_empty() {
                String::new()
            } else {
                format!("; the keys added are out of the list ({})", added.join(", "))
            };
            Reply::with(
                format!("Every key is back to the {layout} layout's{gone}."),
                json!({"layout": layout, "reset": true}),
            )
        }
        Change::Layout(style) => {
            let line = keys_card::style_line(style, mac);
            let word = layout_word(style);
            if style == state.keys.style {
                return Reply::with(
                    format!("The key layout is {word} already. {line}"),
                    json!({"layout": word, "click": state.slide_click().code()}),
                );
            }
            // As the Key layout switch: every row does what the layout says; the keys added
            // stay, each doing what it was set to.
            state.keys.set_style(style);
            let click = if state.slide_click_chosen.is_some() {
                String::new()
            } else {
                format!(" Show a slide with: {}, as this layout has it.", click_words(state.slide_click()))
            };
            Reply::with(
                format!("Key layout: {word}. {line} Every row does what it says; the keys added stay.{click}"),
                json!({"layout": word, "click": state.slide_click().code()}),
            )
        }
        Change::Click(click) => {
            // A half clicked is the person's choice, the one already lit too: it stays,
            // whatever the key layout is set to later.
            state.choose_slide_click(click);
            Reply::with(
                format!("Show a slide with: {}, whatever the key layout.", click_words(click)),
                json!({"click": click.code(), "click_chosen": true}),
            )
        }
    }
}

/// The keys added to the list, as they are said.
fn added(table: &KeyTable, f_keys: bool) -> Vec<String> {
    table.listed(f_keys).into_iter().filter(|key| table.is_added(*key)).map(|key| key.said_for(!f_keys)).collect()
}

/// A layout's name as Settings › Keys has it.
fn layout_name(style: KeyStyle) -> &'static str {
    match style {
        KeyStyle::SoftPresenter => t("settings.keys.style.softpresenter", "Standard"),
        KeyStyle::SoftProjector => t("settings.keys.style.softprojector", "Like SoftProjector"),
    }
}

/// The plan of a `keys` row: the change, and the table and the click it was found against.
#[derive(Clone, Debug)]
pub struct Planned {
    change: Change,
    table: KeyTable,
    /// What the stage layouts and the macros were called.
    names: Names,
    click: SlideClick,
    chosen: bool,
    f_keys: bool,
}

impl Planned {
    pub(super) fn words(&self) -> String {
        let said = |key: ShowKey| key.said_for(!self.f_keys);
        let layout = layout_name(self.table.style);
        let does = |action: KeyAction| self.names.says(action);
        match self.change {
            Change::Does(key, action) if self.table.action(key) == action => tf(
                "control.plan.keys.does_already",
                "{key} does {action} already: change nothing.",
                &[("key", &said(key)), ("action", &does(action))],
            ),
            Change::Does(key, action) => tf(
                "control.plan.keys.does",
                "Set {key} to do {action} (now {now}).",
                &[("key", &said(key)), ("action", &does(action)), ("now", &does(self.table.action(key)))],
            ),
            Change::Add(key) => {
                tf("control.plan.keys.add", "Add {key} to the keys that run the show.", &[("key", &said(key))])
            }
            Change::Remove(key) => tf(
                "control.plan.keys.remove",
                "Take {key} out of the keys that run the show (it does {action}).",
                &[("key", &said(key)), ("action", &does(self.table.action(key)))],
            ),
            Change::Reset if !keys_card::differs(&self.table, self.f_keys) => tf(
                "control.plan.keys.reset_already",
                "Every key is as in the layout \u{201c}{layout}\u{201d} already: change nothing.",
                &[("layout", layout)],
            ),
            Change::Reset => {
                let added = added(&self.table, self.f_keys);
                if added.is_empty() {
                    tf(
                        "control.plan.keys.reset",
                        "Put every key back to the layout \u{201c}{layout}\u{201d}.",
                        &[("layout", layout)],
                    )
                } else {
                    tf(
                        "control.plan.keys.reset_added",
                        "Put every key back to the layout \u{201c}{layout}\u{201d}, and take out the keys added: {keys}.",
                        &[("layout", layout), ("keys", &added.join(", "))],
                    )
                }
            }
            Change::Layout(style) if style == self.table.style => tf(
                "control.plan.keys.layout_already",
                "The key layout is \u{201c}{layout}\u{201d} already: change nothing.",
                &[("layout", layout)],
            ),
            Change::Layout(style) => tf(
                "control.plan.keys.layout",
                "Set the key layout to \u{201c}{layout}\u{201d} (now \u{201c}{now}\u{201d}): every key does what it says, and the keys added stay.",
                &[("layout", layout_name(style)), ("now", layout)],
            ),
            Change::Click(SlideClick::One) => {
                t("control.plan.keys.click_one", "Show a slide with one click, whatever the key layout.").to_owned()
            }
            Change::Click(SlideClick::Double) => {
                t("control.plan.keys.click_double", "Show a slide with a double-click, whatever the key layout.")
                    .to_owned()
            }
        }
    }

    /// What is set and what it is now: a key's `action`, the `layout`, or the `click`.
    pub(super) fn data(&self) -> Value {
        let layout = layout_word(self.table.style);
        match self.change {
            Change::Does(key, action) => {
                json!({"key": key.name(), "action": action.saved(), "now": self.table.action(key).saved()})
            }
            Change::Add(key) => json!({"key": key.name(), "add": true}),
            Change::Remove(key) => {
                json!({"key": key.name(), "remove": true, "now": self.table.action(key).saved()})
            }
            Change::Reset => json!({"layout": layout, "reset": keys_card::differs(&self.table, self.f_keys)}),
            Change::Layout(style) => json!({"layout": layout_word(style), "now": layout}),
            Change::Click(click) => json!({"click": click.code(), "now": self.click.code()}),
        }
    }
}

/// The plan of a `keys` row's words (`args` from `keys` on).
pub(crate) fn plan_on(state: &HomeState, args: &[String]) -> Result<Planned, String> {
    let change = found(state, args)?;
    Ok(Planned {
        change,
        table: state.keys.clone(),
        names: Names::of(state),
        click: state.slide_click(),
        chosen: state.slide_click_chosen.is_some(),
        f_keys: state.keys_card.f_keys(),
    })
}

/// The plan carried out: refused, with nothing changed, when the table or the click has changed
/// since it was found.
pub(crate) fn apply_on(state: &mut HomeState, planned: Planned) -> Outcome {
    let click = (state.slide_click(), state.slide_click_chosen.is_some());
    if state.keys != planned.table || click != (planned.click, planned.chosen) {
        return Err(crate::commands::perform::Refusal::moved("keys", t("control.plan.keys.table", "What the keys do")));
    }
    // The stage layout or macro it gives the key has been deleted or renamed since.
    if let Change::Does(_, action) = planned.change
        && Names::of(state).says(action) != planned.names.says(action)
    {
        return Err(crate::commands::perform::Refusal::moved("keys", &planned.names.says(action)));
    }
    Ok(carry_out(state, planned.change))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::perform;

    /// A window with a PC's keys, where the F rows are listed.
    fn a_window() -> HomeState {
        let mut state = HomeState::default();
        state.keys_card.f_keys = Some(true);
        state
    }

    fn words(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_owned).collect()
    }

    fn plan(state: &HomeState, line: &str) -> Result<Planned, String> {
        assert!(perform::planned(&words(line)).is_some(), "{line} is on plan");
        plan_on(state, &words(line))
    }

    fn seen(state: &HomeState) -> (KeyTable, Option<SlideClick>, String) {
        (state.keys.clone(), state.slide_click_chosen, state.keys_card.say.clone())
    }

    /// One change after another: what each plan says, and what its reply says once made, which is
    /// what the command always said.
    #[test]
    fn a_plan_says_what_a_key_would_do_and_carrying_it_out_does_just_that() {
        let mut state = a_window();
        for (line, planned, reply) in [
            (
                "keys set esc clear_slide",
                "Set Esc to do Clear Slide (now Clear All).",
                "Esc does Clear Slide now (the layout's: Clear All).",
            ),
            (
                "keys set Esc Clear Slide",
                "Esc does Clear Slide already: change nothing.",
                "Esc does Clear Slide already.",
            ),
            (
                "keys add b",
                "Add B to the keys that run the show.",
                "Added B at the top of the list, doing Nothing: keys set b ACTION says what it does.",
            ),
            ("keys set b next", "Set B to do Next Slide (now Nothing).", "B does Next Slide now."),
            (
                "keys remove b",
                "Take B out of the keys that run the show (it does Next Slide).",
                "Took B out of the list (it did Next Slide).",
            ),
            (
                "keys reset",
                "Put every key back to the layout \u{201c}Standard\u{201d}.",
                "Every key is back to the standard layout's.",
            ),
            (
                "keys reset",
                "Every key is as in the layout \u{201c}Standard\u{201d} already: change nothing.",
                "Every key is as the standard layout has it already.",
            ),
            (
                "keys click double",
                "Show a slide with a double-click, whatever the key layout.",
                "Show a slide with: a double-click (one click within the item on screen, but not on the Bible page), whatever the key layout.",
            ),
        ] {
            let before = seen(&state);
            let plan = plan(&state, line).unwrap_or_else(|why| panic!("{line}: {why}"));
            assert_eq!(plan.words(), planned, "{line}");
            assert_eq!(seen(&state), before, "{line}: a plan changes nothing");
            let said = apply_on(&mut state, plan).unwrap_or_else(|refusal| panic!("{line}: {refusal:?}"));
            assert_eq!(said.text, reply, "{line}");
        }
        assert_eq!(state.keys, KeyTable::default());
        assert_eq!(state.slide_click_chosen, Some(SlideClick::Double));
    }

    /// The layout set, whose keys added stay, and a reset that takes them out.
    #[test]
    fn a_layout_set_keeps_the_keys_added_and_a_reset_takes_them_out() {
        let mut state = a_window();
        for line in ["keys add b", "keys layout alternative"] {
            let plan = plan(&state, line).unwrap();
            apply_on(&mut state, plan).unwrap();
        }
        assert_eq!(state.keys.style, KeyStyle::SoftProjector);
        let layout = plan(&state, "keys layout Alternative").unwrap();
        assert!(layout.words().contains("already: change nothing"), "{}", layout.words());
        assert!(apply_on(&mut state, layout).unwrap().text.starts_with("The key layout is alternative already."));
        let reset = plan(&state, "keys reset").unwrap();
        assert!(reset.words().ends_with("and take out the keys added: B."), "{}", reset.words());
        let said = apply_on(&mut state, reset).unwrap().text;
        assert_eq!(said, "Every key is back to the alternative layout's; the keys added are out of the list (B).");
        assert!(!keys_card::differs(&state.keys, true));
    }

    /// Each refusal in the command's own words, in English whatever the window speaks, with
    /// nothing changed.
    #[test]
    fn a_change_the_table_refuses_is_refused_by_its_plan() {
        let state = a_window();
        for (line, said) in [
            ("keys set frobnicate next", "No key called"),
            ("keys set esc frobnicate", "No action called"),
            ("keys set b next", "B has no row on this computer: keys add b first."),
            ("keys add enter", "Enter always puts the picked slide on screen"),
            ("keys add esc", "Esc is in the list already."),
            ("keys remove space", "Space is one of the rows every layout lists: it can't be taken out"),
            ("keys remove b", "B isn't in the list."),
            ("keys set esc", USAGE),
        ] {
            let refused = with_language(Language::German, || plan(&state, line)).expect_err(line);
            assert!(refused.starts_with(said), "{line}: {refused}");
        }
        assert_eq!(state.keys, KeyTable::default());
        // Words no row on plan fits go to the handler, which refuses them by the same function.
        for (line, said) in [("keys layout other", "keys layout standard|alternative"), ("keys frob", USAGE)] {
            assert!(perform::planned(&words(line)).is_none(), "{line}");
            assert_eq!(found(&state, &words(line)), Err(said.to_owned()), "{line}");
        }
    }

    /// A key given a macro says it by name; a macro deleted between the plan and the change is
    /// refused, and nothing changes.
    #[test]
    fn a_key_is_given_a_macro_that_is_still_there() {
        let mut state = a_window();
        state.macros.push(crate::macros::Macro::new("Opening".to_owned()));
        let set = plan(&state, "keys set f7 run_macro Opening").unwrap();
        assert_eq!(set.words(), "Set F7 to do Run Macro: Opening (now Nothing).");
        let said = apply_on(&mut state, set.clone()).unwrap().text;
        assert_eq!(said, "F7 does Run Macro: Opening now (the layout's: Nothing).");
        state.keys.reset();
        state.delete_macro(0);
        assert!(apply_on(&mut state, set).is_err());
        assert_eq!(state.keys, KeyTable::default());
    }

    #[test]
    fn a_plan_whose_table_changed_since_is_refused() {
        let mut state = a_window();
        let set = plan(&state, "keys set esc clear_slide").unwrap();
        state.keys.set(ShowKey::Space, KeyAction::Previous);
        let before = seen(&state);
        let Err(perform::Refusal(refused)) = apply_on(&mut state, set) else { panic!("refused") };
        assert_eq!((refused.code.as_deref(), &refused.data["moved"]), (Some("changed"), &json!(["keys"])));
        assert_eq!(seen(&state), before, "nothing was changed");
        let click = plan(&state, "keys click one").unwrap();
        state.choose_slide_click(SlideClick::Double);
        assert!(apply_on(&mut state, click).is_err());
    }
}
