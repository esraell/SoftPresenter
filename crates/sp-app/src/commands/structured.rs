//! The structured form of a command: `{"cmd": "<row id>", "params": {…}}` in place of its typed
//! words, taken on the control socket (protocol 3), the Remote Control WebSocket and the
//! assistants' `run_command`.
//!
//! The form is turned into the words the row's handler reads ([`words_of`]), from the row's
//! params in the catalog, and goes on from there exactly as typed words do: the one decision
//! (`commands::policy`), then the same handler. So the two forms can never disagree: a request is
//! allowed, refused and carried out by its words, whichever form it came in, and the words made
//! must be the row named ([`resolve`]) or the request is refused.
//!
//! Each param is given by its key, as `sp help --json` and `describe_command` give it
//! ([`key_of`]): a name or words as a string (words as a list of strings too), a number as a
//! number, a choice as one of its values, a flag by its word (`--show`) as `true`, and settings as
//! one object under `settings`. A file or a secret only the computer's own user gives.
//!
//! [`params_of`] reads typed words back into the form, for a dry run's answer and for the test that
//! holds every row's examples to it, both ways.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use super::catalog::{CATALOG, Key, Param, Spec, Unit};
use super::codes::Code;
use super::ids::id_typed;
use super::resolve::{by_id, resolve};
use crate::i18n::tf;

/// The most words a command may have, and the most bytes in all of them, however it is sent.
pub const MOST_WORDS: usize = 64;
pub const MOST_BYTES: usize = 64 * 1024;

/// The computer's own yes to what can't be undone: typed only when given.
const YES: &str = "--yes";

/// Who gives the structured form: a file or a secret only the computer's own user may.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Giver {
    /// `sp` and programs on the control socket, as the computer's own user.
    Computer,
    /// A remote page or a paired device.
    Page,
    /// An AI assistant, through `sp mcp`.
    Assistant,
}

/// A structured command refused: its reply's code, the param it is about (`data.param`), and why,
/// in the language words are being made in (a page's; `sp`'s replies are turned back into
/// English).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub code: Code,
    pub param: Option<String>,
    pub text: String,
}

impl Refused {
    fn new(code: Code, param: Option<&str>, text: String) -> Self {
        Refused { code, param: param.map(str::to_owned), text }
    }

    /// The reply's data: the param it is about.
    pub fn data(&self) -> Value {
        match &self.param {
            Some(param) => json!({ "param": param }),
            None => Value::Null,
        }
    }

    /// As a reply.
    pub fn reply(&self) -> crate::control::Reply {
        let mut reply = crate::control::Reply::refused(self.code, self.text.clone());
        reply.data = self.data();
        reply
    }
}

/// The words a key is typed before, as the catalog says of its params: the joining words, and
/// options (`--layer`).
const JOINING: &[&str] = &["to", "in", "from", "at", "as", "with", "after", "group"];

/// Whether a key is typed before its value by its name alone: a joining word, or an option.
fn keyed(key: &str) -> bool {
    key.starts_with("--") || JOINING.contains(&key)
}

/// Whether a param is typed after its key (`in Sunday`, `--layer media`, `me 2`): a joining word
/// or an option, or one the row marks so ([`Param::AfterKey`]). Never a flag or settings.
pub fn typed_after_key(param: &Param) -> bool {
    let (inner, _, after) = unwrapped(param);
    !matches!(inner, Param::Flag { .. } | Param::Settings { .. }) && (after || keyed(key_of(&inner)))
}

/// The key a param is given by in the structured form: its key; a flag's word, as it is typed;
/// `settings` for settings.
pub fn key_of(param: &Param) -> &'static str {
    match *param {
        Param::Name { key, .. }
        | Param::Number { key, .. }
        | Param::Choice { key, .. }
        | Param::File { key, .. }
        | Param::Secret { key }
        | Param::Words { key, .. } => key,
        Param::Flag { word } => word,
        Param::Settings { .. } => "settings",
        Param::Optional(inner) | Param::AfterKey(inner) => key_of(inner),
    }
}

/// A param without its `Optional` and `AfterKey`: what it is, whether it may be left out, and
/// whether the row marks it as typed after its key.
fn unwrapped(param: &Param) -> (Param, bool, bool) {
    match *param {
        Param::Optional(inner) => {
            let (param, _, after) = unwrapped(inner);
            (param, true, after)
        }
        Param::AfterKey(inner) => {
            let (param, optional, _) = unwrapped(inner);
            (param, optional, true)
        }
        other => (other, false, false),
    }
}

/// A key a request gave, as a refusal names it: quoted, on one line, cut short.
fn shown(key: &str) -> String {
    crate::mcp::quoted_name(key, 40)
}

/// The words of the structured form `{cmd, params}`: the row named, and its words with its params
/// as they are typed, which then go on exactly as typed words do. Refused: a `cmd` that is no row
/// (`unknown_command`); `params` that aren't an object (`bad_request`); a param missing, one the
/// row hasn't, or a value of the wrong kind (`usage`, naming the param); a file or a secret from a
/// page (`refused_here`) or an assistant (`refused_assistant`), before it is put in any words;
/// too many words (`bad_request`); and params that make another row's words (`usage`).
pub fn words_of(cmd: &str, params: Option<&Value>, giver: Giver) -> Result<(&'static Spec, Vec<String>), Refused> {
    let id = cmd.trim();
    let Some(spec) = by_id(id) else { return Err(unknown(id)) };
    let empty = Map::new();
    let given = match params {
        None | Some(Value::Null) => &empty,
        Some(Value::Object(given)) => given,
        Some(_) => {
            return Err(Refused::new(
                Code::BadRequest,
                Some("params"),
                tf("control.structured.params", "A command's params are an object, each param by its key.", &[]),
            ));
        }
    };
    let mut words: Vec<String> = spec.words.iter().map(|word| (*word).to_owned()).collect();
    let mut used: BTreeSet<&str> = BTreeSet::new();
    for given_param in spec.params {
        let (param, optional, _) = unwrapped(given_param);
        let after = typed_after_key(given_param);
        let key = key_of(&param);
        let value = given.get(key).filter(|value| !value.is_null());
        used.insert(key);
        match (value, param) {
            // An option is typed only when given, never for the sender: `--yes`, the computer's
            // own yes, is left out as typed words without it are, so the command asks for it
            // (refused for want of it; a dry run says `asks_first`), and another option the row
            // needs is missing. A word of the row's shape (`mixer follow off`) is one of its words.
            (None, Param::Flag { word }) if !optional && word == YES => {}
            (None, Param::Flag { word }) if !optional && !word.starts_with("--") => words.push(word.to_owned()),
            (None, _) if optional => {}
            (None, _) => return Err(missing(spec, key)),
            (Some(value), _) => put(spec, param, optional, after, key, value, giver, &mut words)?,
        }
    }
    if let Some(extra) = given.keys().find(|key| !used.contains(key.as_str())) {
        return Err(Refused::new(
            Code::Usage,
            Some(extra),
            tf(
                "control.structured.extra",
                "{cmd} has no param {param}: sp help --json gives each command's params.",
                &[("cmd", spec.id), ("param", &shown(extra))],
            ),
        ));
    }
    within_limits(&words)?;
    match resolve(&words) {
        Some(parsed) if parsed.spec.id == spec.id => Ok((spec, words)),
        Some(parsed) => Err(Refused::new(
            Code::Usage,
            None,
            tf(
                "control.structured.other_row",
                "Those params make another command than {cmd}: {other}. Send it as {other}.",
                &[("cmd", spec.id), ("other", parsed.spec.id)],
            ),
        )),
        None => Err(Refused::new(
            Code::Usage,
            None,
            tf(
                "control.structured.no_row",
                "Those params don't make a command {cmd} takes; its examples in sp help --json show how it goes.",
                &[("cmd", spec.id)],
            ),
        )),
    }
}

/// Refuses words, however they were sent, past what a command may be: [`MOST_WORDS`] words,
/// [`MOST_BYTES`] in all, and no NUL character (`bad_request`).
pub fn within_limits(words: &[String]) -> Result<(), Refused> {
    let bytes: usize = words.iter().map(String::len).sum();
    if words.len() > MOST_WORDS || bytes > MOST_BYTES || words.iter().any(|word| word.contains('\0')) {
        return Err(Refused::new(
            Code::BadRequest,
            None,
            tf(
                "control.structured.too_long",
                "A command has at most 64 words, 64 KB in all, and no NUL character.",
                &[],
            ),
        ));
    }
    Ok(())
}

/// A `cmd` that is no row: `unknown_command`, with the ids that start the same (`data.near`).
fn unknown(id: &str) -> Refused {
    let first = id.split('.').next().unwrap_or_default();
    let near: Vec<&str> = CATALOG
        .iter()
        .filter(|spec| !first.is_empty() && spec.id.split('.').next() == Some(first))
        .map(|spec| spec.id)
        .take(12)
        .collect();
    let mut text = tf(
        "control.structured.unknown",
        "SoftPresenter has no command {cmd}: sp help --json lists every command's id.",
        &[("cmd", &shown(id))],
    );
    if !near.is_empty() {
        text.push_str(&format!(" ({})", near.join(", ")));
    }
    Refused::new(Code::UnknownCommand, Some("cmd"), text)
}

fn missing(spec: &Spec, key: &str) -> Refused {
    Refused::new(
        Code::Usage,
        Some(key),
        tf("control.structured.missing", "{cmd} needs its param {param}.", &[("cmd", spec.id), ("param", key)]),
    )
}

/// A name, a word or one of a list of words given: a string, or a number, never empty and never
/// starting with `--`, so that it can't be read as an option.
fn one_word(spec: &Spec, key: &str, value: &Value) -> Result<String, Refused> {
    let text = match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    };
    match text {
        Some(text) if !text.trim().is_empty() && !text.trim_start().starts_with("--") => Ok(text),
        _ => Err(word_refused(spec, key)),
    }
}

fn word_refused(spec: &Spec, key: &str) -> Refused {
    Refused::new(
        Code::Usage,
        Some(key),
        tf(
            "control.structured.word",
            "{cmd}'s {param} is words: not empty, and not starting with --.",
            &[("cmd", spec.id), ("param", key)],
        ),
    )
}

/// A number given as a number, or as words that are one.
fn number_of(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse::<f64>().ok(),
        _ => None,
    }
    .filter(|number| number.is_finite())
}

/// A number as it is typed: a whole one without a point.
fn number_word(number: f64) -> String {
    if number.fract() == 0.0 && number.abs() < 1e15 { format!("{}", number as i64) } else { number.to_string() }
}

/// A number as data: whole, or not.
fn number_value(number: f64) -> Value {
    if number.fract() == 0.0 && number.abs() < 1e15 { json!(number as i64) } else { json!(number) }
}

fn number_refused(spec: &Spec, key: &str, min: f64, max: f64) -> Refused {
    let bounded = |value: f64| value.is_finite() && value.abs() != f64::MAX;
    let (low, high) = (number_word(min), number_word(max));
    let text = match (bounded(min), bounded(max)) {
        (true, true) => tf(
            "control.structured.number",
            "{cmd}'s {param} is a number from {min} to {max}.",
            &[("cmd", spec.id), ("param", key), ("min", &low), ("max", &high)],
        ),
        (true, false) => tf(
            "control.structured.number_from",
            "{cmd}'s {param} is a number from {min}.",
            &[("cmd", spec.id), ("param", key), ("min", &low)],
        ),
        _ => tf("control.structured.a_number", "{cmd}'s {param} is a number.", &[("cmd", spec.id), ("param", key)]),
    };
    Refused::new(Code::Usage, Some(key), text)
}

fn choice_refused(spec: &Spec, key: &str, values: &[&str]) -> Refused {
    Refused::new(
        Code::Usage,
        Some(key),
        tf(
            "control.structured.choice",
            "{cmd}'s {param} is one of: {values}.",
            &[("cmd", spec.id), ("param", key), ("values", &values.join(", "))],
        ),
    )
}

/// One of a choice's values, given as words (or a number), in any case: the value as the row has
/// it.
fn chosen(value: &Value, values: &[&'static str]) -> Option<&'static str> {
    let text = match value {
        Value::String(text) => text.trim().to_owned(),
        Value::Number(number) => number.to_string(),
        _ => return None,
    };
    values.iter().copied().find(|choice| choice.eq_ignore_ascii_case(&text))
}

/// Puts one param's value in the words, as it is typed: after its key where it is typed so.
#[allow(clippy::too_many_arguments)]
fn put(
    spec: &Spec,
    param: Param,
    optional: bool,
    after: bool,
    key: &'static str,
    value: &Value,
    giver: Giver,
    words: &mut Vec<String>,
) -> Result<(), Refused> {
    let before = |words: &mut Vec<String>| {
        if after {
            words.push(key.to_owned());
        }
    };
    match param {
        Param::Name { .. } => {
            let text = one_word(spec, key, value)?;
            before(words);
            words.push(text);
        }
        // An assistant names a slide by its number alone, as it is told.
        Param::Number { unit: Unit::Slide, .. }
            if giver != Giver::Assistant && value.as_str().is_some_and(|text| id_typed(text).is_some()) =>
        {
            let text = one_word(spec, key, value)?;
            before(words);
            words.push(text);
        }
        Param::Number { min, max, .. } => {
            let number = number_of(value)
                .filter(|number| (min..=max).contains(number))
                .ok_or_else(|| number_refused(spec, key, min, max))?;
            before(words);
            words.push(number_word(number));
        }
        Param::Choice { values, .. } => {
            let choice = chosen(value, values).ok_or_else(|| choice_refused(spec, key, values))?;
            before(words);
            words.push(choice.to_owned());
        }
        Param::Words { most, .. } => {
            let given: Vec<String> = match value {
                Value::Array(items) => items.iter().map(|item| one_word(spec, key, item)).collect::<Result<_, _>>()?,
                other => vec![one_word(spec, key, other)?],
            };
            if given.is_empty() || given.len() > most {
                let most = if most == usize::MAX { MOST_WORDS } else { most };
                return Err(Refused::new(
                    Code::Usage,
                    Some(key),
                    tf(
                        "control.structured.words",
                        "{cmd}'s {param} is words: one string, or a list of at most {most}.",
                        &[("cmd", spec.id), ("param", key), ("most", &most.to_string())],
                    ),
                ));
            }
            before(words);
            words.extend(given);
        }
        Param::Flag { word } => match value {
            Value::Bool(true) => words.push(word.to_owned()),
            Value::Bool(false) if optional || word == YES => {}
            Value::Bool(false) => return Err(missing(spec, key)),
            _ => {
                return Err(Refused::new(
                    Code::Usage,
                    Some(key),
                    tf(
                        "control.structured.flag",
                        "{cmd}'s {param} is true or false.",
                        &[("cmd", spec.id), ("param", key)],
                    ),
                ));
            }
        },
        Param::Settings { keys } => {
            let Value::Object(settings) = value else {
                return Err(Refused::new(
                    Code::Usage,
                    Some("settings"),
                    tf(
                        "control.structured.settings",
                        "{cmd}'s settings are an object of keys and values.",
                        &[("cmd", spec.id)],
                    ),
                ));
            };
            settings_words(spec, keys, settings, words)?;
        }
        // Files and secrets stay at the computer: never put in a page's or an assistant's words.
        Param::File { .. } | Param::Secret { .. } if giver != Giver::Computer => {
            let code = if giver == Giver::Assistant { Code::RefusedAssistant } else { Code::RefusedHere };
            return Err(Refused::new(
                code,
                Some(key),
                tf(
                    "control.structured.at_computer",
                    "{cmd}'s {param} is a file or a secret: only the computer's own user gives it.",
                    &[("cmd", spec.id), ("param", key)],
                ),
            ));
        }
        Param::File { .. } => {
            let text = one_word(spec, key, value)?;
            before(words);
            words.push(text);
        }
        // A secret may be any words but none.
        Param::Secret { .. } => match value {
            Value::String(text) if !text.is_empty() => words.push(text.clone()),
            _ => return Err(word_refused(spec, key)),
        },
        Param::Optional(_) | Param::AfterKey(_) => {}
    }
    Ok(())
}

/// Whether a key may be a setting of a row whose settings are open (`object set … KEY=VALUE`):
/// a word of letters, digits, `_`, `-` and `.`, as a setting's key is written.
fn plausible_setting(key: &str) -> bool {
    (1..=40).contains(&key.len())
        && !key.starts_with('-')
        && key.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// Settings given as an object, as `key=value` words: in the row's order of its keys, or, where
/// its settings are open, in the order of the keys' names.
fn settings_words(
    spec: &Spec,
    keys: &[Key],
    settings: &Map<String, Value>,
    words: &mut Vec<String>,
) -> Result<(), Refused> {
    let unknown = |key: &str| {
        Refused::new(
            Code::Usage,
            Some(key),
            tf(
                "control.structured.setting",
                "{cmd} has no setting {param}.",
                &[("cmd", spec.id), ("param", &shown(key))],
            ),
        )
    };
    if keys.is_empty() {
        // An object has no order, so the words get one the handler reads: a text box's Shows
        // row first, as its link's own rows (`timer_format`, … in `objects::LINK_KEYS`) are for
        // what it shows; then by key, so a key comes before its longer forms (`build_in` before
        // `build_in_seconds`, which needs its effect chosen first).
        let mut given: Vec<(&String, &Value)> = settings.iter().filter(|(_, value)| !value.is_null()).collect();
        given.sort_by(|(one, _), (two, _)| (one.as_str() != "shows", one).cmp(&(two.as_str() != "shows", two)));
        for (key, value) in given {
            if !plausible_setting(key) {
                return Err(unknown(key));
            }
            let text = match value {
                Value::Bool(on) => (if *on { "on" } else { "off" }).to_owned(),
                other => one_word(spec, key, other)?,
            };
            words.push(format!("{key}={text}"));
        }
        return Ok(());
    }
    if let Some(key) = settings.keys().find(|key| !keys.iter().any(|known| known.key == key.as_str())) {
        return Err(unknown(key));
    }
    for known in keys {
        let Some(value) = settings.get(known.key).filter(|value| !value.is_null()) else { continue };
        let (inner, _, _) = unwrapped(&known.value);
        let text = match inner {
            Param::Choice { values, .. } => match value {
                Value::Bool(on) if values.contains(&"on") && values.contains(&"off") => {
                    (if *on { "on" } else { "off" }).to_owned()
                }
                other => chosen(other, values).ok_or_else(|| choice_refused(spec, known.key, values))?.to_owned(),
            },
            Param::Number { min, max, .. } => number_word(
                number_of(value)
                    .filter(|number| (min..=max).contains(number))
                    .ok_or_else(|| number_refused(spec, known.key, min, max))?,
            ),
            _ => one_word(spec, known.key, value)?,
        };
        words.push(format!("{}={text}", known.key));
    }
    Ok(())
}

/// Typed words read back into the structured form's params: what [`words_of`] takes to make them
/// again. `Err` says why they don't fit the row's params (for a test, and to leave a dry run's
/// params out).
pub fn params_of(spec: &Spec, words: &[String]) -> Result<Map<String, Value>, String> {
    let fixed = spec.words.len();
    if words.len() < fixed || !spec.words.iter().zip(words).all(|(word, typed)| typed.eq_ignore_ascii_case(word)) {
        return Err(format!("the words don't start with {}'s", spec.id));
    }
    let rest = &words[fixed..];
    let mut taken = vec![false; rest.len()];
    let mut out = Map::new();
    // Each param: what it is, whether it may be left out, and whether it is typed after its key.
    let params: Vec<(Param, bool, bool)> =
        spec.params.iter().map(|param| (unwrapped(param).0, unwrapped(param).1, typed_after_key(param))).collect();
    // The words a keyed list of words ends at: another param's key, or a flag.
    let marks: Vec<&str> = params
        .iter()
        .filter(|(param, _, after)| *after || matches!(param, Param::Flag { .. }))
        .map(|(param, _, _)| key_of(param))
        .collect();
    let settings_keys = params.iter().find_map(|(param, _, _)| match param {
        Param::Settings { keys } => Some(*keys),
        _ => None,
    });
    let is_setting = |word: &str| {
        settings_keys.is_some_and(|keys| {
            word.split_once('=').is_some_and(|(key, _)| {
                if keys.is_empty() { plausible_setting(key) } else { keys.iter().any(|known| known.key == key) }
            })
        })
    };
    // Flags, wherever they are.
    for (param, optional, _) in &params {
        let Param::Flag { word } = param else { continue };
        match (0..rest.len()).find(|at| !taken[*at] && rest[*at] == *word) {
            Some(at) => {
                taken[at] = true;
                out.insert((*word).to_owned(), Value::Bool(true));
            }
            None if *optional => {}
            None => return Err(format!("no {word}")),
        }
    }
    // Params typed after their key, wherever they are.
    for (param, optional, after) in &params {
        if !after {
            continue;
        }
        let key = key_of(param);
        let Some(at) = (0..rest.len()).find(|at| !taken[*at] && rest[*at].eq_ignore_ascii_case(key)) else {
            if *optional {
                continue;
            }
            return Err(format!("no {key}"));
        };
        taken[at] = true;
        let most = match param {
            Param::Words { most, .. } => *most,
            _ => 1,
        };
        let mut values = Vec::new();
        let mut next = at + 1;
        while next < rest.len()
            && !taken[next]
            && values.len() < most
            && (values.is_empty() || !(marks.contains(&rest[next].as_str()) || is_setting(&rest[next])))
        {
            values.push(next);
            next += 1;
        }
        if values.is_empty() {
            return Err(format!("{key} has no value"));
        }
        for at in &values {
            taken[*at] = true;
        }
        let given: Vec<&String> = values.iter().map(|at| &rest[*at]).collect();
        out.insert(key.to_owned(), value_of(param, &given)?);
    }
    // Settings, wherever they are.
    if let Some((Param::Settings { keys }, optional, _)) =
        params.iter().find(|(param, _, _)| matches!(param, Param::Settings { .. }))
    {
        let mut settings = Map::new();
        for at in 0..rest.len() {
            if taken[at] || !is_setting(&rest[at]) {
                continue;
            }
            let (key, value) = rest[at].split_once('=').unwrap_or_default();
            let value = match keys.iter().find(|known| known.key == key) {
                Some(known) => match unwrapped(&known.value).0 {
                    Param::Number { min, max, .. } => match value.trim().parse::<f64>() {
                        Ok(number) if number.is_finite() && (min..=max).contains(&number) => number_value(number),
                        _ => return Err(format!("{key}={value} isn't a number from {min} to {max}")),
                    },
                    Param::Choice { values, .. } => match chosen(&json!(value), values) {
                        Some(choice) => json!(choice),
                        None => return Err(format!("{key}={value} isn't one of {values:?}")),
                    },
                    _ => json!(value),
                },
                None => json!(value),
            };
            taken[at] = true;
            settings.insert(key.to_owned(), value);
        }
        if settings.is_empty() && !optional {
            return Err("no settings".to_owned());
        }
        if !settings.is_empty() {
            out.insert("settings".to_owned(), Value::Object(settings));
        }
    }
    // What is left, in order, for the params typed alone. A row that takes only flags (or nothing)
    // takes the words of its own examples too, as their longer way of saying the same
    // (`canva status`, `song reload all`), as `resolve` does.
    let aliases = said_longer(spec);
    let left: Vec<&String> = (0..rest.len())
        .filter(|at| !taken[*at])
        .map(|at| &rest[at])
        .filter(|word| !aliases.iter().any(|alias| alias.eq_ignore_ascii_case(word)))
        .collect();
    let alone: Vec<(Param, bool)> = params
        .iter()
        .filter(|(param, _, after)| !after && !matches!(param, Param::Flag { .. } | Param::Settings { .. }))
        .map(|(param, optional, _)| (*param, *optional))
        .collect();
    fill(&alone, &left, &mut out)?;
    Ok(out)
}

/// The words a row that takes only flags (or nothing) takes beside them: those of its examples,
/// a longer way of saying the same (`canva status`, `deck list`, `song reload all`).
pub(crate) fn said_longer(spec: &Spec) -> Vec<String> {
    if !spec.params.iter().all(|param| matches!(unwrapped(param).0, Param::Flag { .. })) {
        return Vec::new();
    }
    let flags: Vec<&str> = spec.params.iter().map(key_of).collect();
    let mut words: Vec<String> = spec
        .examples
        .iter()
        .flat_map(|example| example.split_whitespace().skip(spec.words.len()))
        .filter(|word| !flags.contains(word))
        .map(str::to_lowercase)
        .collect();
    words.sort();
    words.dedup();
    words
}

/// The words typed alone, given to their params in order: each takes its word, or a list as many
/// as it may, trying fewer when what follows can't be read then (`object build prop Welcome Sun in`
/// is a prop's object, not a slide's).
fn fill(alone: &[(Param, bool)], left: &[&String], out: &mut Map<String, Value>) -> Result<(), String> {
    let Some(((param, optional), later)) = alone.split_first() else {
        return if left.is_empty() { Ok(()) } else { Err(format!("words left over: {left:?}")) };
    };
    let key = key_of(param);
    let needed = later.iter().filter(|(_, optional)| !optional).count();
    let room = left.len().saturating_sub(needed);
    let most = match param {
        Param::Words { most, .. } => room.min(*most),
        _ => room.min(1),
    };
    let mut why = format!("no {key}");
    for take in (1..=most).rev() {
        let value = match value_of(param, &left[..take]) {
            Ok(value) => value,
            Err(problem) => {
                why = problem;
                continue;
            }
        };
        let mut tried = out.clone();
        match fill(later, &left[take..], &mut tried) {
            Ok(()) => {
                tried.insert(key.to_owned(), value);
                *out = tried;
                return Ok(());
            }
            Err(problem) => why = problem,
        }
    }
    if *optional {
        return fill(later, left, out).map_err(|problem| if most > 0 { why } else { problem });
    }
    Err(why)
}

/// A param's value, from the words typed for it.
fn value_of(param: &Param, words: &[&String]) -> Result<Value, String> {
    let key = key_of(param);
    let word = words.first().map(|word| word.as_str()).unwrap_or_default();
    match *param {
        Param::Words { most: 1, .. } | Param::Name { .. } | Param::File { .. } | Param::Secret { .. } => {
            Ok(json!(word))
        }
        Param::Words { .. } => Ok(json!(words)),
        Param::Number { unit: Unit::Slide, .. } if id_typed(word).is_some() => Ok(json!(word)),
        Param::Number { min, max, .. } => match word.trim().parse::<f64>() {
            Ok(number) if number.is_finite() && (min..=max).contains(&number) => Ok(number_value(number)),
            _ => Err(format!("{key} {word:?} isn't a number from {min} to {max}")),
        },
        Param::Choice { values, .. } => chosen(&json!(word), values)
            .map(|choice| json!(choice))
            .ok_or_else(|| format!("{key} {word:?} isn't one of {values:?}")),
        Param::Flag { .. } | Param::Settings { .. } | Param::Optional(_) | Param::AfterKey(_) => {
            Err(format!("{key} isn't typed alone"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::resolve::tests::received;

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|word| (*word).to_owned()).collect()
    }

    fn made(cmd: &str, params: Value) -> Result<Vec<String>, Refused> {
        words_of(cmd, Some(&params), Giver::Computer).map(|(_, words)| words)
    }

    /// Examples typed another way than the structured form gives them, each with why: the form
    /// gives the same by key.
    const TYPED_ONLY: &[(&str, &str)] = &[(
        "source add --json '{\"name\":\"feed\",\"kind\":\"fetch\",\"address\":\"https://example.org/total.json\"}'",
        "a source's settings as one object: a second way to type what the form gives by key",
    )];

    /// Typed words → their params → the structured form → the same words and the same row, for
    /// every example of every row: what `sp help --json` says each takes is what is taken.
    #[test]
    fn every_example_goes_to_the_structured_form_and_back() {
        let mut wrong = Vec::new();
        let mut count = 0;
        for spec in CATALOG {
            for example in spec.examples {
                if TYPED_ONLY.iter().any(|(typed, _)| typed == example) {
                    continue;
                }
                count += 1;
                let typed = received(spec, example);
                let params = match params_of(spec, &typed) {
                    Ok(params) => params,
                    Err(why) => {
                        wrong.push(format!("{} \u{201c}{example}\u{201d}: {why}", spec.id));
                        continue;
                    }
                };
                // A name or words typed alone that start with their own key's word are typed
                // after their key, and the row doesn't mark them so (a choice may be its key).
                let named = |param: &&Param| matches!(unwrapped(param).0, Param::Name { .. } | Param::Words { .. });
                for param in spec.params.iter().filter(|param| !typed_after_key(param)).filter(named) {
                    let key = key_of(param);
                    let first = match params.get(key) {
                        Some(Value::String(word)) => Some(word.clone()),
                        Some(Value::Array(words)) => words.first().and_then(Value::as_str).map(str::to_owned),
                        _ => None,
                    };
                    if !key.starts_with('-') && first.is_some_and(|first| first.eq_ignore_ascii_case(key)) {
                        wrong.push(format!("{} \u{201c}{example}\u{201d}: {key} is typed after its key", spec.id));
                    }
                }
                let form = Value::Object(params.clone());
                match words_of(spec.id, Some(&form), Giver::Computer) {
                    Ok((row, again)) => {
                        // The same words, options and settings perhaps in another order, less
                        // a longer way of saying the same that the row takes (`canva status`).
                        let longer = said_longer(spec);
                        let mut one: Vec<String> = typed
                            .iter()
                            .skip(spec.words.len())
                            .filter(|word| !longer.contains(&word.to_lowercase()))
                            .cloned()
                            .collect();
                        let mut two: Vec<String> = again.iter().skip(spec.words.len()).cloned().collect();
                        // Only settings (an object has no order) and options with their values
                        // (read wherever they are) may come in another order than typed.
                        if fixed_order(spec, &one) != fixed_order(spec, &two) {
                            wrong.push(format!(
                                "{} \u{201c}{example}\u{201d}: made in another order: {again:?}",
                                spec.id
                            ));
                        }
                        one.sort();
                        two.sort();
                        if row.id != spec.id || one != two {
                            wrong.push(format!("{} \u{201c}{example}\u{201d}: {form} made {again:?}", spec.id));
                        } else if params_of(spec, &again).as_ref() != Ok(&params) {
                            wrong
                                .push(format!("{} \u{201c}{example}\u{201d}: {again:?} reads back otherwise", spec.id));
                        }
                    }
                    Err(refused) => {
                        wrong.push(format!("{} \u{201c}{example}\u{201d}: {form} refused: {}", spec.id, refused.text))
                    }
                }
            }
        }
        assert!(count > 600, "{count} examples");
        assert!(wrong.is_empty(), "{} of {count} examples don't go there and back:\n{}", wrong.len(), wrong.join("\n"));
        // Each example kept out is still an example.
        for (typed, _) in TYPED_ONLY {
            assert!(CATALOG.iter().any(|spec| spec.examples.contains(typed)), "{typed}");
        }
    }

    /// A row's words less its settings and its options with their values, which its handler
    /// reads wherever they are: what must come in the order typed.
    fn fixed_order(spec: &Spec, words: &[String]) -> Vec<String> {
        let option = |word: &str| {
            spec.params.iter().any(|param| {
                !matches!(unwrapped(param).0, Param::Flag { .. } | Param::Settings { .. })
                    && key_of(param).starts_with("--")
                    && key_of(param) == word
            })
        };
        let settings = spec.params.iter().any(|param| matches!(unwrapped(param).0, Param::Settings { .. }));
        let mut kept = Vec::new();
        let mut words = words.iter();
        while let Some(word) = words.next() {
            if option(word) {
                words.next();
            } else if !(settings && word.split_once('=').is_some_and(|(key, _)| plausible_setting(key))) {
                kept.push(word.clone());
            }
        }
        kept
    }

    /// A playlist's place comes just after the playlist, where the handler reads it
    /// (`--playlist Sunday at 2`).
    #[test]
    fn a_place_in_a_playlist_comes_after_the_playlist() {
        for (id, form) in [
            ("song.import-into", json!({"files": "hymns.txt", "--playlist": "Sunday", "at": 2, "--name": "Hymns"})),
            ("song.new-into", json!({"title": "Morning", "--words": "Wake up", "--playlist": "Sunday", "at": 2})),
            ("song.duplicate", json!({"song": "Amazing Grace", "as": "Copy", "--playlist": "Sunday", "at": 2})),
        ] {
            let (_, words) = words_of(id, Some(&form), Giver::Computer).expect(id);
            let at = words.iter().position(|word| word == "--playlist").expect(id);
            assert_eq!(words[at..at + 4], ["--playlist", "Sunday", "at", "2"], "{id}: {words:?}");
        }
    }

    /// Settings come in an order their handler reads: a text box's Shows row before its link's
    /// own rows, and a build's effect before its seconds.
    #[test]
    fn settings_come_in_an_order_their_handler_reads() {
        let form = json!({
            "target": ["prop", "Welcome Bar"], "object": "Title",
            "settings": {"timer_format": "ms", "build_in_seconds": 2, "shows": "Countdown", "build_in": "dissolve"}
        });
        let (_, words) = words_of("object.set", Some(&form), Giver::Computer).expect("made");
        let at = |setting: &str| words.iter().position(|word| word.starts_with(setting)).expect(setting);
        assert!(at("shows=") < at("timer_format="), "{words:?}");
        assert!(at("build_in=") < at("build_in_seconds="), "{words:?}");
    }

    /// `sp help --json` (and so `describe_command`) gives each param the key the structured form
    /// takes it by, once in each row.
    #[test]
    fn help_gives_each_param_the_key_it_is_taken_by() {
        for spec in CATALOG {
            let described = crate::commands::render::row(spec);
            let mut seen = BTreeSet::new();
            for (at, param) in spec.params.iter().enumerate() {
                let key = key_of(param);
                assert_eq!(described["params"][at]["key"], key, "{}: param {at}", spec.id);
                assert!(seen.insert(key), "{}: two params by the key {key}", spec.id);
            }
        }
    }

    #[test]
    fn the_structured_form_is_typed_as_the_rows_words_and_params() {
        assert_eq!(
            made("playlist.go", json!({"item": "2", "slide": 3, "in": "Sunday Morning"})).unwrap(),
            ["playlist", "go", "2", "3", "in", "Sunday Morning"]
        );
        assert_eq!(made("go", json!({"song": "Amazing Grace"})).unwrap(), ["go", "Amazing Grace"]);
        assert_eq!(words_of("next", None, Giver::Page).unwrap().1, ["next"]);
        assert_eq!(
            made("video.seek", json!({"seconds": 30, "--layer": "announcements"})).unwrap(),
            ["video", "seek", "30", "--layer", "announcements"]
        );
        assert_eq!(made("video.mute", json!({"on": "OFF"})).unwrap(), ["video", "mute", "off"]);
        assert_eq!(
            made("bible", json!({"reference": "John 3:16", "--show": true})).unwrap(),
            ["bible", "John 3:16", "--show"]
        );
        assert_eq!(
            made(
                "bible",
                json!({"reference": "John 3:16", "--show": true, "--expect": "JOH.3.16-3.16/kjv:english/verse"})
            )
            .unwrap(),
            ["bible", "John 3:16", "--show", "--expect", "JOH.3.16-3.16/kjv:english/verse"]
        );
        // An option is typed only when given: one the row needs is missing, and `--yes` is left
        // out, so the command asks for it as typed words without it do. A word of the row's
        // shape that isn't an option is one of its words.
        assert_eq!(
            made("slides.full", json!({"song": "River", "--full": true})).unwrap(),
            ["slides", "River", "--full"]
        );
        for form in [json!({"song": "River"}), json!({"song": "River", "--full": false})] {
            let refused = made("slides.full", form).unwrap_err();
            assert_eq!((refused.code, refused.param.as_deref()), (Code::Usage, Some("--full")));
        }
        for form in [json!({"song": "River"}), json!({"song": "River", "--yes": false})] {
            assert_eq!(made("song.delete", form).unwrap(), ["song", "delete", "River"]);
        }
        assert_eq!(
            made("song.delete", json!({"song": "River", "--yes": true})).unwrap(),
            ["song", "delete", "River", "--yes"]
        );
        assert_eq!(made("mixer.follow-off", json!({"input": 1})).unwrap(), ["mixer", "follow", "1", "off"]);
        assert_eq!(
            made("screen.set", json!({"screen": "Main", "settings": {"name": "Front", "on": false}})).unwrap(),
            ["screen", "set", "Main", "name=Front", "on=off"]
        );
    }

    /// What the structured form refuses, each with its code and the param it names.
    #[test]
    fn a_wrong_form_is_refused_with_its_code_naming_the_param() {
        let refused = |cmd: &str, params: Value| made(cmd, params).unwrap_err();
        let said = |refusal: &Refused| (refusal.code, refusal.param.clone());
        let unknown = refused("no.such.row", json!({}));
        assert_eq!(said(&unknown), (Code::UnknownCommand, Some("cmd".to_owned())));
        assert!(refused("playlist.nope", json!({})).text.contains("playlist.go"), "the ids that start the same");
        let not_object = words_of("go", Some(&json!(["Amazing Grace"])), Giver::Computer).unwrap_err();
        assert_eq!(said(&not_object), (Code::BadRequest, Some("params".to_owned())));
        assert_eq!(said(&refused("go", json!({}))), (Code::Usage, Some("song".to_owned())));
        assert_eq!(
            said(&refused("go", json!({"song": "x", "colour": "red"}))),
            (Code::Usage, Some("colour".to_owned()))
        );
        assert_eq!(said(&refused("go", json!({"song": "x", "slide": "two"}))), (Code::Usage, Some("slide".to_owned())));
        assert_eq!(said(&refused("go", json!({"song": "x", "slide": 0}))), (Code::Usage, Some("slide".to_owned())));
        // A slide's id where it takes one, whole or its start; nothing that only looks like one.
        let id = "#5e3ef509-315c-4805-bd8c-66638fb8308c";
        assert_eq!(made("go", json!({"song": "x", "slide": id})).unwrap(), ["go", "x", id]);
        let assistants = words_of("go", Some(&json!({"song": "x", "slide": id})), Giver::Assistant).unwrap_err();
        assert_eq!(said(&assistants), (Code::Usage, Some("slide".to_owned())));
        assert_eq!(
            made("go.aim", json!({"--aim": "2", "slide": "#5e3ef509"})).unwrap(),
            ["go", "--aim", "2", "#5e3ef509"]
        );
        assert_eq!(
            said(&refused("go", json!({"song": "x", "slide": "#two"}))),
            (Code::Usage, Some("slide".to_owned()))
        );
        assert_eq!(
            said(&refused("playlist.go", json!({"item": "2", "slide": id}))),
            (Code::Usage, Some("slide".to_owned()))
        );
        assert_eq!(said(&refused("go", json!({"song": true}))), (Code::Usage, Some("song".to_owned())));
        assert_eq!(said(&refused("go", json!({"song": ""}))), (Code::Usage, Some("song".to_owned())));
        // A name can never be read as an option.
        assert_eq!(said(&refused("go", json!({"song": "--words"}))), (Code::Usage, Some("song".to_owned())));
        assert_eq!(said(&refused("video.mute", json!({"on": "loud"}))), (Code::Usage, Some("on".to_owned())));
        assert_eq!(
            said(&refused("bible", json!({"reference": "John 3:16", "--show": "yes"}))),
            (Code::Usage, Some("--show".to_owned()))
        );
        assert_eq!(
            said(&refused("screen.set", json!({"screen": "Main", "settings": "name=Front"}))),
            (Code::Usage, Some("settings".to_owned()))
        );
        assert_eq!(
            said(&refused("screen.set", json!({"screen": "Main", "settings": {"password": "x"}}))),
            (Code::Usage, Some("password".to_owned()))
        );
        assert_eq!(
            said(&refused("screen.set", json!({"screen": "Main", "settings": {"keyer": "sideways"}}))),
            (Code::Usage, Some("keyer".to_owned()))
        );
        // The mark goes only with --show.
        let alone = refused("bible", json!({"reference": "John 3:16", "--expect": "JOH.3.16-3.16/kjv:english/verse"}));
        assert_eq!(said(&alone), (Code::Usage, None));
        // Params that make another shape's words: that shape is named, as its own id.
        let other = refused("screen.set", json!({"screen": "Main", "settings": {"output": "ndi:Band"}}));
        assert_eq!(said(&other), (Code::Usage, None));
        assert!(other.text.contains("screen.set-ndi"), "{}", other.text);
        // Too many words, however they are given.
        let many: Vec<String> = (0..70).map(|n| format!("song{n}")).collect();
        assert_eq!(refused("library.add", json!({"songs": many, "to": "Hymns"})).code, Code::BadRequest);
        assert!(within_limits(&words(&["go", "a\0b"])).is_err());
    }

    /// The checks that keep a row with a file or a secret at the computer look through
    /// `Optional` only (`mcp::policy`, `control`): no file or secret is typed after a key.
    #[test]
    fn no_file_or_secret_is_marked_typed_after_its_key() {
        fn inside(param: &Param, after: bool) -> bool {
            match param {
                Param::File { .. } | Param::Secret { .. } => after,
                Param::Optional(inner) => inside(inner, after),
                Param::AfterKey(inner) => inside(inner, true),
                _ => false,
            }
        }
        for spec in CATALOG {
            assert!(!spec.params.iter().any(|param| inside(param, false)), "{}", spec.id);
        }
    }

    /// A file or a secret is the computer's own user's: refused to a page and an assistant before
    /// it is put in any words, and never said back.
    #[test]
    fn a_file_or_a_secret_is_only_the_computers() {
        let (spec, _) = words_of("remote.password", Some(&json!({"password": "hunter2"})), Giver::Computer).unwrap();
        assert_eq!(spec.id, "remote.password");
        for (giver, code) in [(Giver::Page, Code::RefusedHere), (Giver::Assistant, Code::RefusedAssistant)] {
            let refused = words_of("remote.password", Some(&json!({"password": "hunter2"})), giver).unwrap_err();
            assert_eq!((refused.code, refused.param.as_deref()), (code, Some("password")));
            assert!(!refused.text.contains("hunter2"), "{}", refused.text);
            let file = words_of("song.text-file", Some(&json!({"song": "River", "file": "/tmp/x.txt"})), giver);
            assert_eq!(file.map_err(|refused| refused.code).err(), Some(code));
        }
    }

    /// Typed words are read back into params by key: options and flags wherever they are,
    /// settings by their keys, and the rest in order.
    #[test]
    fn typed_words_are_read_back_into_params() {
        let read = |id: &str, typed: &[&str]| params_of(by_id(id).unwrap(), &words(typed)).map(Value::Object);
        assert_eq!(
            read("playlist.go", &["playlist", "go", "2", "3", "in", "Sunday"]).unwrap(),
            json!({"item": "2", "slide": 3, "in": "Sunday"})
        );
        assert_eq!(read("playlist.go", &["playlist", "go", "2"]).unwrap(), json!({"item": "2"}));
        assert_eq!(
            read("video.seek", &["video", "seek", "30", "--layer", "announcements"]).unwrap(),
            json!({"seconds": 30, "--layer": "announcements"})
        );
        assert_eq!(
            read("screen.set", &["screen", "set", "Main", "keyer=external", "name=Front"]).unwrap(),
            json!({"screen": "Main", "settings": {"keyer": "external", "name": "Front"}})
        );
        assert_eq!(read("go", &["go", "River", "#5e3ef509"]).unwrap(), json!({"song": "River", "slide": "#5e3ef509"}));
        assert!(read("go", &["go", "River", "#two"]).is_err(), "no id");
        assert!(read("go", &["go"]).is_err(), "a song is needed");
        assert!(read("playlist.go", &["playlist", "go", "2", "3", "4", "in", "x"]).is_err(), "a word too many");
        assert!(read("go", &["status"]).is_err(), "another row's words");
    }
}
