//! The `source` commands, as plain functions over [`Sources`], each answering with the
//! [`Reply`] every other command gives:
//!
//! ```text
//! source list
//! source add NAME KIND ADDRESS [options]      source add --json '{…}'
//! source edit NAME [options]                  source edit NAME --json '{…}'
//! source remove NAME
//! source pause NAME | source resume NAME
//! source test NAME | source test NAME KIND ADDRESS [options] | source test --json '{…}'
//! ```
//!
//! KIND is `fetch`, `sse`, `websocket` or `file`. Options: `--format json|csv|xml|rss|text`,
//! `--every SECONDS`, `--header 'Name: value'`, `--secret-header 'Name: value'`, `--map FROM=TO`
//! (after `--on EVENT`, for that stream event only), `--into PATH`, `--subscribe TEXT`,
//! `--paused`; for `edit` also `--url`, `--kind`, `--no-headers`, `--no-map` and
//! `--no-subscribe`. A list of headers or mappings given to `edit` replaces the old list.
//!
//! `add`, `edit`, `remove`, `pause` and `resume` are carried out in two halves
//! (`commands::values`): [`plan`], which reads the words and the sources and touches nothing
//! else (no file, no network), then [`carry_out`]. `control.rs` (`ctl_source`) calls [`run`]
//! with the words after `source` for the rest; for `test`, which
//! waits up to 10 s for the network, `live_feed` calls [`test_in_background`] and the reply is
//! held, as a track's is. `add`, `edit`, `remove`, `pause`, `resume` and `test` are for the
//! computer only (`remote::policy`, `mcp::policy`): `test` hands back what a source sends, and
//! a source reads any address or file its admin gives, this computer's own network included.
//! `list` shows no secret and is open to pages and assistants.

use std::sync::{Arc, Mutex, PoisonError};

use serde_json::json;

use super::config::{Format, Header, Kind, Rule, SourceConfig};
use super::engine::Sources;
use super::run::{self, Limits};
use crate::commands::codes::Code;
use crate::control::Reply;
use crate::i18n::{t, tf};

/// How the commands are written, for a reply that says so.
const USAGE: &str = "source list | add NAME KIND ADDRESS [--format F] [--every SECONDS] [--header 'Name: value'] \
                     [--secret-header 'Name: value'] [--map FROM=TO] [--on EVENT] [--into PATH] [--subscribe TEXT] \
                     [--paused] | add --json '{…}' | edit NAME [options] | remove NAME | pause NAME | resume NAME | \
                     test NAME";

/// The longest a value is shown in `source test`'s text.
const LONGEST_SHOWN: usize = 200;

/// A command refused, with the code its reply carries (`commands::codes`). Words about the
/// command's own words (its usage, an option, a kind, settings that don't read) are `usage`.
struct Refused {
    code: Code,
    text: String,
}

impl From<String> for Refused {
    fn from(text: String) -> Refused {
        Refused { code: Code::Usage, text }
    }
}

impl Refused {
    /// As the reply says it; one for a source that isn't there names what was looked for
    /// (`data.param`), as every other command's does.
    fn reply(self) -> Reply {
        let not_found = self.code == Code::NotFound;
        let mut reply = Reply::refused(self.code, self.text);
        if not_found {
            reply.put("param", json!("source"));
        }
        reply
    }
}

/// No source called `name`: `not_found`.
fn no_such(name: &str) -> Refused {
    Refused { code: Code::NotFound, text: tf("sources.no_such", "There is no source named {name}.", &[("name", name)]) }
}

/// Carries out one `source` command: `words` are the words after `source`. `test` waits for
/// the network: from the window's thread, use [`test_in_background`].
pub fn run(sources: &Sources, words: &[String]) -> Reply {
    let verb = words.first().map(|word| word.to_ascii_lowercase()).unwrap_or_default();
    let rest = words.get(1..).unwrap_or_default();
    let result = match verb.as_str() {
        "" | "list" => Ok(list(sources)),
        "add" | "edit" | "remove" | "delete" | "pause" | "resume" => {
            return plan(sources, words).map_or_else(|refused| refused, |planned| carry_out(sources, planned));
        }
        "test" => to_test(sources, rest).map(|config| test(&config, sources.limits())),
        _ => Err(usage().into()),
    };
    result.unwrap_or_else(Refused::reply)
}

/// `source test` on a thread of its own: `done` is called with the reply, there.
pub fn test_in_background(sources: &Sources, words: &[String], done: impl FnOnce(Reply) + Send + 'static) {
    let config = match to_test(sources, words) {
        Ok(config) => config,
        Err(problem) => return done(problem.reply()),
    };
    let limits = sources.limits();
    let done = Arc::new(Mutex::new(Some(done)));
    let inside = done.clone();
    let started = std::thread::Builder::new().name("source test".to_owned()).spawn(move || {
        let reply = test(&config, limits);
        if let Some(done) = inside.lock().unwrap_or_else(PoisonError::into_inner).take() {
            done(reply);
        }
    });
    if started.is_err()
        && let Some(done) = done.lock().unwrap_or_else(PoisonError::into_inner).take()
    {
        done(Reply::failed(t("sources.test_not_started", "The test couldn't be started. Try again.")));
    }
}

fn usage() -> String {
    tf("sources.usage", "Write it as: {usage}", &[("usage", USAGE)])
}

fn one_name(words: &[String]) -> Result<&str, Refused> {
    match words {
        [name] => Ok(name.as_str()),
        _ => Err(usage().into()),
    }
}

fn list(sources: &Sources) -> Reply {
    let listed = sources.list();
    if listed.is_empty() {
        return Reply::with(t("sources.none", "There are no sources."), json!({"sources": []}));
    }
    let mut lines = Vec::new();
    let mut data = Vec::new();
    for (config, state) in listed {
        let text = |key: &str| config.get(key).and_then(serde_json::Value::as_str).unwrap_or_default().to_owned();
        lines.push(tf(
            "sources.list.line",
            "{name}: {kind} from {where}, {state}",
            &[("name", &text("name")), ("kind", &text("kind")), ("where", &text("url")), ("state", &state.words())],
        ));
        let mut entry = config.clone();
        if let Some(entry) = entry.as_object_mut() {
            entry.insert("state".to_owned(), state.to_json());
        }
        data.push(entry);
    }
    Reply::with(lines.join("\n"), json!({"sources": data}))
}

/// A change to the sources, found and not made. Its [`Debug`](std::fmt::Debug) names the source
/// alone: its settings may hold a token.
#[derive(Clone)]
pub struct Planned {
    /// The source, as the command names it.
    name: String,
    /// The source as it was found; `None` for one to add.
    was: Option<SourceConfig>,
    change: Change,
}

#[derive(Clone)]
enum Change {
    /// The new source. Its path is looked at as it is added ([`SourceConfig::note_link`]): a plan
    /// touches no file.
    Add {
        config: Box<SourceConfig>,
    },
    /// Its settings as they would be; `look` when they give its path again, which is then looked
    /// at as they are kept.
    Edit {
        config: Box<SourceConfig>,
        look: bool,
    },
    Remove,
    Pause(bool),
}

impl std::fmt::Debug for Planned {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Planned").field("name", &self.name).finish_non_exhaustive()
    }
}

impl Planned {
    /// What it would do, for a person: the source's name, never where it reads from.
    pub fn words(&self) -> String {
        let name: &[(&str, &str)] = &[("name", &self.name)];
        match &self.change {
            Change::Add { config } if config.paused => {
                tf("control.plan.source.add_paused", "Add the source {name}, paused.", name)
            }
            Change::Add { .. } => {
                tf("control.plan.source.add", "Add the source {name}, and read it from then on.", name)
            }
            Change::Edit { .. } => tf("control.plan.source.edit", "Change the settings of the source {name}.", name),
            Change::Remove => tf(
                "control.plan.source.remove",
                "Remove the source {name}: its values keep what they last showed.",
                name,
            ),
            Change::Pause(true) => {
                tf("control.plan.source.pause", "Pause the source {name}: its values keep what they last showed.", name)
            }
            Change::Pause(false) => tf("control.plan.source.resume", "Run the source {name} again.", name),
        }
    }

    /// The same for a program: the source's name, and whether it would be paused.
    pub fn data(&self) -> serde_json::Value {
        let mut data = json!({"source": self.name});
        match &self.change {
            Change::Add { config } | Change::Edit { config, .. } => data["paused"] = json!(config.paused),
            Change::Pause(paused) => data["paused"] = json!(paused),
            Change::Remove => {}
        }
        data
    }
}

/// What `source add|edit|remove|pause|resume …` would change (`words`: those after `source`), or
/// its refusal. Only the words and the sources as they are kept are read: the address isn't
/// asked and a file isn't looked for, so whether either is there is said by the source itself
/// once it runs, as ever.
pub fn plan(sources: &Sources, words: &[String]) -> Result<Planned, Reply> {
    planned(sources, words).map_err(Refused::reply)
}

fn planned(sources: &Sources, words: &[String]) -> Result<Planned, Refused> {
    let verb = words.first().map(|word| word.to_ascii_lowercase()).unwrap_or_default();
    let rest = words.get(1..).unwrap_or_default();
    match verb.as_str() {
        "add" => {
            let config = match rest {
                [flag, text] if flag == "--json" => from_json(text)?,
                [name, kind, url, rest @ ..] => {
                    let kind = Kind::from_word(kind).ok_or_else(kind_problem)?;
                    let mut config = SourceConfig::new(name, kind, url);
                    Options::read(rest)?.apply(&mut config);
                    config
                }
                _ => return Err(usage().into()),
            };
            // Settings that don't read are `usage` (checked here first, as the engine checks them
            // again); a name taken, or too many sources, `failed`.
            config.check()?;
            sources.has_room_for(&config.name).map_err(|text| Refused { code: Code::Failed, text })?;
            Ok(Planned { name: config.name.clone(), was: None, change: Change::Add { config: Box::new(config) } })
        }
        "edit" => {
            let [name, rest @ ..] = rest else { return Err(usage().into()) };
            let was = sources.config(name).ok_or_else(|| no_such(name))?;
            let mut config = was.clone();
            match rest {
                [flag, text] if flag == "--json" => {
                    let name = std::mem::take(&mut config.name);
                    config = SourceConfig { name, paused: was.paused, ..from_json(text)? };
                }
                _ => Options::read(rest)?.apply(&mut config),
            }
            // A path given again is looked at again; one left as it was keeps what was noted of it
            // (a link put there since isn't chosen so).
            let look = config.kind != was.kind || config.url != was.url;
            if !look {
                config.follow_link = was.follow_link;
            }
            config.check()?;
            let name = config.name.clone();
            Ok(Planned { name, was: Some(was), change: Change::Edit { config: Box::new(config), look } })
        }
        "remove" | "delete" | "pause" | "resume" => {
            let name = one_name(rest)?;
            let was = sources.config(name).ok_or_else(|| no_such(name))?;
            let change = match verb.as_str() {
                "pause" => Change::Pause(true),
                "resume" => Change::Pause(false),
                _ => Change::Remove,
            };
            Ok(Planned { name: name.to_owned(), was: Some(was), change })
        }
        _ => Err(usage().into()),
    }
}

/// Makes the change planned; refused (`changed`), and nothing done, when the source isn't as it
/// was found.
pub fn carry_out(sources: &Sources, planned: Planned) -> Reply {
    let Planned { name, was, change } = planned;
    if sources.config(&name) != was {
        return crate::commands::values::moved(&name, "source");
    }
    let done = match change {
        Change::Add { mut config } => {
            config.note_link();
            sources
                .add(*config)
                .map(|()| (tf("sources.added", "Added the source {name}.", &[("name", &name)]), json!({"name": name})))
        }
        Change::Edit { mut config, look } => {
            if look {
                config.note_link();
            }
            sources.replace(*config).map(|()| {
                (tf("sources.edited", "Changed the source {name}.", &[("name", &name)]), json!({"name": name}))
            })
        }
        Change::Remove => sources
            .remove(&name)
            .map(|()| (tf("sources.removed", "Removed the source {name}.", &[("name", &name)]), json!({"name": name}))),
        Change::Pause(paused) => sources.set_paused(&name, paused).map(|()| {
            let said = if paused {
                tf(
                    "sources.paused",
                    "Paused the source {name}: its values keep what they last showed.",
                    &[("name", &name)],
                )
            } else {
                tf("sources.resumed", "The source {name} runs again.", &[("name", &name)])
            };
            (said, json!({"name": name, "paused": paused}))
        }),
    };
    match done {
        Ok((said, data)) => Reply::with(said, data),
        Err(text) => Reply::refused(Code::Failed, text),
    }
}

/// The source `source test` tries: a saved one, or one given as for `add` (not saved).
fn to_test(sources: &Sources, words: &[String]) -> Result<SourceConfig, Refused> {
    let config = match words {
        [flag, text] if flag == "--json" => {
            let mut config = from_json(text)?;
            config.note_link();
            config
        }
        [name] => sources.config(name).ok_or_else(|| no_such(name))?,
        [name, kind, url, rest @ ..] => {
            let kind = Kind::from_word(kind).ok_or_else(kind_problem)?;
            let mut config = SourceConfig::new(name, kind, url);
            Options::read(rest)?.apply(&mut config);
            config.note_link();
            config
        }
        _ => return Err(usage().into()),
    };
    config.check()?;
    Ok(config)
}

/// Tries `config` once and says what its mapping gives; nothing is changed.
fn test(config: &SourceConfig, limits: Limits) -> Reply {
    let name = config.name.as_str();
    match run::try_once(config, limits) {
        Ok(tried) => {
            let mut lines = vec![if tried.batch.is_empty() {
                tf("sources.tested_nothing", "{name} answered, but its mapping found nothing.", &[("name", name)])
            } else {
                tf("sources.tested", "What {name} gives now (nothing was changed):", &[("name", name)])
            }];
            for (path, value) in &tried.batch {
                lines.push(format!("  {path} = {}", shown(value)));
            }
            for from in &tried.missing {
                lines.push(format!("  {}", tf("sources.not_found", "not found: {field}", &[("field", from)])));
            }
            let values: Vec<serde_json::Value> =
                tried.batch.iter().map(|(path, value)| json!({"path": path, "value": value})).collect();
            Reply::with(
                lines.join("\n"),
                json!({"name": name, "values": values, "missing": tried.missing, "event": tried.event}),
            )
        }
        Err(trouble) => Reply {
            data: json!({"name": name, "error": trouble.code()}),
            ..Reply::failed(tf(
                "sources.test_failed",
                "{name} couldn't be read: {why}",
                &[("name", name), ("why", &trouble.text())],
            ))
        },
    }
}

/// A value on one line, cut short when long.
fn shown(value: &serde_json::Value) -> String {
    let text = value.to_string();
    if text.chars().count() <= LONGEST_SHOWN {
        return text;
    }
    format!("{}…", text.chars().take(LONGEST_SHOWN).collect::<String>())
}

/// A source given whole as JSON, its path still to be looked at ([`SourceConfig::note_link`]). Its
/// error says only where, never what it read (which may be a key).
fn from_json(text: &str) -> Result<SourceConfig, String> {
    serde_json::from_str(text).map_err(|e| {
        tf(
            "sources.json",
            "The settings given couldn't be read (line {line}, column {column}).",
            &[("line", &e.line().to_string()), ("column", &e.column().to_string())],
        )
    })
}

fn kind_problem() -> String {
    t("sources.kind", "The kind of source is fetch, sse, websocket or file.").to_owned()
}

/// The options after `add NAME KIND ADDRESS` or `edit NAME`: each given replaces what was.
#[derive(Default)]
struct Options {
    kind: Option<Kind>,
    url: Option<String>,
    format: Option<Format>,
    interval: Option<u64>,
    headers: Option<Vec<Header>>,
    map: Option<Vec<Rule>>,
    into: Option<String>,
    subscribe: Option<Option<String>>,
    paused: bool,
}

impl Options {
    fn read(words: &[String]) -> Result<Options, String> {
        let mut options = Options::default();
        let mut event: Option<String> = None;
        let mut words = words.iter();
        while let Some(word) = words.next() {
            let mut value = || {
                words
                    .next()
                    .cloned()
                    .ok_or_else(|| tf("sources.needs_value", "{option} needs a value.", &[("option", word)]))
            };
            match word.as_str() {
                "--kind" => options.kind = Some(Kind::from_word(&value()?).ok_or_else(kind_problem)?),
                "--url" => options.url = Some(value()?),
                "--format" => {
                    options.format =
                        Some(Format::from_word(&value()?).ok_or_else(|| {
                            t("sources.format", "The format is json, csv, xml, rss or text.").to_owned()
                        })?);
                }
                "--every" | "--interval" => {
                    options.interval = Some(value()?.parse().map_err(|_| {
                        t("sources.interval", "The time between fetches is 1 to 86,400 seconds.").to_owned()
                    })?);
                }
                "--header" | "--secret-header" => {
                    let header = Header::parse(&value()?, word == "--secret-header")?;
                    options.headers.get_or_insert_with(Vec::new).push(header);
                }
                "--no-headers" => options.headers = Some(Vec::new()),
                "--on" => event = Some(value()?),
                "--map" => {
                    let text = value()?;
                    let (from, to) = text.rsplit_once('=').ok_or_else(|| {
                        t("sources.map", "A mapping is written as FROM=TO, such as data.total=fundraiser.raised.")
                            .to_owned()
                    })?;
                    let rule = Rule { from: from.trim().to_owned(), to: to.trim().to_owned(), event: event.clone() };
                    options.map.get_or_insert_with(Vec::new).push(rule);
                }
                "--no-map" => options.map = Some(Vec::new()),
                "--into" => options.into = Some(value()?),
                "--subscribe" => options.subscribe = Some(Some(value()?)),
                "--no-subscribe" => options.subscribe = Some(None),
                "--paused" => options.paused = true,
                other => {
                    return Err(tf(
                        "sources.unknown_word",
                        "{word} isn't something this command understands.",
                        &[("word", other)],
                    ));
                }
            }
        }
        Ok(options)
    }

    fn apply(self, config: &mut SourceConfig) {
        if let Some(kind) = self.kind {
            config.kind = kind;
        }
        if let Some(url) = self.url {
            config.url = url;
        }
        if let Some(format) = self.format {
            config.format = format;
        }
        if let Some(interval) = self.interval {
            config.interval_secs = interval;
        }
        if let Some(headers) = self.headers {
            config.headers = headers;
        }
        if let Some(map) = self.map {
            config.map = map;
        }
        if let Some(into) = self.into {
            config.into = Some(into);
        }
        if let Some(subscribe) = self.subscribe {
            config.subscribe = subscribe;
        }
        if self.paused {
            config.paused = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &[&str]) -> Vec<String> {
        text.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn options_make_a_source() {
        let mut config = SourceConfig::new("needs", Kind::Sse, "https://example.org/stream");
        Options::read(&words(&[
            "--format",
            "json",
            "--secret-header",
            "X-Room: room-SECRET",
            "--header",
            "Accept-Language: es",
            "--map",
            "total=fundraiser.raised",
            "--on",
            "need",
            "--map",
            "/text=prayer.need",
            "--into",
            "prayer",
        ]))
        .expect("read")
        .apply(&mut config);
        assert_eq!(config.headers.len(), 2);
        assert!(config.headers[0].is_secret() && !config.headers[1].is_secret());
        assert_eq!(
            config.map,
            [
                Rule { from: "total".to_owned(), to: "fundraiser.raised".to_owned(), event: None },
                Rule { from: "/text".to_owned(), to: "prayer.need".to_owned(), event: Some("need".to_owned()) },
            ]
        );
        assert_eq!(config.into.as_deref(), Some("prayer"));
        assert_eq!(config.check(), Ok(()));
        assert!(Options::read(&words(&["--every"])).is_err());
        assert!(Options::read(&words(&["--bogus"])).is_err());
        assert!(Options::read(&words(&["--map", "nothing"])).is_err());
        // A header's error never repeats what was typed.
        let problem = Options::read(&words(&["--header", "X-Token: a\u{7}SECRET"])).err().expect("refused");
        assert!(!problem.contains("SECRET"), "{problem}");
    }

    #[test]
    fn a_json_error_never_repeats_what_it_read() {
        let problem =
            from_json(r#"{"name": "x", "kind": "fetch", "url": 5, "headers": [{"name": "A", "value": "SECRET"}]}"#)
                .expect_err("refused");
        assert!(!problem.contains("SECRET") && problem.contains("line 1"), "{problem}");
    }

    /// Values and states nobody reads.
    struct Nowhere;

    impl super::super::ValueSink for Nowhere {
        fn set_many(&self, _: &str, _: Vec<(String, serde_json::Value)>) {}
        fn source_state(&self, _: &str, _: super::super::SourceState) {}
    }

    /// Each change: planned, it changes nothing and says neither where the source reads nor a
    /// header; carried out twice, it is refused the second time, as the source has changed.
    #[test]
    fn a_change_is_planned_then_made_and_a_stale_one_is_refused() {
        let folder = crate::test_folder::folder().join(format!("sp-sources-plan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a folder");
        let sources = Sources::start(folder.clone(), Arc::new(Nowhere));
        let listed = || sources.list().into_iter().map(|(config, _)| config).collect::<Vec<_>>();
        for line in [
            "add feed fetch https://example.org/k3y --paused --secret-header X-Key:k3y",
            "edit feed --url https://example.org/k3y/2",
            "pause feed",
            "resume feed",
            "remove feed",
        ] {
            // Never started: the source that would be asked is paused again before each change.
            if line == "resume feed" {
                assert!(plan(&sources, &words(&["resume", "feed"])).is_ok(), "planned only");
                continue;
            }
            let line: Vec<&str> = line.split(' ').collect();
            let before = listed();
            let planned = plan(&sources, &words(&line)).unwrap_or_else(|reply| panic!("{line:?}: {}", reply.text));
            assert_eq!(listed(), before, "{line:?}: planning it changed the sources");
            let said = format!("{} {} {planned:?}", planned.words(), planned.data());
            assert!(said.contains("feed") && !said.contains("k3y") && !said.contains("example"), "{said}");
            let done = carry_out(&sources, planned.clone());
            assert!(done.ok, "{line:?}: {}", done.text);
            if line[0] == "pause" {
                continue;
            }
            let after = listed();
            let again = carry_out(&sources, planned);
            assert_eq!(
                (again.code.as_deref(), &again.data["moved"]),
                (Some("changed"), &json!(["source"])),
                "{line:?}"
            );
            assert_eq!(listed(), after, "{line:?}: nothing done");
        }
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Whether a file is there, or is a link, is said by no plan: one for a file that is there
    /// and one for a file that isn't are the same but for their names.
    #[test]
    fn a_plan_says_nothing_of_a_file() {
        let folder = crate::test_folder::folder().join(format!("sp-sources-plan-file-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a folder");
        std::fs::write(folder.join("there.json"), "{}").expect("a file");
        let sources = Sources::start(folder.clone(), Arc::new(Nowhere));
        let said = |file: &str| {
            let path = folder.join(file).to_string_lossy().into_owned();
            let planned = plan(&sources, &words(&["add", "feed", "file", &path])).expect("planned");
            (planned.words(), planned.data())
        };
        assert_eq!(said("there.json"), said("gone.json"));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
