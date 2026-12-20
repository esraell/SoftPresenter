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
//! `control.rs` (`ctl_source`) calls [`run`] with the words after `source`; for `test`, which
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

/// What the engine refused for the source `name`: `not_found` when there is no such source,
/// else `failed`.
fn by_engine<'a>(sources: &'a Sources, name: &'a str) -> impl Fn(String) -> Refused + 'a {
    move |text| Refused { code: if sources.config(name).is_none() { Code::NotFound } else { Code::Failed }, text }
}

/// Carries out one `source` command: `words` are the words after `source`. `test` waits for
/// the network: from the window's thread, use [`test_in_background`].
pub fn run(sources: &Sources, words: &[String]) -> Reply {
    let verb = words.first().map(|word| word.to_ascii_lowercase()).unwrap_or_default();
    let rest = words.get(1..).unwrap_or_default();
    let result = match verb.as_str() {
        "" | "list" => Ok(list(sources)),
        "add" => add(sources, rest),
        "edit" => edit(sources, rest),
        "remove" | "delete" => one_name(rest).and_then(|name| {
            sources.remove(name).map_err(by_engine(sources, name))?;
            Ok(Reply::with(
                tf("sources.removed", "Removed the source {name}.", &[("name", name)]),
                json!({"name": name}),
            ))
        }),
        "pause" => one_name(rest).and_then(|name| {
            sources.set_paused(name, true).map_err(by_engine(sources, name))?;
            Ok(Reply::with(
                tf(
                    "sources.paused",
                    "Paused the source {name}: its values keep what they last showed.",
                    &[("name", name)],
                ),
                json!({"name": name, "paused": true}),
            ))
        }),
        "resume" => one_name(rest).and_then(|name| {
            sources.set_paused(name, false).map_err(by_engine(sources, name))?;
            Ok(Reply::with(
                tf("sources.resumed", "The source {name} runs again.", &[("name", name)]),
                json!({"name": name, "paused": false}),
            ))
        }),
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

fn add(sources: &Sources, words: &[String]) -> Result<Reply, Refused> {
    let config = match words {
        [flag, text] if flag == "--json" => from_json(text)?,
        [name, kind, url, rest @ ..] => {
            let kind = Kind::from_word(kind).ok_or_else(kind_problem)?;
            let mut config = SourceConfig::new(name, kind, url);
            Options::read(rest)?.apply(&mut config);
            config.note_link();
            config
        }
        _ => return Err(usage().into()),
    };
    let name = config.name.clone();
    // Settings that don't read are `usage` (checked here first, as the engine checks them
    // again); a name taken, or too many sources, `failed`.
    config.check()?;
    sources.add(config).map_err(|text| Refused { code: Code::Failed, text })?;
    Ok(Reply::with(tf("sources.added", "Added the source {name}.", &[("name", &name)]), json!({"name": name})))
}

fn edit(sources: &Sources, words: &[String]) -> Result<Reply, Refused> {
    let [name, rest @ ..] = words else { return Err(usage().into()) };
    let mut config = sources.config(name).ok_or_else(|| no_such(name))?;
    let (kind, url, follow_link) = (config.kind, config.url.clone(), config.follow_link);
    match rest {
        [flag, text] if flag == "--json" => {
            let paused = config.paused;
            let name = std::mem::take(&mut config.name);
            config = SourceConfig { name, paused, ..from_json(text)? };
        }
        _ => Options::read(rest)?.apply(&mut config),
    }
    // A path given again is looked at again; one left as it was keeps what was noted of it
    // (settings given as JSON had it looked at: a link put there since isn't chosen so).
    if config.kind != kind || config.url != url {
        config.note_link();
    } else {
        config.follow_link = follow_link;
    }
    let name = config.name.clone();
    config.check()?;
    sources.replace(config).map_err(by_engine(sources, &name))?;
    Ok(Reply::with(tf("sources.edited", "Changed the source {name}.", &[("name", &name)]), json!({"name": name})))
}

/// The source `source test` tries: a saved one, or one given as for `add` (not saved).
fn to_test(sources: &Sources, words: &[String]) -> Result<SourceConfig, Refused> {
    let config = match words {
        [flag, text] if flag == "--json" => from_json(text)?,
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

/// A source given whole as JSON, its path looked at as it is given ([`SourceConfig::note_link`]).
/// Its error says only where, never what it read (which may be a key).
fn from_json(text: &str) -> Result<SourceConfig, String> {
    let mut config: SourceConfig = serde_json::from_str(text).map_err(|e| {
        tf(
            "sources.json",
            "The settings given couldn't be read (line {line}, column {column}).",
            &[("line", &e.line().to_string()), ("column", &e.column().to_string())],
        )
    })?;
    config.note_link();
    Ok(config)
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
}
