//! The meta-tools, made from the command catalog (`commands::catalog`), so an assistant can reach
//! every command the person allows without a tool written for each: `list_commands`,
//! `describe_command` and `run_command`.
//!
//! None of them decides what an assistant may do. The app does, with the policy every other
//! tool meets (`mcp::policy`, checked in `App::mcp_control`), and it logs what it refuses.
//!
//! - `list_commands` and `describe_command` say what that policy opens at the level the person
//!   chose. The app says the level (its answer to `status`, checked and never carried out), and
//!   each row's examples are put to `policy::decide` at that level, with a yes and without. What
//!   they say is a guide; the app decides again when a command is sent.
//! - `run_command` sends a command that reads or makes something as it is, never marked as
//!   answered yes, so the app refuses whatever needs a yes. A change to the screens or a removal
//!   goes through the tool that asks about it, as that tool ([`curated`]): its plan finds exactly
//!   what is named, words the question from what the app found, ties the yes to it, and carries
//!   out its own commands, never the assistant's words. A command no tool asks about (today
//!   `mixer mute|unmute`) is asked about as typed ([`plan_as_typed`]), with each word it names
//!   quoted, and the yes tied to exactly those words.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use super::{Answer, App, Args, Plan, Tool, bad, find, note, optional_word, quoted_name, seen_of, word};
use crate::commands::catalog::{Access, CATALOG, Param, Reach, Spec, Undo};
use crate::commands::codes::Code;
use crate::control::McpCall;
use crate::mcp::policy::{self, Kind, Switches};

/// The most words a command given to `run_command` may have, and the most bytes in all of them.
const MOST_WORDS: usize = 64;
const MOST_BYTES: usize = 64 * 1024;

/// A command typed as one line, split into its words as the catalog's examples are written: at
/// spaces, with a name that has spaces kept whole in double or single quotes.
pub(crate) fn split_line(line: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote: Option<char> = None;
    let mut started = false;
    for c in line.chars() {
        match quote {
            Some(open) if c == open => quote = None,
            Some(_) => word.push(c),
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                started = true;
            }
            None if c.is_whitespace() => {
                if std::mem::take(&mut started) {
                    words.push(std::mem::take(&mut word));
                }
            }
            None => {
                word.push(c);
                started = true;
            }
        }
    }
    if quote.is_some() {
        return Err("A quotation mark in command isn't closed: give the words as a list (words) instead.".to_owned());
    }
    if started {
        words.push(word);
    }
    Ok(words)
}

/// The command `run_command` was given, as its words: `words`, `command` (one line), or `id` with
/// `params` (the structured form), exactly one of them.
pub fn command_words(args: &Args) -> Result<Vec<String>, String> {
    const KEYS: [&str; 4] = ["words", "command", "id", "params"];
    if let Some(key) = args.keys().find(|key| !KEYS.contains(&key.as_str())) {
        return Err(bad(format!("run_command takes words, command, or id and params, not {}.", quoted_name(key, 40))));
    }
    let given: Vec<&str> =
        KEYS[..3].iter().copied().filter(|key| args.get(*key).is_some_and(|value| !value.is_null())).collect();
    if args.get("params").is_some_and(|value| !value.is_null()) && given != ["id"] {
        return Err(bad("params go with id.".to_owned()));
    }
    let words = match given.as_slice() {
        ["words"] => match &args["words"] {
            Value::Array(items) => items
                .iter()
                .map(|item| {
                    item.as_str().map(str::to_owned).ok_or_else(|| bad("Each of words is a string.".to_owned()))
                })
                .collect::<Result<Vec<_>, _>>()?,
            _ => return Err(bad("words is a list of the command's words.".to_owned())),
        },
        ["command"] => {
            let line = args["command"].as_str().ok_or_else(|| bad("command is one line of words.".to_owned()))?;
            split_line(line).map_err(bad)?
        }
        ["id"] => {
            let id = args["id"].as_str().ok_or_else(|| bad("id is a command's id, such as playlist.go.".to_owned()))?;
            let params = match args.get("params") {
                None | Some(Value::Null) => Map::new(),
                Some(Value::Object(params)) => params.clone(),
                Some(_) => return Err(bad("params is an object of the command's params by key.".to_owned())),
            };
            structured(row(id)?, &params)?
        }
        [] => return Err(bad("Give the command: words, command, or id with params.".to_owned())),
        _ => return Err(bad("Give one of words, command, or id, not more.".to_owned())),
    };
    if words.first().is_none_or(|first| first.trim().is_empty()) {
        return Err(bad("Which command? Give its words.".to_owned()));
    }
    if words.len() > MOST_WORDS {
        return Err(bad(format!("A command has at most {MOST_WORDS} words.")));
    }
    if words.iter().map(String::len).sum::<usize>() > MOST_BYTES {
        return Err(bad("That command is too long: at most 64 KB of words.".to_owned()));
    }
    if words.iter().any(|word| word.contains('\0')) {
        return Err(bad("A command's words can't hold a NUL character.".to_owned()));
    }
    Ok(words)
}

/// The row with that id.
fn row(id: &str) -> Result<&'static Spec, String> {
    let id = id.trim();
    CATALOG.iter().find(|spec| spec.id == id).ok_or_else(|| {
        let first = id.split('.').next().unwrap_or_default();
        let near: Vec<&str> = CATALOG
            .iter()
            .filter(|spec| !first.is_empty() && spec.id.split('.').next() == Some(first))
            .map(|spec| spec.id)
            .take(12)
            .collect();
        let more =
            if near.is_empty() { String::new() } else { format!(" Ids that start the same: {}.", near.join(", ")) };
        bad(format!("No command has the id {}; list_commands gives the ids.{more}", quoted_name(id, 60)))
    })
}

/// The catalog's row a command's words are, as near as its fixed words tell: of the rows whose
/// words it starts with, one with the most; of several, the first. For answers and the log only:
/// nothing is allowed or refused by it.
pub(crate) fn row_for(words: &[String]) -> Option<&'static Spec> {
    let mut best: Option<(&'static Spec, (usize, bool))> = None;
    for spec in CATALOG {
        let starts = spec.words.len() <= words.len()
            && spec.words.iter().zip(words).all(|(fixed, given)| given.trim().eq_ignore_ascii_case(fixed));
        // Rows with the same words told apart by an option they start with (`go --aim`): a row
        // whose first param is one fits only when that option comes next.
        let leading = match spec.params.first() {
            Some(
                Param::Name { key, .. }
                | Param::Number { key, .. }
                | Param::Choice { key, .. }
                | Param::Words { key, .. }
                | Param::File { key, .. }
                | Param::Secret { key, .. },
            ) if key.starts_with("--") => Some(*key),
            Some(Param::Flag { word }) => Some(*word),
            _ => None,
        };
        let fits = leading
            .is_none_or(|key| words.get(spec.words.len()).is_some_and(|next| next.trim().eq_ignore_ascii_case(key)));
        // The most words, then the row its option told apart, then the first.
        let score = (spec.words.len(), leading.is_some());
        if starts && fits && best.is_none_or(|(_, best)| score > best) {
            best = Some((spec, score));
        }
    }
    best.map(|(spec, _)| spec)
}

/// The structured form: a row's words with its params, given by key, as they are typed. The words
/// then go on exactly as typed words do, through the same checks.
fn structured(spec: &Spec, given: &Map<String, Value>) -> Result<Vec<String>, String> {
    let mut words: Vec<String> = spec.words.iter().map(|word| (*word).to_owned()).collect();
    let mut used = BTreeSet::new();
    for param in spec.params {
        let (param, optional) = match *param {
            Param::Optional(inner) => (*inner, true),
            other => (other, false),
        };
        typed(spec, param, optional, given, &mut words, &mut used)?;
    }
    if let Some(key) = given.keys().find(|key| !used.contains(key.as_str())) {
        return Err(bad(format!(
            "{} has no param {}; describe_command gives its params.",
            spec.id,
            quoted_name(key, 40)
        )));
    }
    Ok(words)
}

/// A word given for a name or words: one line, never empty, never a flag.
fn one_word(spec: &Spec, key: &str, value: &Value) -> Result<String, String> {
    let text = match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        _ => return Err(bad(format!("{}'s {key} is words.", spec.id))),
    };
    if text.trim().is_empty() {
        return Err(bad(format!("{}'s {key} is empty.", spec.id)));
    }
    if text.trim_start().starts_with("--") {
        return Err(bad(format!("{}'s {key} can't start with \u{201c}--\u{201d}.", spec.id)));
    }
    Ok(text)
}

fn typed(
    spec: &Spec,
    param: Param,
    optional: bool,
    given: &Map<String, Value>,
    words: &mut Vec<String>,
    used: &mut BTreeSet<String>,
) -> Result<(), String> {
    // A flag is found by its word, with or without its dashes; settings under `settings`.
    let keys: Vec<&str> = match param {
        Param::Name { key, .. }
        | Param::Number { key, .. }
        | Param::Choice { key, .. }
        | Param::File { key, .. }
        | Param::Secret { key }
        | Param::Words { key, .. } => vec![key],
        Param::Flag { word } => vec![word, word.trim_start_matches('-')],
        Param::Settings { .. } => vec!["settings"],
        Param::Optional(_) => vec![],
    };
    let found = keys.iter().find_map(|key| given.get(*key).filter(|value| !value.is_null()).map(|value| (*key, value)));
    let Some((key, value)) = found else {
        return match (optional, param) {
            (true, _) | (_, Param::Flag { .. }) => Ok(()),
            _ => Err(bad(format!("Give {}'s {}.", spec.id, keys.first().copied().unwrap_or("params")))),
        };
    };
    used.insert(key.to_owned());
    // Joining words and options are typed before their value: `in PLAYLIST`, `--layer media`.
    let before = |key: &str| {
        key.starts_with("--") || matches!(key, "to" | "in" | "from" | "at" | "as" | "with" | "after" | "group")
    };
    match param {
        Param::Name { key, .. } => {
            let text = one_word(spec, key, value)?;
            if before(key) {
                words.push(key.to_owned());
            }
            words.push(text);
        }
        Param::Number { key, min, max, .. } => {
            let number = match value {
                Value::Number(number) => number.as_f64(),
                Value::String(text) => text.trim().parse::<f64>().ok(),
                _ => None,
            }
            .filter(|number| number.is_finite() && (min..=max).contains(number))
            .ok_or_else(|| {
                let to = if max == f64::MAX { String::new() } else { format!(" to {max}") };
                bad(format!("{}'s {key} is a number from {min}{to}.", spec.id))
            })?;
            if before(key) {
                words.push(key.to_owned());
            }
            words.push(if number.fract() == 0.0 && number.abs() < 1e15 {
                format!("{}", number as i64)
            } else {
                number.to_string()
            });
        }
        Param::Choice { key, values } => {
            let text = one_word(spec, key, value)?;
            let chosen = values
                .iter()
                .find(|choice| choice.eq_ignore_ascii_case(text.trim()))
                .ok_or_else(|| bad(format!("{}'s {key} is one of {}.", spec.id, values.join(", "))))?;
            if key.starts_with("--") {
                words.push(key.to_owned());
            }
            words.push((*chosen).to_owned());
        }
        Param::Words { key, most } => {
            let given: Vec<String> = match value {
                Value::Array(items) => items.iter().map(|item| one_word(spec, key, item)).collect::<Result<_, _>>()?,
                other => vec![one_word(spec, key, other)?],
            };
            if given.is_empty() || (most != usize::MAX && given.len() > most) {
                return Err(bad(format!("Give {}'s {key} as one string, or a list of at most {most}.", spec.id)));
            }
            if before(key) {
                words.push(key.to_owned());
            }
            words.extend(given);
        }
        Param::Flag { word } => match value {
            Value::Bool(true) => words.push(word.to_owned()),
            Value::Bool(false) => {}
            _ => return Err(bad(format!("{}'s {word} is true or false.", spec.id))),
        },
        Param::Settings { keys } => {
            let Value::Object(settings) = value else {
                return Err(bad(format!("{}'s settings are an object, such as {{\"name\": \"Front\"}}.", spec.id)));
            };
            if let Some(unknown) = settings.keys().find(|key| !keys.iter().any(|known| known.key == key.as_str())) {
                return Err(bad(format!("{} has no setting {}.", spec.id, quoted_name(unknown, 40))));
            }
            for known in keys.iter() {
                if let Some(setting) = settings.get(known.key).filter(|value| !value.is_null()) {
                    let text = match setting {
                        Value::Bool(on) => (if *on { "on" } else { "off" }).to_owned(),
                        other => one_word(spec, known.key, other)?,
                    };
                    words.push(format!("{}={text}", known.key));
                }
            }
        }
        // Files and secrets stay at the computer: never put in an assistant's words, nor sent.
        Param::File { .. } | Param::Secret { .. } => {
            let text =
                format!("{} takes a file or a secret, which stay at the computer: never an AI assistant's.", spec.id);
            note(&text, Code::RefusedAssistant, Value::Null);
            return Err(text);
        }
        Param::Optional(_) => {}
    }
    Ok(())
}

/// How `run_command` carries out a command, by what the policy says it is.
pub enum Route {
    /// Sent as it is, never marked as answered yes: it reads or makes something, or the app refuses
    /// it (and logs that it did).
    Now(Vec<String>),
    /// Asked about and carried out by the tool that does it, with these arguments.
    Ask(&'static Tool, Args),
    /// Asked about as typed: no tool does it.
    AsTyped,
}

/// The commands no tool asks about, by their first word, which `run_command` asks about as
/// typed. Any other change to the screens or removal goes through its tool, or not at all.
const ASKED_AS_TYPED: &[&str] = &["mixer"];

/// The way for a command's words. The app decides again in every case: this only chooses
/// whether the person is asked first. A change no tool asks about and not one of
/// [`ASKED_AS_TYPED`] is sent unasked, so the app refuses it (and logs that it did): a form
/// the policy lets by and no tool carries out never gets a question worded only from its words.
pub fn route(words: Vec<String>) -> Route {
    match policy::kind_of(&words) {
        Ok(Kind::Removes | Kind::Live | Kind::SetsUp) => {
            match curated(&words).and_then(|(name, args)| find(name).map(|tool| (tool, args))) {
                Some((tool, args)) => Route::Ask(tool, args),
                None if words.first().is_some_and(|first| ASKED_AS_TYPED.contains(&first.as_str())) => Route::AsTyped,
                None => Route::Now(words),
            }
        }
        _ => Route::Now(words),
    }
}

/// The tool that asks about a change to the screens or a removal, and its arguments, from the
/// command's words, read as the policy reads them (`policy::kind_of`); `None` for a command no
/// tool does.
pub(crate) fn curated(all: &[String]) -> Option<(&'static str, Args)> {
    let (words, rev) = crate::control::playlist_order_words(all);
    let word = |at: usize| words.get(at).map(String::as_str).unwrap_or_default();
    let count = words.len();
    let mut args = Args::new();
    let mut put = |key: &str, value: Value| {
        args.insert(key.to_owned(), value);
    };
    let tool = match (word(0), count) {
        ("next", 1) => "next_slide",
        ("previous", 1) => "previous_slide",
        ("show-picked", 1) => "show_picked",
        ("clear", 2) => {
            put("layer", json!(word(1)));
            "clear_screens"
        }
        ("words", 2) if word(1) == "hide" => "hide_words",
        ("words", 2) if word(1) == "show" => "show_words",
        ("pick", 2) => {
            put("slide", json!(word(1)));
            "pick_slide"
        }
        ("go", 2 | 3) => {
            put("song", json!(word(1)));
            if count == 3 {
                put("slide", json!(word(2)));
            }
            "show_song"
        }
        ("playlist", 5 | 6) if word(1) == "go" && word(count - 2) == "in" => {
            put("item", json!(word(2)));
            if count == 6 {
                put("slide", json!(word(3)));
            }
            put("playlist", json!(word(count - 1)));
            "show_playlist_item"
        }
        ("playlist", 5) if word(1) == "remove" && word(3) == "from" => {
            put("item", json!(word(2)));
            put("playlist", json!(word(4)));
            "remove_from_playlist"
        }
        ("bible", 3) if word(2) == "--show" => {
            put("reference", json!(word(1)));
            "show_bible_passage"
        }
        ("value", 3) if word(1) == "clear" => {
            put("name", json!(word(2)));
            "clear_live_value"
        }
        ("value", 4..) if word(1) == "set" => {
            put("name", json!(word(2)));
            put("value", json!(words[3..].join(" ")));
            "set_live_value"
        }
        ("message", 3) if word(1) == "show" => {
            put("message", json!(word(2)));
            "show_message"
        }
        ("message", 4) if word(1) == "show" && word(2) == "--text" => {
            put("text", json!(word(3)));
            "show_message"
        }
        ("screen", 4..) if word(1) == "set" => {
            put("screen", json!(word(2)));
            for setting in &words[3..] {
                let (key, value) = setting.split_once('=')?;
                match key {
                    "name" => put("name", json!(value)),
                    "output" if value == "off" => put("off", json!(true)),
                    "rate" => put("rate", json!(value)),
                    "mode" => put("mode", json!(value)),
                    _ => return None,
                }
            }
            "set_screen"
        }
        ("video", _) => {
            let (rest, layer) = match words {
                [rest @ .., flag, layer] if flag == "--layer" => (rest, Some(layer.as_str())),
                all => (all, None),
            };
            let verb = rest.get(1).map(String::as_str).unwrap_or_default();
            let tool = match (verb, rest.len()) {
                ("play" | "pause" | "restart", 2) => {
                    put("action", json!(verb));
                    "control_video"
                }
                ("seek", 3) => {
                    put("action", json!("seek"));
                    put("seconds", json!(rest[2].parse::<f64>().ok()?));
                    "control_video"
                }
                ("mute", 3) => {
                    put("action", json!(if rest[2] == "on" { "mute" } else { "unmute" }));
                    "control_video"
                }
                ("level", 3) if layer.is_none() => {
                    put("level", json!(rest[2].parse::<u64>().ok()?));
                    "set_video_level"
                }
                _ => return None,
            };
            if let Some(layer) = layer {
                put("layer", json!(layer));
            }
            tool
        }
        _ => return None,
    };
    match rev {
        Some(rev) if matches!(tool, "show_playlist_item" | "remove_from_playlist") => {
            args.insert("rev".to_owned(), json!(rev));
        }
        Some(_) => return None,
        None => {}
    }
    Some((tool, args))
}

/// The plan for a command no tool asks about ([`Route::AsTyped`]): the question names it as it
/// will be carried out (its fixed words, then each word it was given quoted, so where one ends
/// is plain), with what its row says it does; the yes is tied to exactly those words.
pub(super) fn plan_as_typed(args: &Args) -> Result<Plan, String> {
    let words = command_words(args)?;
    if !matches!(route(words.clone()), Route::AsTyped) {
        return Err("run_command asks as typed only about a command no tool asks about.".to_owned());
    }
    let spec = row_for(&words);
    let fixed = spec.map_or(1, |spec| spec.words.len()).min(words.len());
    let mut shown: Vec<String> = words[..fixed].iter().map(|word| super::plain_line(word, 40)).collect();
    shown.extend(words[fixed..].iter().map(|word| quoted_name(word, 80)));
    let shown = shown.join(" ");
    let question = match spec.map(|spec| spec.summary.en).filter(|does| !does.is_empty()) {
        Some(does) => format!("Run {shown} in SoftPresenter now? ({does})"),
        None => format!("Run {shown} in SoftPresenter now?"),
    };
    Ok(Plan { question, binding: format!("as-typed|{}", json!(words)), commands: vec![words] })
}

/// Sends a command that needs no yes as it is, never marked as answered yes: the app's answer,
/// with the row it is and its data (`get_status`'s change token left out, as that tool leaves it).
pub fn run_now(tool: &Tool, words: &[String], app: &dyn App) -> Answer {
    if let Err(problem) = as_the_tools_check(words) {
        let answer = Answer::failed(problem);
        super::keep_refused_answer(app, tool.name, words, &answer);
        return answer;
    }
    let call = McpCall { tool: tool.name.to_owned(), ..McpCall::default() };
    let reply = match app.send(words, &call) {
        Ok(reply) => reply,
        Err(problem) => return Answer::failed(problem),
    };
    if !reply.ok {
        return Answer::of_refusal(&reply);
    }
    let mut data = reply.data;
    if words.first().is_some_and(|first| first.trim().eq_ignore_ascii_case("status"))
        && let Some(map) = data.as_object_mut()
    {
        map.remove("token");
        map.remove("state");
    }
    let mut facts = json!({"id": row_for(words).map(|spec| spec.id), "data": data});
    if !reply.warnings.is_empty() {
        facts["warnings"] = json!(reply.warnings.iter().map(|warned| warned.code.as_str()).collect::<Vec<_>>());
    }
    Answer::with(reply.text, facts)
}

/// The fixed words of the row a structured `run_command` names by `id`, for the log of a refusal
/// made before its words were made (a parameter that is a file or a secret): never its values.
pub fn named_row_words(args: &Args) -> Option<Vec<String>> {
    let id = args.get("id").and_then(Value::as_str)?;
    let spec = CATALOG.iter().find(|spec| spec.id == id)?;
    Some(spec.words.iter().map(|word| (*word).to_owned()).collect())
}

/// What the tools that make things check of their words, checked of the same command sent by
/// `run_command`, so it makes nothing they wouldn't. A song is made only by `create_song`, which
/// keeps every slide small enough to be shown whole in the question asked before it goes on the
/// screens (`song new`'s words could hold a slide whose end the question cuts off); a playlist's
/// name and an item's are one line, as `create_playlist` and `add_to_playlist` take them.
pub(crate) fn as_the_tools_check(words: &[String]) -> Result<(), String> {
    let word = |at: usize| words.get(at).map_or("", |word| word.trim());
    let is = |at: usize, of: &str| word(at).eq_ignore_ascii_case(of);
    let line = |at: usize, what: &str, most: usize| {
        let text = word(at);
        if text.chars().any(char::is_control) {
            Err(bad(format!("{what} is one line of words.")))
        } else if text.chars().count() > most {
            Err(bad(format!("{what} is at most {most} characters.")))
        } else {
            Ok(())
        }
    };
    if is(0, "song") && is(1, "new") {
        let why = "run_command doesn't make songs: use create_song, which keeps every slide small enough to be shown whole in the question asked before it goes on the screens.";
        note(why, Code::RefusedAssistant, Value::Null);
        return Err(why.to_owned());
    }
    if is(0, "playlist") && is(1, "new") {
        return line(2, "A playlist's name", 120);
    }
    if is(0, "playlist") && ["add", "header", "media", "placeholder", "passage"].iter().any(|verb| is(1, verb)) {
        line(2, "An item", 200)?;
        return line(4, "A playlist's name", 120);
    }
    Ok(())
}

/// The level the person chose, as the app says it: its answer to `status` checked (never carried
/// out). The app refuses it while assistants are switched off.
fn level(app: &dyn App, tool: &str) -> Result<Switches, String> {
    let call = McpCall { tool: tool.to_owned(), check: true, ..McpCall::default() };
    let reply = app.send(&["status".to_owned()], &call)?;
    if !reply.ok {
        note(&reply.text, reply.code().unwrap_or(Code::Failed), seen_of(&reply));
        return Err(reply.text);
    }
    Ok(Switches { allowed: true, screens: reply.data.get("screens").and_then(Value::as_bool).unwrap_or(false) })
}

/// A form of a row open to assistants at a level: its example, what the policy says it is, and
/// whether the person is asked first.
struct Open {
    example: &'static str,
    kind: Kind,
    asks: bool,
}

/// The forms of a row open at a level: its examples the policy lets by with a yes.
fn open_forms(spec: &Spec, switches: Switches) -> Vec<Open> {
    let yes = McpCall { asked: true, ..McpCall::default() };
    let unasked = McpCall::default();
    spec.examples
        .iter()
        .filter_map(|example| {
            let words = split_line(example).ok()?;
            as_the_tools_check(&words).ok()?;
            let kind = policy::decide(switches, &words, &yes).ok()?;
            let asks = policy::decide(switches, &words, &unasked).is_err();
            Some(Open { example, kind, asks })
        })
        .collect()
}

fn kind_word(kind: Kind) -> &'static str {
    match kind {
        Kind::Reads => "reads",
        Kind::Prepares => "prepares",
        Kind::Removes => "removes",
        Kind::Live => "changes_the_screens",
        Kind::SetsUp => "sets_up_a_screen",
    }
}

fn level_words(switches: Switches) -> (&'static str, &'static str) {
    if switches.screens { ("screens", "Prepare and run the screens") } else { ("prepare", "Prepare") }
}

/// A row's usage, as the help's first line for it gives it.
fn usage(spec: &Spec) -> String {
    crate::commands::render::lines_of(spec.id)
        .next()
        .map(|line| line.usage.lines().map(str::trim).collect::<Vec<_>>().join(" "))
        .unwrap_or_else(|| spec.words.join(" "))
}

/// `list_commands`: the rows open at the level the person chose.
pub(super) fn list_commands(args: &Args, app: &dyn App, tool: &str) -> Result<Answer, String> {
    let query = optional_word(args, "query", 80)?.map(|query| query.to_lowercase());
    let switches = level(app, tool)?;
    let (level, level_name) = level_words(switches);
    let mut lines = Vec::new();
    let mut listed = Vec::new();
    for spec in CATALOG {
        let open = open_forms(spec, switches);
        let Some(first) = open.first() else { continue };
        if let Some(query) = &query {
            let holds = format!("{} {} {}", spec.id, spec.words.join(" "), spec.summary.en).to_lowercase();
            if !query.split_whitespace().all(|part| holds.contains(part)) {
                continue;
            }
        }
        let asks = open.iter().any(|form| form.asks);
        let usage = usage(spec);
        lines.push(format!(
            "  {}: {usage}: {}{}",
            spec.id,
            spec.summary.en,
            if asks { " (SoftPresenter asks the person first)" } else { "" }
        ));
        listed.push(json!({
            "id": spec.id,
            "usage": usage,
            "summary": spec.summary.en,
            "does": kind_word(first.kind),
            "asks_first": asks,
            "forms": open.iter().map(|form| form.example).collect::<Vec<_>>(),
        }));
    }
    let text = if listed.is_empty() {
        format!("No command open to assistants at \u{201c}{level_name}\u{201d} holds those words.")
    } else {
        format!(
            "At \u{201c}{level_name}\u{201d}, SoftPresenter lets assistants use these {} commands, in the forms describe_command gives (it checks each again when run_command sends it):\n{}",
            listed.len(),
            lines.join("\n")
        )
    };
    Ok(Answer::with(text, json!({"level": level, "count": listed.len(), "commands": listed})))
}

fn changes_words(access: Access) -> &'static str {
    match access {
        Access::Read => "Nothing: it only reads.",
        Access::Live => "Only what the screens show, what plays, or what the window shows; nothing kept.",
        Access::Prepare => "It makes something new, or adds to a list.",
        Access::Edit => "Something kept: a song, a slide, a theme, a layout, a timer's settings.",
        Access::Setup => "The screens' setup.",
        Access::Remove => "It deletes something, or takes it out of a list.",
        Access::Configure => "A choice kept between runs: a setting.",
        Access::Secret => "A key, a password or a pairing code.",
        Access::Machine => "The app or the computer themselves.",
    }
}

fn undo_words(undo: Undo) -> &'static str {
    match undo {
        Undo::Undoable => "Undo in SoftPresenter takes it back.",
        Undo::Irreversible => "Nothing takes it back.",
        Undo::Nothing => "Nothing to take back.",
    }
}

fn who_may_words(reach: Reach) -> &'static str {
    match reach {
        Reach::Everyone => "The computer; a page with Control; a device paired to run the show (Buttons).",
        Reach::NotButtons => "The computer, and a page with Control (not Buttons).",
        Reach::Admin => "The computer only, today (later an Admin, and agents given Full control).",
        Reach::Computer => "The computer's own user only: never a page, never an agent.",
    }
}

/// A param as words: its key, what it is, and whether it may be left out.
fn param_words(param: &Param) -> String {
    match *param {
        Param::Optional(inner) => format!("{} (may be left out)", param_words(inner)),
        Param::Name { key, of } => {
            let of = format!("{of:?}").to_lowercase();
            format!("{key}: a {of} by its id, number or name")
        }
        Param::Number { key, min, max, .. } if max == f64::MAX => format!("{key}: a number from {min}"),
        Param::Number { key, min, max, .. } => format!("{key}: a number from {min} to {max}"),
        Param::Choice { key, values } => format!("{key}: one of {}", values.join(", ")),
        Param::Settings { keys } => {
            format!("settings: key=value, of {}", keys.iter().map(|key| key.key).collect::<Vec<_>>().join(", "))
        }
        Param::File { key, .. } => format!("{key}: a file on the computer (never an assistant's)"),
        Param::Secret { key } => format!("{key}: a secret (never an assistant's)"),
        Param::Words { key, most: usize::MAX } => format!("{key}: words"),
        Param::Words { key, most } => format!("{key}: words, at most {most}"),
        Param::Flag { word } => format!("{word}: a flag (true to give it)"),
    }
}

/// `describe_command`: one row in full, with what this assistant may do with it now.
pub(super) fn describe_command(args: &Args, app: &dyn App, tool: &str) -> Result<Answer, String> {
    let spec = row(&word(args, "id", 80)?)?;
    let switches = level(app, tool)?;
    let (_, level_name) = level_words(switches);
    let open = open_forms(spec, switches);
    let with_screens = open_forms(spec, Switches { allowed: true, screens: true });
    let (says, assistants) = match open.first() {
        Some(first) => {
            let asks = open.iter().any(|form| form.asks);
            let forms: Vec<&str> = open.iter().map(|form| form.example).collect();
            (
                format!(
                    "This assistant may use it now, {}, in these forms: {}.",
                    if asks { "and SoftPresenter asks the person first each time" } else { "without asking" },
                    forms.join("; ")
                ),
                json!({"may_now": true, "does": kind_word(first.kind), "asks_first": asks, "forms": forms}),
            )
        }
        None if !with_screens.is_empty() => (
            format!(
                "Not at \u{201c}{level_name}\u{201d}: it needs \u{201c}Prepare and run the screens\u{201d}, chosen in SoftPresenter's Settings › AI assistants, and then the person's yes each time."
            ),
            json!({"may_now": false, "needs": "screens"}),
        ),
        None => {
            let why = spec
                .examples
                .first()
                .and_then(|example| split_line(example).ok())
                .and_then(|words| policy::kind_of(&words).err().or_else(|| as_the_tools_check(&words).err()))
                .unwrap_or_else(|| "Only the forms SoftPresenter opens to assistants are theirs.".to_owned());
            (format!("Not an assistant's: {why}"), json!({"may_now": false, "why_not": why}))
        }
    };
    let mut facts = crate::commands::render::row(spec);
    facts["changes"] = json!(changes_words(spec.access));
    facts["undo_says"] = json!(undo_words(spec.undo));
    facts["who_may"] = json!(who_may_words(spec.reach));
    facts["assistants"] = assistants;
    let params: Vec<String> = spec.params.iter().map(param_words).collect();
    let text = [
        format!("{}: {}", spec.id, spec.summary.en),
        format!("Typed: {}", usage(spec)),
        format!("Params: {}", if params.is_empty() { "none".to_owned() } else { params.join("; ") }),
        format!("Examples: {}", spec.examples.join("; ")),
        format!("Changes: {}", changes_words(spec.access)),
        format!("Undo: {}", undo_words(spec.undo)),
        format!("Who may: {}", who_may_words(spec.reach)),
        says,
    ]
    .join("\n");
    Ok(Answer::with(text, facts))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn a_line_is_split_as_the_catalogs_examples_are_written() {
        assert_eq!(split_line("go \"Amazing Grace\" 2").unwrap(), ["go", "Amazing Grace", "2"]);
        assert_eq!(split_line("  value set-many '{\"a\": 1}' ").unwrap(), ["value", "set-many", "{\"a\": 1}"]);
        assert_eq!(
            split_line("message show --text \"Don't park here\"").unwrap(),
            ["message", "show", "--text", "Don't park here"]
        );
        assert_eq!(split_line("song new \"\"").unwrap(), ["song", "new", ""]);
        assert!(split_line("go \"Amazing").is_err());
        assert!(split_line("").unwrap().is_empty());
    }

    #[test]
    fn the_command_is_given_one_way_only() {
        let args = |value: Value| value.as_object().unwrap().clone();
        assert_eq!(command_words(&args(json!({"words": ["next"]}))).unwrap(), ["next"]);
        assert_eq!(
            command_words(&args(json!({"command": "playlist go 2 in Sunday"}))).unwrap(),
            ["playlist", "go", "2", "in", "Sunday"]
        );
        for wrong in [
            json!({}),
            json!({"words": ["next"], "command": "next"}),
            json!({"command": "next", "params": {}}),
            json!({"words": "next"}),
            json!({"words": [1]}),
            json!({"words": [""]}),
            json!({"words": ["next", "a\0b"]}),
            json!({"line": "next"}),
            json!({"id": "no.such.row"}),
        ] {
            assert!(command_words(&args(wrong.clone())).is_err(), "{wrong}");
        }
        let many: Vec<String> = (0..65).map(|n| n.to_string()).collect();
        assert!(command_words(&args(json!({"words": many}))).is_err());
    }

    #[test]
    fn the_structured_form_is_typed_as_the_rows_words_and_params() {
        let args = |value: Value| value.as_object().unwrap().clone();
        let typed = |value: Value| command_words(&args(value));
        assert_eq!(
            typed(json!({"id": "playlist.go", "params": {"item": "2", "slide": 3, "in": "Sunday Morning"}})).unwrap(),
            ["playlist", "go", "2", "3", "in", "Sunday Morning"]
        );
        assert_eq!(typed(json!({"id": "go", "params": {"song": "Amazing Grace"}})).unwrap(), ["go", "Amazing Grace"]);
        assert_eq!(typed(json!({"id": "next"})).unwrap(), ["next"]);
        assert_eq!(
            typed(json!({"id": "video.seek", "params": {"seconds": 30, "--layer": "announcements"}})).unwrap(),
            ["video", "seek", "30", "--layer", "announcements"]
        );
        assert_eq!(typed(json!({"id": "video.mute", "params": {"on": "off"}})).unwrap(), ["video", "mute", "off"]);
        assert_eq!(
            typed(json!({"id": "bible", "params": {"reference": "John 3:16", "show": true}})).unwrap(),
            ["bible", "John 3:16", "--show"]
        );
        assert_eq!(
            typed(json!({"id": "message.show-text", "params": {"--text": true, "text": "Parking lot full"}})).unwrap(),
            ["message", "show", "--text", "Parking lot full"]
        );
        assert_eq!(
            typed(json!({"id": "screen.set", "params": {"screen": "Main", "settings": {"name": "Front"}}})).unwrap(),
            ["screen", "set", "Main", "name=Front"]
        );
        // A name can never be a flag; a param the row hasn't is refused; one it needs is asked for.
        for wrong in [
            json!({"id": "go", "params": {"song": "--words"}}),
            json!({"id": "go", "params": {"song": "x", "colour": "red"}}),
            json!({"id": "go", "params": {}}),
            json!({"id": "go", "params": {"song": "x", "slide": "two"}}),
            json!({"id": "video.mute", "params": {"on": "loud"}}),
            json!({"id": "screen.set", "params": {"screen": "Main", "settings": {"password": "x"}}}),
        ] {
            assert!(typed(wrong.clone()).is_err(), "{wrong}");
        }
        // A secret or a file is never put in an assistant's words.
        let secret = CATALOG
            .iter()
            .find(|spec| spec.params.iter().any(|param| matches!(param, Param::Secret { .. })))
            .expect("a row with a secret");
        let key = secret
            .params
            .iter()
            .find_map(|param| match param {
                Param::Secret { key } => Some(*key),
                _ => None,
            })
            .unwrap();
        let mut params = Map::new();
        for param in secret.params {
            if let Param::Name { key, .. } | Param::Words { key, .. } = param {
                params.insert((*key).to_owned(), json!("x"));
            }
        }
        params.insert(key.to_owned(), json!("hunter2"));
        let refused = typed(json!({"id": secret.id, "params": params})).unwrap_err();
        assert!(!refused.contains("hunter2"), "{refused}");
    }

    #[test]
    fn a_commands_row_is_the_longest_its_words_start_with() {
        assert_eq!(row_for(&words(&["playlist", "go", "2", "in", "Sunday"])).map(|spec| spec.id), Some("playlist.go"));
        assert_eq!(row_for(&words(&["PLAYLIST"])).map(|spec| spec.id), Some("playlist"));
        assert_eq!(row_for(&words(&["next"])).map(|spec| spec.id), Some("next"));
        assert!(row_for(&words(&["frobnicate"])).is_none());
        assert_eq!(row_for(&words(&["go", "e698", "2"])).map(|spec| spec.id), Some("go"));
        assert_eq!(row_for(&words(&["go", "--aim", "2"])).map(|spec| spec.id), Some("go.aim"));
    }

    /// Every change to the screens and every removal open to assistants has the tool that asks
    /// about it, but those named in `ASKED_AS_TYPED`; and the tool does the same kind of thing.
    #[test]
    fn every_change_an_assistant_may_ask_for_goes_through_its_tool() {
        let mut routed = 0;
        for spec in CATALOG {
            for example in spec.examples {
                let words = split_line(example).unwrap();
                let Ok(kind @ (Kind::Removes | Kind::Live | Kind::SetsUp)) = policy::kind_of(&words) else { continue };
                match route(words.clone()) {
                    Route::Ask(tool, _) => {
                        assert_eq!(tool.need, super::super::Need::Asks, "{example}: {}", tool.name);
                        assert_eq!(tool.screens, kind != Kind::Removes, "{example}: {}", tool.name);
                        routed += 1;
                    }
                    Route::AsTyped => {
                        assert!(ASKED_AS_TYPED.contains(&words[0].as_str()), "{example} has no tool to ask about it");
                    }
                    Route::Now(_) => panic!("{example} would be sent without a yes"),
                }
            }
        }
        assert!(routed >= 20, "{routed}");
        // Read as the policy reads them.
        let (tool, args) = curated(&words(&["playlist", "go", "x", "2", "in", "Sunday", "--rev", "0123456789abcdef"]))
            .expect("a tool");
        assert_eq!(tool, "show_playlist_item");
        assert_eq!(
            Value::Object(args),
            json!({"item": "x", "slide": "2", "playlist": "Sunday", "rev": "0123456789abcdef"})
        );
        let (tool, args) = curated(&words(&["screen", "set", "NDI", "rate=30"])).unwrap();
        assert_eq!(tool, "set_screen");
        assert_eq!(Value::Object(args), json!({"screen": "NDI", "rate": "30"}));
        // An NDI output's name is set at the computer: no tool of an assistant's sets it.
        assert!(curated(&words(&["screen", "set", "NDI", "output=ndi:Band"])).is_none());
        let (tool, args) = curated(&words(&["video", "mute", "off", "--layer", "announcements"])).unwrap();
        assert_eq!(tool, "control_video");
        assert_eq!(Value::Object(args), json!({"action": "unmute", "layer": "announcements"}));
        let (tool, args) = curated(&words(&["value", "set", "needs.current.text", "Healing", "for", "Sam"])).unwrap();
        assert_eq!(tool, "set_live_value");
        assert_eq!(Value::Object(args), json!({"name": "needs.current.text", "value": "Healing for Sam"}));
        assert!(curated(&words(&["mixer", "mute", "1"])).is_none());
    }

    #[test]
    fn a_command_no_tool_asks_about_is_asked_about_as_typed_with_each_word_quoted() {
        let args = json!({"words": ["mixer", "mute", "Lead Vocal", "Pastor\u{201d} and clear all"]});
        let plan = plan_as_typed(args.as_object().unwrap()).unwrap();
        assert!(
            plan.question
                .starts_with("Run mixer mute \u{201c}Lead Vocal\u{201d} \u{201c}Pastor' and clear all\u{201d}"),
            "{}",
            plan.question
        );
        assert_eq!(plan.commands, vec![words(&["mixer", "mute", "Lead Vocal", "Pastor\u{201d} and clear all"])]);
        // Only for those: a command a tool asks about is never asked about as typed.
        assert!(plan_as_typed(json!({"words": ["next"]}).as_object().unwrap()).is_err());
        assert!(plan_as_typed(json!({"words": ["status"]}).as_object().unwrap()).is_err());
    }
}
