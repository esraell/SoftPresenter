//! `keys`: the keys that run the show (Settings › Keys) from the command line, read and changed
//! through the table's own methods (`key_table::KeyTable`) with the guards Settings › Keys keeps
//! round them: a key's action is set only on a row the card lists; a row every layout lists is
//! never taken out; choosing the layout already chosen changes nothing; Reset to Defaults and
//! Show a slide with go through the card's own functions. The table is kept with the
//! preferences, so each change is saved as one made in the window is.

use serde_json::{Value, json};

use crate::commands::codes::Code;
use crate::control::Reply;
use crate::home::HomeState;
use crate::home::settings::keys_card;
use crate::key_table::{KeyAction, KeyStyle, KeyTable, Names, ShowKey, SlideClick};

pub(crate) const USAGE: &str = "keys | keys set KEY ACTION | keys add KEY | keys remove KEY | keys reset | \
                     keys layout standard|alternative | keys click one|double";

/// The layout's word on the command line: `standard`, or `alternative` for the window's second
/// layout (Esc and the full stop clear the slide).
pub(crate) fn layout_word(style: KeyStyle) -> &'static str {
    match style {
        KeyStyle::SoftPresenter => "standard",
        KeyStyle::SoftProjector => "alternative",
    }
}

pub(crate) fn layout_of(typed: &str) -> Option<KeyStyle> {
    match typed.trim().to_lowercase().as_str() {
        "standard" => Some(KeyStyle::SoftPresenter),
        "alternative" => Some(KeyStyle::SoftProjector),
        _ => None,
    }
}

/// What puts a slide on screen with the pointer, in words.
pub(crate) fn click_words(click: SlideClick) -> &'static str {
    match click {
        SlideClick::One => "one click on any slide",
        SlideClick::Double => "a double-click (one click within the item on screen, but not on the Bible page)",
    }
}

/// An action as a command names it: by its name in the preferences file (`clear_all`) or as
/// its chooser says it ("Clear All"), whatever the case, spaces, dashes and underscores; a stage
/// layout and a macro by its name, number or id after `stage_layout` or `run_macro`
/// ([`Names::named`]), or as the chooser says it too ("Run Macro: Opening").
pub(crate) fn action_of(typed: &str, names: &Names) -> Result<KeyAction, String> {
    let squeeze = |words: &str| words.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let wanted = squeeze(typed);
    if let Some(found) = names.named(typed) {
        return found;
    }
    let own = names.actions();
    KeyAction::ALL
        .into_iter()
        .find(|action| !wanted.is_empty() && squeeze(action.name()) == wanted)
        .or_else(|| {
            let mut all = KeyAction::ALL.into_iter().chain(own);
            all.find(|action| !wanted.is_empty() && squeeze(&names.says(*action)) == wanted)
        })
        .ok_or_else(|| {
            let known: Vec<&str> = KeyAction::ALL.iter().map(|action| action.name()).collect();
            let text = format!(
                "No action called \u{201c}{}\u{201d}. The actions: {}, stage_layout NAME, run_macro NAME.",
                typed.trim(),
                known.join(", ")
            );
            crate::control::note_refusal(&text, Code::NotFound, json!({"param": "action"}));
            text
        })
}

/// The key a command names, or why there is none: one the app keeps says why, as Add a Key
/// does (`mac` for a Mac's keys).
pub(crate) fn key_of(typed: &str, mac: bool) -> Result<ShowKey, String> {
    match ShowKey::typed(typed, mac) {
        Ok(Some(key)) => Ok(key),
        Ok(None) => {
            let text = format!(
                "No key called \u{201c}{}\u{201d} can run the show. Name it as keys lists it (esc, f5, space, right, pagedown, period, b, numpad1…).",
                typed.trim()
            );
            crate::control::note_refusal(&text, Code::NotFound, json!({"param": "key"}));
            Err(text)
        }
        Err(refusal) => Err(refusal.reason(mac).unwrap_or_else(|| format!("{} can't run the show.", typed.trim()))),
    }
}

/// One row, as data: its name, its cap, what it does and what its layout gives it.
pub(crate) fn entry(table: &KeyTable, key: ShowKey, mac: bool, names: &Names) -> Value {
    let action = table.action(key);
    json!({
        "key": key.name(),
        "cap": key.cap_for(mac),
        "action": action.saved(),
        "does": names.says(action),
        "default": KeyTable::default_action(table.style, key).name(),
        "changed": table.is_changed(key),
        "added": table.is_added(key),
    })
}

/// The whole table, as `keys` says it: the layout and the click, then a line a row, in the
/// card's order (the keys added first).
fn table_reply(state: &HomeState, f_keys: bool) -> Reply {
    let mac = !f_keys;
    let table = &state.keys;
    let names = Names::of(state);
    let listed = table.listed(f_keys);
    let wide = listed.iter().map(|key| key.cap_for(mac).chars().count()).max().unwrap_or(0);
    let click = state.slide_click();
    let mut text = format!(
        "Key layout: {}. {}\nShow a slide with: {}{}.",
        layout_word(table.style),
        keys_card::style_line(table.style, mac),
        click_words(click),
        if state.slide_click_chosen.is_some() { "" } else { ", as the layout has it" }
    );
    for key in &listed {
        let action = table.action(*key);
        let cap = key.cap_for(mac);
        let pad = " ".repeat(wide.saturating_sub(cap.chars().count()));
        let note = if names.gone(action).is_some() {
            " (does nothing)".to_owned()
        } else if table.is_added(*key) {
            " (added)".to_owned()
        } else if table.is_changed(*key) {
            format!(" (the layout's: {})", KeyTable::default_action(table.style, *key).words())
        } else {
            String::new()
        };
        text.push_str(&format!("\n  {cap}{pad}  {}{note}", names.says(action)));
    }
    let none = keys_card::none_line(table, f_keys);
    if !none.is_empty() {
        text.push('\n');
        text.push_str(&none);
    }
    let actions: Vec<Value> = KeyAction::ALL
        .into_iter()
        .chain(names.actions())
        .map(|action| json!({"action": action.saved(), "does": names.says(action)}))
        .collect();
    Reply::with(
        text,
        json!({
            "layout": layout_word(table.style),
            "click": click.code(),
            "click_chosen": state.slide_click_chosen.is_some(),
            "keys_on_buttons": state.keys_on_buttons,
            "f_keys": f_keys,
            "keys": listed.iter().map(|key| entry(table, *key, mac, &names)).collect::<Vec<_>>(),
            "actions": actions,
        }),
    )
}

impl crate::App {
    /// `keys`, and `keys set|add|remove|reset|layout|click`: Settings › Keys' table, read and
    /// changed as the card changes it. In English whatever the window speaks, the caps and the
    /// actions' words too, as scripts read them (and name them). A change is carried out by plan
    /// and apply (`commands::settings::keys`); words that fit none of its rows (`keys layout
    /// other`, `keys frob`) come here, and are refused by the same function.
    pub(crate) fn ctl_keys(&mut self, args: &[String]) -> Result<Reply, String> {
        use crate::commands::settings::keys;
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        if args.len() < 2 {
            return Ok(crate::i18n::with_language(crate::i18n::Language::English, || {
                table_reply(state, state.keys_card.f_keys())
            }));
        }
        let change = keys::found(state, args)?;
        Ok(keys::carry_out(state, change))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_action_is_named_by_its_name_or_its_words() {
        let action_of = |typed: &str| action_of(typed, &Names::default());
        crate::i18n::with_language(crate::i18n::Language::English, || {
            assert_eq!(action_of("clear_all"), Ok(KeyAction::ClearAll));
            assert_eq!(action_of("Clear All"), Ok(KeyAction::ClearAll));
            assert_eq!(action_of("clear-slide"), Ok(KeyAction::ClearSlide));
            assert_eq!(action_of("next"), Ok(KeyAction::Next));
            assert_eq!(action_of("Next Slide"), Ok(KeyAction::Next));
            assert_eq!(action_of("go_bible"), Ok(KeyAction::GoToBible));
            assert_eq!(action_of("Go to Bible"), Ok(KeyAction::GoToBible));
            assert_eq!(action_of("NOTHING"), Ok(KeyAction::Nothing));
            let unknown = action_of("frobnicate").unwrap_err();
            assert!(unknown.contains("clear_all") && unknown.contains("show_again"), "{unknown}");
            assert!(action_of("").is_err());
        });
    }

    /// A macro and a stage layout by name, number or id, or in the chooser's words; one that isn't
    /// there is refused, and the table says a key's by name.
    #[test]
    fn a_macro_and_a_stage_layout_are_named_after_their_word() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let mut state = HomeState::default();
            state.macros.push(crate::macros::Macro::new("Opening".to_owned()));
            state.stage_layouts[1].name = "Band".to_owned();
            let (run, switch) =
                (KeyAction::RunMacro(state.macros[0].id), KeyAction::StageLayout(state.stage_layouts[1].id));
            let names = Names::of(&state);
            for typed in ["run_macro Opening", "run_macro 1", &run.saved(), "Run Macro: Opening"] {
                assert_eq!(action_of(typed, &names), Ok(run), "{typed}");
            }
            for typed in ["stage_layout Band", "stage_layout 2", &switch.saved(), "Switch to Stage Layout: Band"] {
                assert_eq!(action_of(typed, &names), Ok(switch), "{typed}");
            }
            for typed in ["run_macro", "run_macro Closing", "stage_layout Nowhere"] {
                assert!(action_of(typed, &names).is_err(), "{typed}");
            }
            state.keys.set(ShowKey::Escape, run);
            let reply = table_reply(&state, true);
            assert!(reply.text.contains("Run Macro: Opening (the layout's: Clear All)"), "{}", reply.text);
            let keys = reply.data["keys"].as_array().unwrap();
            let esc = keys.iter().find(|key| key["key"] == "esc").unwrap();
            assert_eq!((&esc["action"], &esc["does"]), (&json!(run.saved()), &json!("Run Macro: Opening")));
            state.delete_macro(0);
            let reply = table_reply(&state, true);
            assert!(reply.text.contains("Deleted Macro (does nothing)"), "{}", reply.text);
        });
    }

    #[test]
    fn the_layouts_are_standard_and_alternative() {
        assert_eq!(layout_of("Standard"), Some(KeyStyle::SoftPresenter));
        assert_eq!(layout_of("alternative"), Some(KeyStyle::SoftProjector));
        assert_eq!(layout_of("other"), None);
        for style in [KeyStyle::SoftPresenter, KeyStyle::SoftProjector] {
            assert_eq!(layout_of(layout_word(style)), Some(style));
        }
    }

    #[test]
    fn a_kept_key_is_refused_in_add_a_keys_words() {
        let english = |typed| crate::i18n::with_language(crate::i18n::Language::English, || key_of(typed, false));
        let enter = english("enter").unwrap_err();
        assert!(enter.contains("Enter always puts the picked slide on screen"), "{enter}");
        assert!(english("shift").unwrap_err().contains("No key called"));
        assert_eq!(key_of("Esc", false), Ok(ShowKey::Escape));
    }

    /// The table read: the layout and the click, then each row the card lists, in its order;
    /// as data, every row with its action and its layout's, and every action there is.
    #[test]
    fn the_table_is_said_row_by_row_with_the_layout_and_the_click() {
        let mut state = HomeState::default();
        state.keys.set(ShowKey::Escape, KeyAction::ClearSlide);
        state.keys.add_key(ShowKey::Other(winit::keyboard::KeyCode::KeyB), true).unwrap();
        let english =
            |f_keys| crate::i18n::with_language(crate::i18n::Language::English, || table_reply(&state, f_keys));
        let reply = english(true);
        assert!(reply.text.starts_with("Key layout: standard."), "{}", reply.text);
        assert!(reply.text.contains("Show a slide with: one click on any slide, as the layout has it."));
        let line = |cap: &str| {
            let line = reply.text.lines().find(|line| line.trim_start().starts_with(&format!("{cap} ")));
            line.map(|line| line.split_whitespace().skip(1).collect::<Vec<_>>().join(" ")).unwrap_or_default()
        };
        assert_eq!(line("Esc"), "Clear Slide (the layout's: Clear All)", "{}", reply.text);
        assert_eq!(line("B"), "Nothing (added)", "{}", reply.text);
        assert_eq!(line("Space"), "Next Slide", "{}", reply.text);
        let keys = reply.data["keys"].as_array().unwrap();
        assert_eq!(keys[0]["key"], "b", "the keys added come first");
        assert_eq!(keys.len(), 22, "the key added and the 21 rows with the F keys");
        let esc = keys.iter().find(|key| key["key"] == "esc").unwrap();
        assert_eq!((esc["action"].as_str(), esc["default"].as_str()), (Some("clear_slide"), Some("clear_all")));
        assert_eq!(esc["changed"], true);
        assert_eq!(
            reply.data["actions"].as_array().unwrap().len(),
            KeyAction::ALL.len() + state.stage_layouts.len(),
            "the app\u{2019}s own, then a stage layout each"
        );
        assert_eq!(reply.data["layout"], "standard");
        // On a Mac the F rows aren't listed.
        let mac = english(false);
        assert!(!mac.text.contains("F1 "), "{}", mac.text);
        assert_eq!(mac.data["keys"].as_array().unwrap().len(), 10);
    }
}
