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
use crate::key_table::{KeyAction, KeyStyle, KeyTable, ShowKey, SlideClick};

const USAGE: &str = "keys | keys set KEY ACTION | keys add KEY | keys remove KEY | keys reset | \
                     keys layout standard|alternative | keys click one|double";

/// The layout's word on the command line: `standard`, or `alternative` for the window's second
/// layout (Esc and the full stop clear the slide).
pub(crate) fn layout_word(style: KeyStyle) -> &'static str {
    match style {
        KeyStyle::SoftPresenter => "standard",
        KeyStyle::SoftProjector => "alternative",
    }
}

fn layout_of(typed: &str) -> Option<KeyStyle> {
    match typed.trim().to_lowercase().as_str() {
        "standard" => Some(KeyStyle::SoftPresenter),
        "alternative" => Some(KeyStyle::SoftProjector),
        _ => None,
    }
}

/// What puts a slide on screen with the pointer, in words.
fn click_words(click: SlideClick) -> &'static str {
    match click {
        SlideClick::One => "one click on any slide",
        SlideClick::Double => "a double-click (one click within the item on screen)",
    }
}

/// An action as a command names it: by its name in the preferences file (`clear_all`) or as
/// its chooser says it ("Clear All"), whatever the case, spaces, dashes and underscores.
pub(crate) fn action_of(typed: &str) -> Result<KeyAction, String> {
    let squeeze = |words: &str| words.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let wanted = squeeze(typed);
    KeyAction::ALL
        .into_iter()
        .find(|action| !wanted.is_empty() && (squeeze(action.name()) == wanted || squeeze(&action.words()) == wanted))
        .ok_or_else(|| {
            let names: Vec<&str> = KeyAction::ALL.iter().map(|action| action.name()).collect();
            let text = format!("No action called \u{201c}{}\u{201d}. The actions: {}.", typed.trim(), names.join(", "));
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
fn entry(table: &KeyTable, key: ShowKey, mac: bool) -> Value {
    let action = table.action(key);
    json!({
        "key": key.name(),
        "cap": key.cap_for(mac),
        "action": action.name(),
        "does": action.words(),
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
        let note = if table.is_added(*key) {
            " (added)".to_owned()
        } else if table.is_changed(*key) {
            format!(" (the layout's: {})", KeyTable::default_action(table.style, *key).words())
        } else {
            String::new()
        };
        text.push_str(&format!("\n  {cap}{pad}  {}{note}", action.words()));
    }
    let none = keys_card::none_line(table, f_keys);
    if !none.is_empty() {
        text.push('\n');
        text.push_str(&none);
    }
    let actions: Vec<Value> =
        KeyAction::ALL.iter().map(|action| json!({"action": action.name(), "does": action.words()})).collect();
    Reply::with(
        text,
        json!({
            "layout": layout_word(table.style),
            "click": click.code(),
            "click_chosen": state.slide_click_chosen.is_some(),
            "keys_on_buttons": state.keys_on_buttons,
            "f_keys": f_keys,
            "keys": listed.iter().map(|key| entry(table, *key, mac)).collect::<Vec<_>>(),
            "actions": actions,
        }),
    )
}

impl crate::App {
    /// `keys`, and `keys set|add|remove|reset|layout|click`: Settings › Keys' table, read and
    /// changed as the card changes it. In English whatever the window speaks, the caps and the
    /// actions' words too, as scripts read them (and name them).
    pub(crate) fn ctl_keys(&mut self, args: &[String]) -> Result<Reply, String> {
        crate::i18n::with_language(crate::i18n::Language::English, || self.keys_in_english(args))
    }

    fn keys_in_english(&mut self, args: &[String]) -> Result<Reply, String> {
        let word = |at: usize| args.get(at).map(|word| word.to_lowercase());
        let rest = |from: usize| args.get(from..).unwrap_or_default().join(" ");
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let f_keys = state.keys_card.f_keys();
        let mac = !f_keys;
        match (word(1).as_deref(), args.len()) {
            (None, _) => Ok(table_reply(state, f_keys)),
            (Some("set"), 4..) => {
                let key = key_of(&args[2], mac)?;
                let action = action_of(&rest(3))?;
                let said = key.said_for(mac);
                // Settings › Keys has a chooser for the rows it lists only.
                if !state.keys.is_listed(key, f_keys) {
                    return Err(format!("{said} has no row on this computer: keys add {} first.", key.name()));
                }
                let data = |table: &KeyTable| entry(table, key, mac);
                if state.keys.action(key) == action {
                    return Ok(Reply::with(format!("{said} does {} already.", action.words()), data(&state.keys)));
                }
                state.keys.set(key, action);
                let default = KeyTable::default_action(state.keys.style, key);
                let note = if state.keys.is_changed(key) && !state.keys.is_added(key) {
                    format!(" (the layout's: {})", default.words())
                } else {
                    String::new()
                };
                Ok(Reply::with(format!("{said} does {} now{note}.", action.words()), data(&state.keys)))
            }
            (Some("add"), 3..) => {
                let key = key_of(&rest(2), mac)?;
                match state.keys.add_key(key, f_keys) {
                    Ok(key) => {
                        let action = state.keys.action(key);
                        Ok(Reply::with(
                            format!(
                                "Added {} at the top of the list, doing {}: keys set {} ACTION says what it does.",
                                key.said_for(mac),
                                action.words(),
                                key.name()
                            ),
                            entry(&state.keys, key, mac),
                        ))
                    }
                    Err(refusal) => Err(refusal.reason(mac).unwrap_or_else(|| "No key to add.".to_owned())),
                }
            }
            (Some("remove"), 3..) => {
                let key = key_of(&rest(2), mac)?;
                let said = key.said_for(mac);
                if !state.keys.is_added(key) {
                    return Err(if state.keys.is_listed(key, f_keys) {
                        format!(
                            "{said} is one of the rows every layout lists: it can't be taken out (keys set {} nothing makes it do nothing).",
                            key.name()
                        )
                    } else {
                        format!("{said} isn't in the list.")
                    });
                }
                let did = state.keys.action(key);
                state.keys.remove(key);
                state.keys_card.say.clear();
                Ok(Reply::with(
                    format!("Took {said} out of the list (it did {}).", did.words()),
                    json!({"key": key.name(), "removed": true}),
                ))
            }
            (Some("reset"), 2) => {
                let layout = layout_word(state.keys.style);
                if !keys_card::differs(&state.keys, f_keys) {
                    return Ok(Reply::with(
                        format!("Every key is as the {layout} layout has it already."),
                        json!({"layout": layout, "reset": false}),
                    ));
                }
                let added: Vec<String> = state
                    .keys
                    .listed(f_keys)
                    .into_iter()
                    .filter(|key| state.keys.is_added(*key))
                    .map(|key| key.said_for(mac))
                    .collect();
                keys_card::reset(state);
                let gone = if added.is_empty() {
                    String::new()
                } else {
                    format!("; the keys added are out of the list ({})", added.join(", "))
                };
                Ok(Reply::with(
                    format!("Every key is back to the {layout} layout's{gone}."),
                    json!({"layout": layout, "reset": true}),
                ))
            }
            (Some("layout"), 3) => {
                let style = layout_of(&args[2]).ok_or("keys layout standard|alternative")?;
                let line = keys_card::style_line(style, mac);
                let word = layout_word(style);
                if style == state.keys.style {
                    return Ok(Reply::with(
                        format!("The key layout is {word} already. {line}"),
                        json!({"layout": word, "click": state.slide_click().code()}),
                    ));
                }
                // As the Key layout switch: every row does what the layout says; the keys added
                // stay, each doing what it was set to.
                state.keys.set_style(style);
                let click = if state.slide_click_chosen.is_some() {
                    String::new()
                } else {
                    format!(" Show a slide with: {}, as this layout has it.", click_words(state.slide_click()))
                };
                Ok(Reply::with(
                    format!("Key layout: {word}. {line} Every row does what it says; the keys added stay.{click}"),
                    json!({"layout": word, "click": state.slide_click().code()}),
                ))
            }
            (Some("click"), 3) => {
                let click = SlideClick::from_code(&args[2].to_lowercase()).ok_or("keys click one|double")?;
                // A half clicked is the person's choice, the one already lit too: it stays,
                // whatever the key layout is set to later.
                state.choose_slide_click(click);
                Ok(Reply::with(
                    format!("Show a slide with: {}, whatever the key layout.", click_words(click)),
                    json!({"click": click.code(), "click_chosen": true}),
                ))
            }
            _ => Err(USAGE.to_owned()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_action_is_named_by_its_name_or_its_words() {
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
        assert_eq!(reply.data["actions"].as_array().unwrap().len(), KeyAction::ALL.len());
        assert_eq!(reply.data["layout"], "standard");
        // On a Mac the F rows aren't listed.
        let mac = english(false);
        assert!(!mac.text.contains("F1 "), "{}", mac.text);
        assert_eq!(mac.data["keys"].as_array().unwrap().len(), 10);
    }
}
