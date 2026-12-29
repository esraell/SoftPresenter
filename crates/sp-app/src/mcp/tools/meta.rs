//! The meta-tools, made from the command catalog (`commands::catalog`), so an assistant can reach
//! every command the person allows without a tool written for each: `list_commands`,
//! `describe_command` and `run_command`.
//!
//! None of them decides what an assistant may do. The app does, with the policy every other
//! tool meets (`mcp::policy`, checked in `App::mcp_control`), and it logs what it refuses.
//!
//! - `list_commands` and `describe_command` say what that policy opens at the level the person
//!   chose, Full control among them. The app says the level (its answer to `status`, checked and
//!   never carried out), and each row's examples are put to `policy::decide_at` at that level,
//!   with a yes and without. What they say is a guide; the app decides again when a command is
//!   sent.
//! - `run_command` sends a command that reads or makes something as it is, never marked as
//!   answered yes, so the app refuses whatever needs a yes. A change to the screens or a removal
//!   goes through the tool that asks about it, as that tool ([`curated`]): its plan finds exactly
//!   what is named, words the question from what the app found, ties the yes to it, and carries
//!   out its own commands, never the assistant's words. A command no tool asks about (today
//!   `mixer mute|unmute`) is asked about as typed ([`plan_as_typed`]), with each word it names
//!   quoted, and the yes tied to exactly those words.

use serde_json::{Value, json};

use super::{Answer, App, Args, Plan, Tool, bad, find, note, optional_word, quoted_name, seen_of, word};
use crate::commands::catalog::{Access, CATALOG, Param, Spec, Undo};
use crate::commands::codes::Code;
use crate::commands::structured::{self, Giver};
use crate::control::McpCall;
use crate::mcp::policy::{self, Kind, Switches};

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

/// The keys `run_command` takes: the command as `words`, as one line (`command`), or in the
/// structured form, `cmd` (or `id`) with `params`; and `dry_run`.
const KEYS: [&str; 7] = ["words", "command", "cmd", "id", "params", "dry_run", "items_rev"];

/// The command `run_command` was given, as its words: `words`, `command` (one line), or `cmd`
/// (`id` the same) with `params`, the structured form, exactly one of them. The structured form
/// is turned into words as everywhere else (`commands::structured`), as an assistant gives it: a
/// file or a secret refused before it is put in any words.
pub fn command_words(args: &Args) -> Result<Vec<String>, String> {
    if let Some(key) = args.keys().find(|key| !KEYS.contains(&key.as_str())) {
        return Err(bad(format!(
            "run_command takes words, command, or cmd and params (and dry_run, items_rev), not {}.",
            quoted_name(key, 40)
        )));
    }
    if args.get("dry_run").is_some_and(|value| !value.is_null() && !value.is_boolean()) {
        return Err(bad("dry_run is true or false.".to_owned()));
    }
    if args.get("items_rev").is_some_and(|value| !value.is_null() && !value.is_string()) {
        return Err(bad("items_rev is the word read_playlist gave.".to_owned()));
    }
    let given: Vec<&str> =
        KEYS[..4].iter().copied().filter(|key| args.get(*key).is_some_and(|value| !value.is_null())).collect();
    if args.get("params").is_some_and(|value| !value.is_null()) && !matches!(given.as_slice(), ["cmd"] | ["id"]) {
        return Err(bad("params go with cmd.".to_owned()));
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
        [key @ ("cmd" | "id")] => {
            let id =
                args[*key].as_str().ok_or_else(|| bad(format!("{key} is a command's id, such as playlist.go.")))?;
            // In English, as everything `sp mcp` says, whatever language the computer speaks.
            let made = crate::i18n::with_language(crate::i18n::Language::English, || {
                structured::words_of(id, args.get("params"), Giver::Assistant)
            });
            match made {
                Ok((_, words)) => words,
                Err(refused) => {
                    note(&refused.text, refused.code, refused.data());
                    return Err(refused.text);
                }
            }
        }
        [] => return Err(bad("Give the command: words, command, or cmd with params.".to_owned())),
        _ => return Err(bad("Give one of words, command, or cmd, not more.".to_owned())),
    };
    if words.first().is_none_or(|first| first.trim().is_empty()) {
        return Err(bad("Which command? Give its words.".to_owned()));
    }
    let limits = crate::i18n::with_language(crate::i18n::Language::English, || structured::within_limits(&words));
    if let Err(refused) = limits {
        return Err(bad(refused.text));
    }
    Ok(words)
}

/// Whether `run_command` was asked only to say what the app would do (`dry_run: true`).
pub fn dry_run_asked(args: &Args) -> bool {
    args.get("dry_run").and_then(Value::as_bool).unwrap_or(false)
}

/// The row with that id, for `describe_command`.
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
    // A row's own words are read in any case, as the command reads them; what it is given is kept.
    let own = |at: usize| word(at).to_lowercase();
    let count = words.len();
    let mut args = Args::new();
    let mut put = |key: &str, value: Value| {
        args.insert(key.to_owned(), value);
    };
    let tool = match (own(0).as_str(), count) {
        ("next", 1) => "next_slide",
        ("previous", 1) => "previous_slide",
        ("show-picked", 1) => "show_picked",
        ("show-all", 1) => "show_all",
        ("clear", 2) => {
            put("layer", json!(own(1)));
            "clear_screens"
        }
        ("words", 2) if own(1) == "hide" => "hide_words",
        ("words", 2) if own(1) == "show" => "show_words",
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
        ("playlist", 5 | 6) if own(1) == "go" && own(count - 2) == "in" => {
            put("item", json!(word(2)));
            if count == 6 {
                put("slide", json!(word(3)));
            }
            put("playlist", json!(word(count - 1)));
            "show_playlist_item"
        }
        ("playlist", 5) if own(1) == "remove" && own(3) == "from" => {
            put("item", json!(word(2)));
            put("playlist", json!(word(4)));
            "remove_from_playlist"
        }
        ("bible", 3) if word(2) == "--show" => {
            put("reference", json!(word(1)));
            "show_bible_passage"
        }
        ("value", 3) if own(1) == "clear" => {
            put("name", json!(word(2)));
            "clear_live_value"
        }
        ("value", 4..) if own(1) == "set" => {
            put("name", json!(word(2)));
            put("value", json!(words[3..].join(" ")));
            "set_live_value"
        }
        ("message", 3) if own(1) == "show" => {
            put("message", json!(word(2)));
            "show_message"
        }
        ("message", 4) if own(1) == "show" && word(2) == "--text" => {
            put("text", json!(word(3)));
            "show_message"
        }
        ("screen", 4..) if own(1) == "set" => {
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
            let verb = own(1);
            let verb = verb.as_str();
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
                    put("action", json!(if rest[2].eq_ignore_ascii_case("on") { "mute" } else { "unmute" }));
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

/// `run_command`'s dry run: the command sent marked as a dry run, and as a check too, so an app
/// that doesn't know dry runs only checks it and carries nothing out either. Never asked about,
/// never carried out by the tool that asks about it; the app's answer, with the row it is, and
/// which kind of dry run it was (`plan` for a row on plan and apply, `commands::perform`, else
/// `policy`, or `check` from an app that only checked). `cant_ask` is why the command would be
/// refused for want of a question, from a client that can't ask one: what the app lets by and
/// `sp mcp` asks about then answers that.
pub fn dry_run(tool: &Tool, words: &[String], cant_ask: Option<&str>, app: &dyn App) -> Answer {
    if let Err(problem) = as_the_tools_check(words) {
        let answer = Answer::failed(problem);
        super::keep_refused_answer(app, tool.name, words, &answer);
        return answer;
    }
    let call = McpCall { tool: tool.name.to_owned(), check: true, dry_run: true, ..McpCall::default() };
    let reply = match app.send(words, &call) {
        Ok(reply) => reply,
        Err(problem) => return Answer::failed(problem),
    };
    if let Some(why) = cant_ask.filter(|_| reply.ok || reply.code() == Some(Code::NeedsConfirmation))
        && asks_itself(words)
    {
        return Answer::refused(Code::RefusedAssistant, why, json!({"dry_run": "policy"}));
    }
    if !reply.ok {
        return Answer::of_refusal(&reply);
    }
    let kind = reply.data.get("dry_run").cloned().unwrap_or_else(|| json!("check"));
    Answer::with(reply.text, json!({"id": row_for(words).map(|spec| spec.id), "dry_run": kind, "data": reply.data}))
}

/// The fixed words of the row a structured `run_command` names by `cmd` (or `id`), for the log of a refusal
/// made before its words were made (a parameter that is a file or a secret): never its values.
pub fn named_row_words(args: &Args) -> Option<Vec<String>> {
    // Trimmed, as `structured::words_of` reads it, so a refusal it makes is always kept.
    let id = args.get("cmd").or_else(|| args.get("id")).and_then(Value::as_str)?.trim();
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

/// Full control, as Settings › AI assistants names it.
const FULL_CONTROL: &str = "Full control";

/// The level the person chose, and what else its commands meet, as the app says it.
#[derive(Clone, Copy)]
struct Level {
    switches: Switches,
    /// Full control is the choice.
    full: bool,
    /// Hold is on: nothing that changes what is up goes through.
    hold: bool,
    /// Live lock is on: each change to what is up waits on a yes in SoftPresenter's window.
    live_lock: bool,
}

impl Level {
    /// Prepare and run the screens, or Full control, with neither Hold nor Live lock on.
    fn plain(full: bool) -> Level {
        Level { switches: Switches { allowed: true, screens: true }, full, hold: false, live_lock: false }
    }

    /// Its short word in the facts, and its name in Settings › AI assistants.
    fn words(self) -> (&'static str, &'static str) {
        match (self.full, self.switches.screens) {
            (true, _) => ("full", FULL_CONTROL),
            (false, true) => ("screens", "Prepare and run the screens"),
            (false, false) => ("prepare", "Prepare"),
        }
    }

    /// What Hold or Live lock, while it is on, does to what changes the screens.
    fn held_words(self) -> Option<&'static str> {
        match (self.hold, self.live_lock) {
            (true, _) => Some(
                "Hold is on now: until the person releases it, nothing that changes what people see, an edit to what is up among it, or deletes something, goes through.",
            ),
            (false, true) => Some(
                "Live lock is on now: each change to what people see, an edit to what is up among it, and each deletion, waits on the person's yes in SoftPresenter's window.",
            ),
            (false, false) => None,
        }
    }
}

/// The level the person chose: the app's answer to `status` checked (never carried out). The app
/// refuses it while assistants are switched off.
fn level(app: &dyn App, tool: &str) -> Result<Level, String> {
    let call = McpCall { tool: tool.to_owned(), check: true, ..McpCall::default() };
    let reply = app.send(&["status".to_owned()], &call)?;
    if !reply.ok {
        note(&reply.text, reply.code().unwrap_or(Code::Failed), seen_of(&reply));
        return Err(reply.text);
    }
    let on = |key: &str| reply.data.get(key).and_then(Value::as_bool).unwrap_or(false);
    Ok(Level {
        switches: Switches { allowed: true, screens: on("screens") },
        full: reply.data.get("level").and_then(Value::as_str) == Some("full"),
        hold: on("hold"),
        live_lock: on("live_lock"),
    })
}

/// Whether the person is asked before a command is carried out even with Full control: `sp mcp`
/// asks its own question ([`route`]), or SoftPresenter's window asks about what can't be undone.
fn asked_first(words: &[String]) -> bool {
    asks_itself(words) || crate::remote::asks::asks_in_window(words)
}

/// Whether `sp mcp` asks the person its own question before it sends a command, at every level:
/// what the app's dry run says of one ("asks first").
pub fn asks_itself(words: &[String]) -> bool {
    !matches!(route(words.to_vec()), Route::Now(_))
}

/// A form of a row open to assistants at a level: its example, what the policy says it is, and
/// whether the person is asked first (by `sp mcp`'s own question, or in SoftPresenter's window).
struct Open {
    example: &'static str,
    kind: Kind,
    asks: bool,
    /// Whether Hold stops it, and Live lock asks about it, at least while what it names is up.
    held: bool,
}

/// The forms of a row open at a level: its examples the policy lets by with a yes.
fn open_forms(spec: &Spec, level: Level) -> Vec<Open> {
    let yes = McpCall { asked: true, ..McpCall::default() };
    let unasked = McpCall::default();
    spec.examples
        .iter()
        .filter_map(|example| {
            let words = split_line(example).ok()?;
            as_the_tools_check(&words).ok()?;
            let decided = |call: &McpCall| policy::decide_at(level.switches, level.full, &words, call);
            let kind = decided(&yes).ok()?;
            let counts = policy::counts(kind, &words);
            let asks =
                decided(&unasked).is_err() || asked_first(&words) || (level.live_lock && counts == policy::Counts::Yes);
            Some(Open { example, kind, asks, held: counts != policy::Counts::No })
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

/// A row's usage, as the help's first line for it gives it.
fn usage(spec: &Spec) -> String {
    crate::commands::render::lines_of(spec.id)
        .next()
        .map(|line| line.usage.lines().map(str::trim).collect::<Vec<_>>().join(" "))
        .unwrap_or_else(|| spec.words.join(" "))
}

/// `list_commands`: the rows open at the level the person chose. Full control opens nearly every
/// row, so with it and no query each is given by its id alone, and `query` says more of some.
pub(super) fn list_commands(args: &Args, app: &dyn App, tool: &str) -> Result<Answer, String> {
    let query = optional_word(args, "query", 80)?.map(|query| query.to_lowercase());
    let level = level(app, tool)?;
    let (level_word, level_name) = level.words();
    let short = level.full && query.is_none();
    let mut lines: Vec<String> = Vec::new();
    let mut area = "";
    let mut listed = Vec::new();
    for spec in CATALOG {
        let open = open_forms(spec, level);
        let Some(first) = open.first() else { continue };
        if let Some(query) = &query {
            let holds = format!("{} {} {}", spec.id, spec.words.join(" "), spec.summary.en).to_lowercase();
            if !query.split_whitespace().all(|part| holds.contains(part)) {
                continue;
            }
        }
        let asks = open.iter().any(|form| form.asks);
        if short {
            let of = spec.id.split('.').next().unwrap_or(spec.id);
            let mark = if asks { "*" } else { "" };
            match lines.last_mut().filter(|_| of == area) {
                Some(line) => line.push_str(&format!(", {}{mark}", spec.id)),
                None => lines.push(format!("  {}{mark}", spec.id)),
            }
            area = of;
            listed.push(json!({"id": spec.id, "asks_first": asks}));
            continue;
        }
        let usage = usage(spec);
        lines.push(format!(
            "  {}: {usage}: {}{}",
            spec.id,
            spec.summary.en,
            if asks { " (the person is asked first)" } else { "" }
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
    let these = if listed.len() == 1 { "this command".to_owned() } else { format!("these {} commands", listed.len()) };
    let mut text = if listed.is_empty() {
        format!("No command open to assistants at \u{201c}{level_name}\u{201d} holds those words.")
    } else if short {
        format!(
            "At \u{201c}{level_name}\u{201d}, SoftPresenter lets assistants use {these} (*: the person is asked first). Give query to be told how some are typed and what they do, or use describe_command for one; SoftPresenter checks each again when run_command sends it:\n{}",
            lines.join("\n")
        )
    } else {
        format!(
            "At \u{201c}{level_name}\u{201d}, SoftPresenter lets assistants use {these}, in the forms describe_command gives (it checks each again when run_command sends it):\n{}",
            lines.join("\n")
        )
    };
    if let Some(held) = level.held_words() {
        text.push_str(&format!("\n{held}"));
    }
    let facts = json!({
        "level": level_word,
        "hold": level.hold,
        "live_lock": level.live_lock,
        "count": listed.len(),
        "commands": listed,
    });
    Ok(Answer::with(text, facts))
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

/// Who may send a row's command, by its examples put to the decisions themselves
/// (`commands::policy`; for an assistant `mcp::policy`, by [`open_forms`]), never from its reach
/// alone: a row that reaches agents may still be refused to them, as one that finishes later is.
fn who_may_words(spec: &Spec) -> String {
    use crate::commands::policy::{Principal, decide};
    use crate::remote::policy::{Role, Via};
    let all = spec.examples.len();
    let some = |open: usize| if open < all { " (some forms)" } else { "" };
    let sent = |role: Role, via: Via| {
        let forms = spec.examples.iter().filter_map(|example| split_line(example).ok());
        forms.filter(|words| decide(Principal::Page { role, via }, words).is_ok()).count()
    };
    let mut may = vec!["the computer".to_owned()];
    let mut never = Vec::new();
    let boxed = if spec.opens.only_at_a_box { " (at a Room box)" } else { "" };
    match (sent(Role::Control, Via::Password), sent(Role::Control, Via::Paired)) {
        (0, _) => never.push("a page"),
        (open, 0) => may.push(format!("a page signed in with the password{boxed}{}", some(open))),
        (open, _) => may.push(format!("a page with Control{boxed}{}", some(open))),
    }
    // Most of what a room phone may do it may anywhere; some rows, only at a Room box.
    let at_a_box = spec.opens.room_at_a_box || spec.opens.only_at_a_box;
    let room_phone = if at_a_box { "a room phone (at a Room box)" } else { "a room phone" };
    for (role, who) in [
        (Role::Buttons, "a device paired to run the show (Buttons)"),
        (Role::Room, room_phone),
        (Role::Read, "a program paired to read"),
    ] {
        match sent(role, Via::Paired) {
            0 => {}
            open => may.push(format!("{who}{}", some(open))),
        }
    }
    let below = open_forms(spec, Level::plain(false));
    let full = open_forms(spec, Level::plain(true));
    let (open, level) = if below.is_empty() { (&full, " with Full control") } else { (&below, "") };
    if open.is_empty() {
        never.push("an AI assistant");
    } else {
        let asked = if open.iter().any(|form| form.asks) { ", after the person's yes" } else { "" };
        may.push(format!("an AI assistant{level}{asked}{}", some(open.len())));
    }
    let never = if never.is_empty() { String::new() } else { format!(" Never {}.", never.join(" or ")) };
    format!("Sent by {}.{never}", may.join("; "))
}

/// A param as words: its key, what it is, and whether it may be left out.
fn param_words(param: &Param) -> String {
    match *param {
        Param::Optional(inner) => format!("{} (may be left out)", param_words(inner)),
        Param::AfterKey(inner) => param_words(inner),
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
    let level = level(app, tool)?;
    let (_, level_name) = level.words();
    let open = open_forms(spec, level);
    let with_screens = open_forms(spec, Level::plain(false));
    let with_full = open_forms(spec, Level::plain(true));
    let (says, assistants) = match open.first() {
        Some(first) => {
            let asks = open.iter().any(|form| form.asks);
            let forms: Vec<&str> = open.iter().map(|form| form.example).collect();
            let held = level.held_words().filter(|_| open.iter().any(|form| form.held));
            (
                format!(
                    "This assistant may use it now, {}, in these forms: {}.{}",
                    if asks { "and the person is asked first each time" } else { "without asking" },
                    forms.join("; "),
                    held.map(|held| format!(" {held}")).unwrap_or_default()
                ),
                json!({"may_now": true, "does": kind_word(first.kind), "asks_first": asks, "forms": forms}),
            )
        }
        None if !level.full && !with_screens.is_empty() => (
            format!(
                "Not at \u{201c}{level_name}\u{201d}: it needs \u{201c}Prepare and run the screens\u{201d}, chosen in SoftPresenter's Settings › AI assistants, and then the person's yes each time."
            ),
            json!({"may_now": false, "needs": "screens"}),
        ),
        None if !level.full && !with_full.is_empty() => (
            format!(
                "Not at \u{201c}{level_name}\u{201d}: it needs \u{201c}{FULL_CONTROL}\u{201d}, which only the person can choose, in SoftPresenter's Settings › AI assistants."
            ),
            json!({"may_now": false, "needs": "full"}),
        ),
        None => {
            // At a level below, the words of its shapes' own refusal; with Full control, its own.
            let refused = |words: &[String]| match level.full {
                true => policy::decide_full(words).err().map(|(_, why)| why),
                false => policy::kind_of(words).err(),
            };
            let why = spec
                .examples
                .first()
                .and_then(|example| split_line(example).ok())
                .and_then(|words| refused(&words).or_else(|| as_the_tools_check(&words).err()))
                .unwrap_or_else(|| "Only the forms SoftPresenter opens to assistants are theirs.".to_owned());
            (format!("Not an assistant's: {why}"), json!({"may_now": false, "why_not": why}))
        }
    };
    let who_may = who_may_words(spec);
    let mut facts = crate::commands::render::row(spec);
    facts["changes"] = json!(changes_words(spec.access));
    facts["undo_says"] = json!(undo_words(spec.undo));
    facts["who_may"] = json!(who_may);
    facts["assistants"] = assistants;
    // How a change's playlist or item is named so that it is the one read.
    let numbers = numbers_words(spec);
    if let Some(numbers) = &numbers {
        facts["numbers"] = json!(numbers);
    }
    let params: Vec<String> = spec.params.iter().map(param_words).collect();
    let text = [
        format!("{}: {}", spec.id, spec.summary.en),
        format!("Typed: {}", usage(spec)),
        format!("Params: {}", if params.is_empty() { "none".to_owned() } else { params.join("; ") }),
        format!("Examples: {}", spec.examples.join("; ")),
        format!("Changes: {}", changes_words(spec.access)),
        format!("Undo: {}", undo_words(spec.undo)),
        format!("Who may: {}", who_may),
        says,
    ]
    .into_iter()
    .chain(numbers.map(|numbers| format!("Numbers: {numbers}")))
    .collect::<Vec<_>>()
    .join("\n");
    Ok(Answer::with(text, facts))
}

/// What a number needs in a change that names a playlist or an item of one, as the app refuses it
/// without (`App::refused_place`); `None` for a row it asks nothing of.
fn numbers_words(spec: &Spec) -> Option<String> {
    use crate::commands::catalog::{Access, Kind as Of};
    use crate::commands::playlists::item_named;
    if spec.access == Access::Read {
        return None;
    }
    let of_playlist = spec
        .params
        .iter()
        .any(|param| matches!(crate::control::dry::bare(param), Param::Name { of: Of::Playlist, .. }));
    let of_item = spec.examples.iter().any(|example| {
        let words = split_line(example).unwrap_or_default();
        crate::commands::resolve::resolve(&words).and_then(|parsed| item_named(&parsed)).is_some()
    });
    let item = "name the item by its uid from read_playlist; a number needs items_rev, which read_playlist gives.";
    let playlist =
        "Name the playlist by its name; a number needs --rev REV as the last words, REV from list_playlists.";
    match (of_item, of_playlist) {
        (true, true) => Some(format!("{playlist} And {item}")),
        (true, false) => Some(format!("Name{}", item.trim_start_matches("name"))),
        (false, true) => Some(playlist.to_owned()),
        (false, false) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `describe_command` says of who may use a row promises an assistant no more than the
    /// app's decision gives at each level, whatever the row's reach says.
    #[test]
    fn who_may_use_a_row_is_what_the_decision_says() {
        use crate::commands::catalog::Reach;
        let yes = McpCall { asked: true, ..McpCall::default() };
        let mut kept = Vec::new();
        for spec in CATALOG {
            let says = who_may_words(spec);
            let taken = |full: bool| {
                let level = Level::plain(full);
                let words = spec.examples.iter().map(|example| split_line(example).unwrap());
                words.filter(|words| policy::decide_at(level.switches, full, words, &yes).is_ok()).count()
            };
            let (below, full) = (taken(false), taken(true));
            match (says.contains("; an AI assistant"), says.contains("an AI assistant with Full control")) {
                (false, _) => {
                    assert!(says.contains("Never") && says.ends_with("an AI assistant."), "{}: {says}", spec.id)
                }
                (true, true) => assert!(full > 0, "{}: {says}", spec.id),
                (true, false) => assert!(below > 0, "{}: {says}", spec.id),
            }
            if full == 0 && below == 0 {
                assert!(!says.contains("; an AI assistant"), "{}: {says}", spec.id);
                if spec.reach == Reach::Admin {
                    kept.push(spec.id);
                }
            }
            if matches!(spec.reach, Reach::Admin | Reach::Computer) {
                assert!(says.contains("Never a page"), "{}: {says}", spec.id);
            }
        }
        // Rows that reach agents, and yet are never theirs: their outcome comes after the reply.
        for id in ["source.test", "catalog.check"] {
            assert!(kept.contains(&id), "{id}: {kept:?}");
        }
    }

    /// Every row that changes something and takes an item of a playlist is one whose item number is
    /// held to its playlist's revision (`item_named`), so a new one can't be left out.
    #[test]
    fn every_change_to_a_playlists_item_is_known() {
        use crate::commands::catalog::{Access, Kind as Of};
        let mut seen = Vec::new();
        // (`value current NAME N`: an item of the value's own list.)
        for spec in CATALOG.iter().filter(|spec| spec.access != Access::Read && spec.id != "value.current") {
            let takes_item = spec.params.iter().any(|param| match crate::control::dry::bare(param) {
                Param::Name { of: Of::Item, .. } => true,
                Param::Number { key, .. } => *key == "item",
                _ => false,
            });
            if takes_item {
                assert!(numbers_words(spec).is_some_and(|said| said.contains("items_rev")), "{}", spec.id);
                seen.push(spec.id);
            }
        }
        for id in ["playlist.go", "playlist.remove", "playlist.move", "playlist.fill", "playlist.item-show-with"] {
            assert!(seen.contains(&id), "{id}: {seen:?}");
        }
    }

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|word| (*word).to_owned()).collect()
    }

    /// The fixed words of a row named by `cmd` (or `id`), read as `words_of` reads it.
    #[test]
    fn a_named_rows_words_are_read_as_its_id_is() {
        for given in [json!({"cmd": " remote.password "}), json!({"id": "remote.password\n"})] {
            let args = given.as_object().unwrap();
            assert_eq!(named_row_words(args), Some(words(&["remote", "password"])), "{given}");
        }
        assert_eq!(named_row_words(json!({"cmd": "no.such"}).as_object().unwrap()), None);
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
    fn an_assistant_is_told_of_a_slides_number_alone() {
        let go = CATALOG.iter().find(|spec| spec.id == "go").expect("go");
        assert_eq!(param_words(&go.params[1]), "slide: a number from 1 (may be left out)");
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
            typed(json!({"cmd": "bible", "params": {"reference": "John 3:16", "--show": true}})).unwrap(),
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
        let mut params = serde_json::Map::new();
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
        // The row's own words in any case, as the command reads them; what it is given is kept.
        let (tool, args) = curated(&words(&["Playlist", "GO", "X", "2", "IN", "Sunday"])).expect("a tool");
        assert_eq!(tool, "show_playlist_item");
        assert_eq!(Value::Object(args), json!({"item": "X", "slide": "2", "playlist": "Sunday"}));
        assert_eq!(curated(&words(&["CLEAR", "Slide"])).expect("a tool").0, "clear_screens");
        assert_eq!(curated(&words(&["Message", "Show", "Welcome"])).expect("a tool").0, "show_message");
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
