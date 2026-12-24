//! The `output` commands, each answering with the [`Reply`] every other command gives:
//!
//! ```text
//! output list
//! output add osc HOST:PORT [--keys KEY,…|all] [--rate N] [--events NAME,…|all|none] [--paused]
//! output add files FOLDER [--paused]
//! output add webhook URL [--events NAME,…|all] [--paused]
//! output set ID key=value…        target= keys= rate= events= | folder= | url= events= secret=new
//! output remove ID | output pause ID | output resume ID
//! output test ID                  one sample now, and what happened
//! ```
//!
//! The kind is always the word after `add`, and an id always names its kind (`config::kind_of_id`),
//! so the policy that reads the same words decides by them. Here, behind it: an assistant, a
//! device paired and a Stream Deck's key only list; a page (signed in with the password) never
//! adds or touches a files output; only the computer's list says where an output sends.
//!
//! What changes an output is carried out in two halves (`commands::values`): [`plan`], which
//! reads the words and the outputs and sends, opens and keeps nothing, then [`carry_out`].

use serde_json::{Value, json};

use super::config::{self, Kind, OutputConfig};
use super::{Asked, Outputs};
use crate::commands::codes::Code;
use crate::control::Reply;
use crate::i18n::{t, tf};

/// How the commands are written, for a reply that says so.
const USAGE: &str = "output list | add osc HOST:PORT [--keys KEY,…|all] [--rate N] [--events NAME,…|all|none] \
                     [--paused] | add files FOLDER [--paused] | add webhook URL [--events NAME,…|all] [--paused] | \
                     set ID key=value… | remove ID | pause ID | resume ID | test ID";

/// What a refusal to an assistant says (as `App::only_at_the_computer` does).
const NOT_FOR_ASSISTANTS: &str = "That is done at the computer, never by an AI assistant.";

/// Where a webhook's secret is kept in the system's store, under the output's id.
pub(super) const SECRET_SERVICE: &str = "SoftPresenter webhook";

/// A command refused, in words, with the code its reply carries (`commands::codes`). Words from
/// the settings' readers (`config`) say the command was written wrong, so they are `usage`.
#[derive(Debug)]
pub(super) struct Refused {
    pub code: Code,
    pub text: String,
}

impl Refused {
    fn new(code: Code, text: impl Into<String>) -> Refused {
        Refused { code, text: text.into() }
    }

    /// No output of the id asked for: `not_found`.
    pub(super) fn no_output(id: &str) -> Refused {
        Refused::new(
            Code::NotFound,
            tf("outputs.not_found", "There's no output {id}. See: sp output list", &[("id", id)]),
        )
    }

    /// As the reply says it; one for an output that isn't there names what was looked for
    /// (`data.param`), as every other command's does.
    pub(super) fn reply(self) -> Reply {
        let not_found = self.code == Code::NotFound;
        let mut reply = Reply::refused(self.code, self.text);
        if not_found {
            reply.put("param", json!("output"));
        }
        reply
    }
}

impl From<String> for Refused {
    fn from(text: String) -> Refused {
        Refused::new(Code::Usage, text)
    }
}

pub(super) fn run(outputs: &mut Outputs, words: &[String], asked: Asked) -> Result<Reply, Refused> {
    let verb = words.first().map(|word| word.to_ascii_lowercase()).unwrap_or_default();
    let rest = words.get(1..).unwrap_or_default();
    refuse_others(&verb, asked)?;
    match verb.as_str() {
        "" | "list" if rest.is_empty() => Ok(list(outputs, asked)),
        "add" | "set" | "remove" | "delete" | "pause" | "resume" => {
            let planned = plan(outputs, words, asked)?;
            carry_out(outputs, planned)
        }
        "test" => {
            // Its reply waits for the network: held by the app until `Outputs::hold_test` is done.
            let at = one_output(outputs, rest, asked)?;
            outputs.test_due = Some((outputs.configs[at].id.clone(), asked));
            Ok(Reply::done(String::new()))
        }
        _ => Err(usage().into()),
    }
}

/// Only the computer and a page signed in with the password do more than list the outputs.
fn refuse_others(verb: &str, asked: Asked) -> Result<(), Refused> {
    if asked == Asked::Assistant && !matches!(verb, "" | "list") {
        return Err(Refused::new(Code::RefusedAssistant, NOT_FOR_ASSISTANTS));
    }
    if asked == Asked::Device && !matches!(verb, "" | "list") {
        return Err(Refused::new(
            Code::RefusedRole,
            t("outputs.admin_only", "Outputs are set up at the computer, or from a page signed in with the password."),
        ));
    }
    Ok(())
}

/// A change to the outputs, found and not made. Its [`Debug`](std::fmt::Debug) names the output
/// alone: a webhook's address can hold a key.
#[derive(Clone)]
pub struct Planned {
    /// The output's id: for one to add, the id it gets.
    id: String,
    kind: Kind,
    /// The output as it was found; `None` for one to add.
    was: Option<OutputConfig>,
    change: Change,
}

#[derive(Clone)]
enum Change {
    /// The new output; a webhook's secret is made as it is added, and only its reply gives it.
    Add(Box<OutputConfig>),
    /// Its settings as they would be, and whether it gets a new secret, made then too.
    Set {
        config: Box<OutputConfig>,
        new_secret: bool,
    },
    Remove,
    Pause(bool),
}

impl std::fmt::Debug for Planned {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Planned").field("id", &self.id).finish_non_exhaustive()
    }
}

impl Planned {
    /// What it would do, for a person: the output's id and kind, never where it sends. A webhook's
    /// secret isn't made yet: the words say that the real call makes it.
    pub fn words(&self) -> String {
        let id: &[(&str, &str)] = &[("id", &self.id)];
        match &self.change {
            Change::Add(config) => {
                let named: &[(&str, &str)] = &[("id", &self.id), ("kind", self.kind.name())];
                let mut words = if config.paused {
                    tf("control.plan.output.add_paused", "Add the output {id} ({kind}), paused.", named)
                } else {
                    tf(
                        "control.plan.output.add",
                        "Add the output {id} ({kind}), and send through it from then on.",
                        named,
                    )
                };
                if self.kind == Kind::Webhook {
                    words.push(' ');
                    words.push_str(t("control.plan.output.secret", "Its secret is made then, and shown once."));
                }
                words
            }
            Change::Set { new_secret, .. } => {
                let mut words = tf("control.plan.output.set", "Change the settings of the output {id}.", id);
                if *new_secret {
                    words.push(' ');
                    words.push_str(t("control.plan.output.new_secret", "Its new secret is made then, and shown once."));
                }
                words
            }
            Change::Remove => tf("control.plan.output.remove", "Remove the output {id}.", id),
            Change::Pause(true) => {
                tf("control.plan.output.pause", "Pause the output {id}: it sends nothing until it is resumed.", id)
            }
            Change::Pause(false) => tf("control.plan.output.resume", "Send through the output {id} again.", id),
        }
    }

    /// The same for a program: the output's id and kind, whether it would be paused, and whether a
    /// secret would be made.
    pub fn data(&self) -> Value {
        let mut data = json!({"output": self.id, "kind": self.kind.word()});
        match &self.change {
            Change::Add(config) => {
                data["paused"] = json!(config.paused);
                data["new_secret"] = json!(self.kind == Kind::Webhook);
            }
            Change::Set { new_secret, .. } => data["new_secret"] = json!(new_secret),
            Change::Pause(paused) => data["paused"] = json!(paused),
            Change::Remove => {}
        }
        data
    }
}

/// What `output add|set|remove|pause|resume …` would change, asked by `asked` (`words`: those
/// after `output`), or its refusal. Only the words and the outputs as they are kept are read: a
/// folder isn't looked for and a host's name isn't looked up here, no secret is made, and the
/// system's store isn't asked, so what fails there is refused as it is carried out.
pub(super) fn plan(outputs: &Outputs, words: &[String], asked: Asked) -> Result<Planned, Refused> {
    let verb = words.first().map(|word| word.to_ascii_lowercase()).unwrap_or_default();
    let rest = words.get(1..).unwrap_or_default();
    refuse_others(&verb, asked)?;
    match verb.as_str() {
        "add" => to_add(outputs, rest, asked),
        "set" => to_set(outputs, rest, asked),
        "remove" | "delete" | "pause" | "resume" => {
            let was = &outputs.configs[one_output(outputs, rest, asked)?];
            let change = match verb.as_str() {
                "pause" => Change::Pause(true),
                "resume" => Change::Pause(false),
                _ => Change::Remove,
            };
            Ok(Planned { id: was.id.clone(), kind: was.kind, was: Some(was.clone()), change })
        }
        _ => Err(usage().into()),
    }
}

/// Makes the change planned; refused (`changed`), and nothing done, when the output isn't as it
/// was found.
pub(super) fn carry_out(outputs: &mut Outputs, planned: Planned) -> Result<Reply, Refused> {
    let Planned { id, kind, was, change } = planned;
    let at = outputs.configs.iter().position(|output| output.id == id);
    if at.map(|at| &outputs.configs[at]) != was.as_ref() {
        return Ok(crate::commands::values::moved(&id, "output"));
    }
    match (change, at) {
        (Change::Add(output), None) => {
            room_for_one(outputs)?;
            added(outputs, *output)
        }
        (Change::Set { config, new_secret }, Some(at)) => changed(outputs, at, *config, new_secret),
        (Change::Remove, Some(at)) => {
            outputs.configs.remove(at);
            if kind == Kind::Webhook
                && let Err(problem) = outputs.secrets.delete(SECRET_SERVICE, &id)
            {
                crate::applog::event("outputs", &format!("{id}: its secret couldn't be forgotten: {problem}"));
            }
            outputs.changed();
            Ok(Reply::with(tf("outputs.removed", "Removed {id}.", &[("id", &id)]), json!({"id": id})))
        }
        (Change::Pause(paused), Some(at)) => {
            outputs.configs[at].paused = paused;
            outputs.switched();
            let text = if paused {
                tf("outputs.paused", "Paused {id}: it sends nothing until it is resumed.", &[("id", &id)])
            } else {
                tf("outputs.resumed", "{id} sends again.", &[("id", &id)])
            };
            Ok(Reply::with(text, json!({"id": id, "paused": paused})))
        }
        _ => Ok(crate::commands::values::moved(&id, "output")),
    }
}

fn usage() -> String {
    tf("outputs.usage", "Write it as: {usage}", &[("usage", USAGE)])
}

/// A files output names a folder on the computer: never set up or changed from a page
/// (`refused_here`).
fn refuse_files_to_page(kind: Kind, asked: Asked) -> Result<(), Refused> {
    if kind == Kind::Files && asked == Asked::Page {
        return Err(Refused::new(Code::RefusedHere, crate::remote::policy::AtComputer::OutputFiles.words()));
    }
    Ok(())
}

/// The output named by the one word in `words`, by its id, as `config::normal_id` writes it.
fn one_output(outputs: &Outputs, words: &[String], asked: Asked) -> Result<usize, Refused> {
    let [word] = words else { return Err(usage().into()) };
    let at = find(outputs, word)?;
    refuse_files_to_page(outputs.configs[at].kind, asked)?;
    Ok(at)
}

fn find(outputs: &Outputs, word: &str) -> Result<usize, Refused> {
    let id = config::normal_id(word);
    outputs.configs.iter().position(|output| output.id == id).ok_or_else(|| Refused::no_output(&id))
}

/// Each output, as the computer sees it, or (for a page or an assistant) without where it sends
/// or what it sends.
fn list(outputs: &Outputs, asked: Asked) -> Reply {
    if outputs.configs.is_empty() {
        return Reply::with(t("outputs.none", "No outputs."), json!([]));
    }
    let outside = asked != Asked::Computer;
    let mut lines = Vec::new();
    let mut listed = Vec::new();
    for output in &outputs.configs {
        let state = outputs.state(output);
        let line = if outside {
            tf(
                "outputs.list.line_short",
                "{id}: {kind}, {state}",
                &[("id", &output.id), ("kind", output.kind.name()), ("state", &state.words)],
            )
        } else {
            tf(
                "outputs.list.line",
                "{id}: {kind} to {target}, {state}",
                &[
                    ("id", &output.id),
                    ("kind", output.kind.name()),
                    ("target", &output.shown_target()),
                    ("state", &state.words),
                ],
            )
        };
        lines.push(line);
        let mut entry = json!({
            "id": output.id,
            "kind": output.kind.word(),
            "paused": output.paused,
            "state": state.code,
            "trouble": state.trouble,
        });
        if !outside {
            entry["target"] = json!(output.shown_target());
            entry["from_page"] = json!(output.from_page);
            entry["state_text"] = json!(state.words);
            entry["sent"] = json!(state.sent);
            entry["dropped"] = json!(state.dropped);
            entry["last_sent_at"] = json!(state.last_sent_at);
            if output.kind == Kind::Osc {
                entry["keys"] = if output.keys.is_empty() { json!("all") } else { json!(output.keys) };
                entry["rate"] = json!(output.rate());
            }
            if output.kind != Kind::Files {
                entry["events"] = match &output.events {
                    None => json!("all"),
                    Some(events) if events.is_empty() => json!("none"),
                    Some(events) => json!(events),
                };
            }
        }
        listed.push(entry);
    }
    Reply::with(lines.join("\n"), Value::Array(listed))
}

/// The options after `add KIND TARGET`.
fn take_options(output: &mut OutputConfig, words: &[String]) -> Result<(), String> {
    let mut words = words.iter();
    while let Some(word) = words.next() {
        let lower = word.to_ascii_lowercase();
        let mut value = || words.next().map(String::as_str).ok_or_else(usage);
        match (lower.as_str(), output.kind) {
            ("--paused", _) => output.paused = true,
            ("--keys", Kind::Osc) => output.keys = config::parse_keys(value()?)?,
            ("--rate", Kind::Osc) => output.rate = Some(config::parse_rate(value()?)?),
            ("--events", Kind::Osc | Kind::Webhook) => output.events = config::parse_events(value()?, output.kind)?,
            _ => return Err(usage()),
        }
    }
    Ok(())
}

/// Refused when there are as many outputs as there can be.
fn room_for_one(outputs: &Outputs) -> Result<(), Refused> {
    if outputs.configs.len() >= config::MOST_OUTPUTS {
        let most = config::MOST_OUTPUTS.to_string();
        return Err(Refused::new(
            Code::Failed,
            tf("outputs.too_many", "There can be at most {most} outputs.", &[("most", &most)]),
        ));
    }
    Ok(())
}

/// `add KIND TARGET …`: the output as it would be.
fn to_add(outputs: &Outputs, words: &[String], asked: Asked) -> Result<Planned, Refused> {
    let [kind, target, options @ ..] = words else { return Err(usage().into()) };
    let kind = Kind::from_word(kind).ok_or_else(usage)?;
    refuse_files_to_page(kind, asked)?;
    room_for_one(outputs)?;
    let target = normal_target(kind, target, asked)?;
    let mut output = OutputConfig::new(config::free_id(kind, &outputs.configs), kind, target);
    // Where a page sends never turns out to be this computer (`reach::judge_from_page`).
    output.from_page = asked == Asked::Page;
    take_options(&mut output, options)?;
    output.check()?;
    Ok(Planned { id: output.id.clone(), kind, was: None, change: Change::Add(Box::new(output)) })
}

/// The output added, a webhook with its new secret, which this reply gives once.
fn added(outputs: &mut Outputs, output: OutputConfig) -> Result<Reply, Refused> {
    let kind = output.kind;
    let secret = if kind == Kind::Webhook { Some(keep_new_secret(outputs, &output.id)?) } else { None };
    let id = output.id.clone();
    let shown = output.shown_target();
    outputs.configs.push(output);
    outputs.changed();
    let mut data = json!({"id": id, "kind": kind.word(), "target": shown});
    let text = match &secret {
        Some(secret) => {
            data["secret"] = json!(secret);
            tf(
                "outputs.added_webhook",
                "Added {id}: webhook to {target}. Its secret signs each request and is shown only now: {secret}",
                &[("id", &id), ("target", &shown), ("secret", secret)],
            )
        }
        None => tf(
            "outputs.added",
            "Added {id}: {kind} to {target}.",
            &[("id", &id), ("kind", kind.name()), ("target", &shown)],
        ),
    };
    Ok(Reply::with(text, data))
}

/// A target as kept: an OSC address as `host:port`, a webhook's address written out again.
fn normal_target(kind: Kind, text: &str, asked: Asked) -> Result<String, Refused> {
    if asked != Asked::Computer {
        refuse_this_computer(kind, text)?;
    }
    Ok(match kind {
        Kind::Osc => {
            let (host, port) = config::osc_target(text)?;
            config::osc_target_text(&host, port)
        }
        Kind::Files => config::folder(text)?.to_string_lossy().into_owned(),
        Kind::Webhook => config::webhook_url(text)?.text(),
    })
}

/// Whether a host is written as this computer itself: `localhost`, a loopback address (however
/// written), or a number the address parser doesn't read but a system's resolver may (`127.1`).
fn this_computer(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase();
    if host == "localhost" || host.ends_with(".localhost") {
        return true;
    }
    match host.parse::<std::net::IpAddr>() {
        Ok(ip) => {
            let ip = match ip {
                std::net::IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, std::net::IpAddr::V4),
                v4 => v4,
            };
            ip.is_loopback() || ip.is_unspecified()
        }
        Err(_) => host
            .rsplit('.')
            .next()
            .is_some_and(|last| last.bytes().all(|b| b.is_ascii_digit()) || last.starts_with("0x")),
    }
}

/// From a page, an output doesn't send to this computer itself: its services that listen only
/// there are the computer's, and a test's answer would tell a page about them. Set up at the
/// computer, it may (Node-RED or a show program on the same computer): `refused_here`.
fn refuse_this_computer(kind: Kind, text: &str) -> Result<(), Refused> {
    let host = match kind {
        Kind::Osc => config::osc_target(text)?.0,
        Kind::Webhook => config::webhook_url(text)?.host,
        Kind::Files => return Ok(()),
    };
    if this_computer(&host) {
        return Err(Refused::new(
            Code::RefusedHere,
            t(
                "outputs.this_computer_page",
                "From the remote page, an output can't send to this computer itself: set that up at the computer.",
            ),
        ));
    }
    Ok(())
}

/// The hosts a remote page's `output add` or `output set` names for an OSC output or a webhook
/// (`HOST:PORT`, an address), with their ports: what is looked up before such a command is carried
/// out, on a thread of its own, for a name that turns out to be this computer
/// ([`refuse_page_target_here`]). None for any other command.
pub fn page_targets(args: &[String]) -> Vec<(String, u16)> {
    let word = |at: usize| args.get(at).map(|w| w.to_ascii_lowercase()).unwrap_or_default();
    if word(0) != "output" {
        return Vec::new();
    }
    let target = |kind: Kind, text: &str| match kind {
        Kind::Osc => config::osc_target(text).ok(),
        Kind::Webhook => config::webhook_url(text).ok().map(|url| (url.host, url.port)),
        Kind::Files => None,
    };
    match word(1).as_str() {
        "add" => {
            Kind::from_word(&word(2)).zip(args.get(3)).and_then(|(kind, text)| target(kind, text)).into_iter().collect()
        }
        "set" => {
            let Some(kind) = config::kind_of_id(&word(2)) else { return Vec::new() };
            args.iter()
                .skip(3)
                .filter_map(|setting| setting.split_once('='))
                .filter(|(key, _)| matches!(key.trim().to_ascii_lowercase().as_str(), "target" | "url"))
                .filter_map(|(_, value)| target(kind, value))
                .collect()
        }
        _ => Vec::new(),
    }
}

/// A remote page's `output add` or `output set` refused when a host it names resolves to this
/// computer, as one written so is (`refuse_this_computer`): its words, or `None`. It waits for the
/// network, so it runs on a thread of its own, never the app's; a name that isn't found is let by,
/// as what a name resolves to is judged again as each message is sent.
pub fn refuse_page_target_here(args: &[String], is_here: impl Fn(std::net::IpAddr) -> bool + Copy) -> Option<String> {
    page_targets(args).iter().any(|(host, port)| super::reach::resolves_here(host, *port, is_here)).then(|| {
        t(
            "outputs.this_computer_page",
            "From the remote page, an output can't send to this computer itself: set that up at the computer.",
        )
        .to_owned()
    })
}

/// [`refuse_page_target_here`] for this computer's own addresses, waiting at most `wait` for the
/// names to be looked up (on a thread of its own): one that takes longer is let by, as what it
/// resolves to is judged again as each message is sent.
pub fn refuse_page_target_here_within(args: &[String], wait: std::time::Duration) -> Option<String> {
    let (found, said) = std::sync::mpsc::channel();
    let args = args.to_vec();
    std::thread::Builder::new()
        .name("output name lookup".into())
        .spawn(move || {
            let _ = found.send(refuse_page_target_here(&args, super::reach::is_this_computer));
        })
        .ok()?;
    said.recv_timeout(wait).ok().flatten()
}

/// A new secret for a webhook, kept in the system's store under its id before it is shown.
fn keep_new_secret(outputs: &Outputs, id: &str) -> Result<String, Refused> {
    use aws_lc_rs::rand::SecureRandom;
    let mut bytes = [0u8; 32];
    aws_lc_rs::rand::SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| Refused::new(Code::Failed, t("outputs.no_random", "A secret couldn't be made. Try again.")))?;
    let secret = format!("spwh_{}", bytes.iter().map(|byte| format!("{byte:02x}")).collect::<String>());
    outputs.secrets.set(SECRET_SERVICE, id, &secret).map_err(|problem| Refused::new(Code::Failed, problem))?;
    Ok(secret)
}

/// `set ID key=value…`: the settings of the output's kind as they would be, all of them or none.
fn to_set(outputs: &Outputs, words: &[String], asked: Asked) -> Result<Planned, Refused> {
    let [word, settings @ ..] = words else { return Err(usage().into()) };
    if settings.is_empty() {
        return Err(usage().into());
    }
    let was = &outputs.configs[one_output(outputs, std::slice::from_ref(word), asked)?];
    let mut output = was.clone();
    let mut new_secret = false;
    for setting in settings {
        let (key, value) = setting.split_once('=').ok_or_else(|| settings_problem(&output))?;
        match (key.trim().to_ascii_lowercase().as_str(), output.kind) {
            ("target", Kind::Osc) | ("folder", Kind::Files) | ("url", Kind::Webhook) => {
                output.target = normal_target(output.kind, value, asked)?;
                // Whoever chose where it sends: a page's never turns out to be this computer.
                output.from_page = asked == Asked::Page;
            }
            ("keys", Kind::Osc) => output.keys = config::parse_keys(value)?,
            ("rate", Kind::Osc) => output.rate = Some(config::parse_rate(value)?),
            ("events", Kind::Osc | Kind::Webhook) => output.events = config::parse_events(value, output.kind)?,
            ("secret", Kind::Webhook) if value.trim().eq_ignore_ascii_case("new") => new_secret = true,
            _ => return Err(settings_problem(&output).into()),
        }
    }
    output.check()?;
    let change = Change::Set { config: Box::new(output), new_secret };
    Ok(Planned { id: was.id.clone(), kind: was.kind, was: Some(was.clone()), change })
}

/// The output at `at` given its settings as planned, with a new secret when one was asked for,
/// which this reply gives once.
fn changed(outputs: &mut Outputs, at: usize, output: OutputConfig, new_secret: bool) -> Result<Reply, Refused> {
    let secret = if new_secret { Some(keep_new_secret(outputs, &output.id)?) } else { None };
    let id = output.id.clone();
    outputs.configs[at] = output;
    if secret.is_some() {
        // Its thread keeps the secret it read: started again, it signs with the new one.
        outputs.restart(&id);
    }
    outputs.changed();
    Ok(match secret {
        Some(secret) => Reply::with(
            tf(
                "outputs.new_secret",
                "Changed {id}. Its new secret is shown only now: {secret}",
                &[("id", &id), ("secret", &secret)],
            ),
            json!({"id": id, "secret": secret}),
        ),
        None => Reply::with(tf("outputs.changed", "Changed {id}.", &[("id", &id)]), json!({"id": id})),
    })
}

fn settings_problem(output: &OutputConfig) -> String {
    let keys = match output.kind {
        Kind::Osc => "target=HOST:PORT keys=KEY,…|all rate=N events=NAME,…|all|none",
        Kind::Files => "folder=FOLDER",
        Kind::Webhook => "url=URL events=NAME,…|all secret=new",
    };
    tf("outputs.set_problem", "{id} takes: {keys}", &[("id", &output.id), ("keys", keys)])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Outputs in a folder of their own, their secrets in a test store there.
    fn outputs(name: &str) -> (Outputs, std::path::PathBuf) {
        let folder = crate::test_folder::folder().join(format!("sp-outputs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a folder");
        let mut outputs = Outputs::start(folder.clone(), || {});
        outputs.secrets = crate::secrets::Store::TestCopy(folder.clone());
        (outputs, folder)
    }

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_owned).collect()
    }

    fn run_line(outputs: &mut Outputs, line: &str, asked: Asked) -> Reply {
        outputs.command(&words(line), asked)
    }

    fn files_folder() -> &'static str {
        if cfg!(windows) { "C:\\Stream" } else { "/srv/stream" }
    }

    #[test]
    fn outputs_are_added_listed_changed_paused_and_removed() {
        let (mut outputs, folder) = outputs("commands");
        let added = run_line(&mut outputs, "add osc 192.168.1.20:8000 --keys song,words --rate 20", Asked::Computer);
        assert!(added.ok, "{}", added.text);
        assert_eq!(added.data["id"], "osc-1");
        let added = run_line(&mut outputs, &format!("add files {}", files_folder()), Asked::Computer);
        assert!(added.ok, "{}", added.text);
        assert_eq!(added.data["id"], "files-1");
        let listed = run_line(&mut outputs, "list", Asked::Computer);
        assert!(listed.text.contains("osc-1") && listed.text.contains("192.168.1.20:8000"), "{}", listed.text);
        assert_eq!(listed.data[0]["keys"], json!(["song", "words"]));
        assert_eq!(listed.data[0]["rate"], 20);
        let changed = run_line(&mut outputs, "set osc-1 rate=5 keys=all", Asked::Computer);
        assert!(changed.ok, "{}", changed.text);
        assert_eq!(outputs.configs[0].rate, Some(5));
        assert!(outputs.configs[0].keys.is_empty());
        assert!(!run_line(&mut outputs, "set osc-1 folder=/tmp", Asked::Computer).ok, "a setting of another kind");
        assert!(!run_line(&mut outputs, "set osc-1 rate=99", Asked::Computer).ok);
        assert_eq!(outputs.configs[0].rate, Some(5), "all or nothing");
        assert!(run_line(&mut outputs, "pause OSC-1", Asked::Computer).ok);
        assert!(outputs.configs[0].paused);
        assert!(run_line(&mut outputs, "resume osc-1", Asked::Computer).ok);
        assert!(!outputs.configs[0].paused);
        assert!(run_line(&mut outputs, "remove osc-1", Asked::Computer).ok);
        let gone = run_line(&mut outputs, "remove osc-1", Asked::Computer);
        assert!(!gone.ok, "gone");
        assert_eq!((gone.code.as_deref(), &gone.data["param"]), (Some("not_found"), &json!("output")));
        let outside = run_line(&mut outputs, "add osc 8.8.8.8:53", Asked::Computer);
        assert!(!outside.ok, "outside the network");
        // A command written wrong, a bad address among them, is `usage`.
        assert_eq!(outside.code.as_deref(), Some("usage"));
        for line in ["add osc nowhere", "add webhook ftp://x", "set files-1 rate=5", "frobnicate", "remove"] {
            assert_eq!(run_line(&mut outputs, line, Asked::Computer).code.as_deref(), Some("usage"), "{line}");
        }
        assert!(!run_line(&mut outputs, "add folder /srv/x", Asked::Computer).ok, "no other word for a kind");
        assert!(!run_line(&mut outputs, "add osc 10.0.0.2:9 --frobnicate", Asked::Computer).ok);
        outputs.stop();
        outputs.saver().wait();
        let loaded = config::load(&folder);
        assert_eq!(loaded.outputs.len(), 1, "saved");
        assert_eq!(loaded.outputs[0].id, "files-1");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn this_computer_is_told_by_how_it_is_written() {
        for host in [
            "localhost",
            "a.localhost",
            "127.0.0.1",
            "127.9.9.9",
            "::1",
            "[::1]",
            "::ffff:127.0.0.1",
            "127.1",
            "0x7f.1",
            "0.0.0.0",
        ] {
            assert!(this_computer(host), "{host}");
        }
        for host in ["192.168.1.20", "desk", "desk.local", "hooks.example.org", "fe80::1", "10.0.0.1"] {
            assert!(!this_computer(host), "{host}");
        }
    }

    /// Where a page's output sends is kept as the page's, and judged so as it is sent; the
    /// computer choosing it again makes it the computer's.
    #[test]
    fn where_a_page_chose_is_kept_as_the_pages() {
        let (mut outputs, folder) = outputs("from-page");
        assert!(run_line(&mut outputs, "add osc 192.168.1.30:9000", Asked::Page).ok);
        assert!(run_line(&mut outputs, "add osc 192.168.1.31:9000", Asked::Computer).ok);
        assert!(outputs.configs[0].from_page && !outputs.configs[1].from_page);
        assert!(run_line(&mut outputs, "set osc-1 rate=5", Asked::Computer).ok);
        assert!(outputs.configs[0].from_page, "the page chose where it sends");
        assert!(run_line(&mut outputs, "set osc-1 target=192.168.1.32:9000", Asked::Computer).ok);
        assert!(!outputs.configs[0].from_page, "the computer chose again");
        assert!(run_line(&mut outputs, "set osc-2 target=192.168.1.33:9000", Asked::Page).ok);
        assert!(outputs.configs[1].from_page);
        assert_eq!(run_line(&mut outputs, "list", Asked::Computer).data[1]["from_page"], true);
        outputs.stop();
        outputs.saver().wait();
        let loaded = config::load(&folder);
        assert_eq!(loaded.outputs.iter().map(|output| output.from_page).collect::<Vec<_>>(), [false, true], "kept");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Before a page's command is carried out, the hosts it names are looked up: one that is this
    /// computer is refused as one written so is; a name not found is let by.
    #[test]
    fn a_pages_name_that_is_this_computer_is_refused_before_it_is_added() {
        let w = |line: &str| words(line);
        assert_eq!(page_targets(&w("output add osc desk.local:9000 --rate 5")), [("desk.local".to_owned(), 9000)]);
        assert_eq!(page_targets(&w("output add webhook https://studio.lan/hook")), [("studio.lan".to_owned(), 443)]);
        assert_eq!(page_targets(&w("output set osc-1 rate=5 target=desk:9001")), [("desk".to_owned(), 9001)]);
        assert_eq!(
            page_targets(&w("output set webhook-2 url=http://nr.local:1880/x")),
            [("nr.local".to_owned(), 1880)]
        );
        for none in ["output add files /srv/x", "output set osc-1 rate=5", "output list", "next", "output add osc"] {
            assert!(page_targets(&w(none)).is_empty(), "{none}");
        }
        let here = |ip: std::net::IpAddr| ip.is_loopback();
        let refused = crate::i18n::with_language(crate::i18n::Language::English, || {
            refuse_page_target_here(&w("output add osc localhost:9000"), here)
        });
        assert!(refused.is_some_and(|words| words.contains("this computer")));
        assert_eq!(refuse_page_target_here(&w("output add osc no-such-desk.invalid:9000"), here), None, "not found");
        assert_eq!(refuse_page_target_here(&w("output set osc-1 rate=5"), here), None);
    }

    #[test]
    fn a_webhooks_secret_is_shown_once_and_kept_in_the_store() {
        let (mut outputs, folder) = outputs("secret");
        let added =
            run_line(&mut outputs, "add webhook https://hooks.example.org/sp --events slide.*", Asked::Computer);
        assert!(added.ok, "{}", added.text);
        let secret = added.data["secret"].as_str().expect("the secret").to_owned();
        assert!(secret.starts_with("spwh_") && secret.len() == 69, "{secret}");
        assert!(added.text.contains(&secret));
        let kept = outputs.secrets.get(SECRET_SERVICE, "webhook-1").expect("read");
        assert_eq!(kept.as_deref(), Some(secret.as_str()));
        // Never in the settings file, never in a list.
        outputs.stop();
        outputs.saver().wait();
        let file = std::fs::read_to_string(config::path_in(&folder)).expect("saved");
        assert!(!file.contains(&secret));
        let listed = run_line(&mut outputs, "list", Asked::Computer);
        assert!(!listed.text.contains(&secret) && !listed.data.to_string().contains(&secret));
        // A new one in its place, then forgotten with the output.
        let renewed = run_line(&mut outputs, "set webhook-1 secret=new", Asked::Computer);
        let new = renewed.data["secret"].as_str().expect("a new secret").to_owned();
        assert_ne!(new, secret);
        assert_eq!(outputs.secrets.get(SECRET_SERVICE, "webhook-1").expect("read").as_deref(), Some(new.as_str()));
        assert!(run_line(&mut outputs, "remove webhook-1", Asked::Computer).ok);
        assert_eq!(outputs.secrets.get(SECRET_SERVICE, "webhook-1").expect("read"), None);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// The webhook's thread keeps the secret it read: a new one starts it again, so the old
    /// secret stops signing at once.
    #[test]
    fn a_new_secret_starts_the_webhook_again() {
        let (mut outputs, folder) = outputs("restart");
        assert!(run_line(&mut outputs, "add webhook https://hooks.example.org/sp", Asked::Computer).ok);
        let before = outputs.runners[0].inbox.clone();
        assert!(run_line(&mut outputs, "set webhook-1 events=slide.*", Asked::Computer).ok);
        let changed = outputs.runners[0].inbox.clone();
        assert!(!std::sync::Arc::ptr_eq(&before, &changed), "changed settings start it again");
        assert!(run_line(&mut outputs, "set webhook-1 secret=new", Asked::Computer).ok);
        assert!(changed.wait(None).is_none(), "the old thread was stopped");
        assert!(!std::sync::Arc::ptr_eq(&changed, &outputs.runners[0].inbox), "a new one runs");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Behind the policy: a page never adds or touches a files output, and sees no targets; an
    /// assistant only lists.
    #[test]
    fn pages_and_assistants_are_refused_here_too() {
        let (mut outputs, folder) = outputs("asked");
        assert!(run_line(&mut outputs, &format!("add files {}", files_folder()), Asked::Computer).ok);
        assert!(run_line(&mut outputs, "add webhook https://hooks.example.org/token123", Asked::Computer).ok);
        let at_computer = crate::remote::policy::AtComputer::OutputFiles.words();
        for line in [
            format!("add files {}", files_folder()),
            "set files-1 folder=/etc".to_owned(),
            "remove files-1".to_owned(),
            "pause files-1".to_owned(),
            "resume files-1".to_owned(),
            "test files-1".to_owned(),
        ] {
            let reply = run_line(&mut outputs, &line, Asked::Page);
            assert!(!reply.ok && reply.text == at_computer, "{line}: {}", reply.text);
            assert_eq!(reply.code.as_deref(), Some("refused_here"), "{line}");
        }
        assert!(run_line(&mut outputs, "add osc 192.168.1.30:9000", Asked::Page).ok, "the admin's page may");
        // Not to this computer itself, however it is written.
        for line in [
            "add osc 127.0.0.1:9000",
            "add osc localhost:9000",
            "add osc [::1]:9000",
            "add osc 127.1:9000",
            "add webhook http://localhost:1880/hook",
            "add webhook https://127.0.0.1/hook",
            "add webhook https://[::ffff:127.0.0.1]/hook",
            "set osc-1 target=127.0.0.1:9000",
        ] {
            let reply = run_line(&mut outputs, line, Asked::Page);
            assert!(!reply.ok && reply.text.contains("this computer"), "{line}: {}", reply.text);
            assert_eq!(reply.code.as_deref(), Some("refused_here"), "{line}");
        }
        assert!(run_line(&mut outputs, "pause webhook-1", Asked::Page).ok);
        // A test is held for the app to send its reply when it is done.
        assert!(run_line(&mut outputs, "test osc-1", Asked::Page).ok);
        assert_eq!(outputs.take_test_due(), Some(("osc-1".to_owned(), Asked::Page)));
        let missing = run_line(&mut outputs, "test osc-9", Asked::Computer);
        assert!(!missing.ok);
        assert_eq!((missing.code.as_deref(), &missing.data["param"]), (Some("not_found"), &json!("output")));
        assert_eq!(outputs.take_test_due(), None);
        for line in ["add osc 192.168.1.30:9000", "pause osc-1", "remove webhook-1", "set osc-1 rate=5", "test osc-1"] {
            let reply = run_line(&mut outputs, line, Asked::Assistant);
            assert!(!reply.ok && reply.text == NOT_FOR_ASSISTANTS, "{line}");
            assert_eq!(reply.code.as_deref(), Some("refused_assistant"), "{line}");
            // A device paired, or a Stream Deck's key, whatever role let it by: never the admin.
            let reply = crate::i18n::with_language(crate::i18n::Language::English, || {
                run_line(&mut outputs, line, Asked::Device)
            });
            assert!(!reply.ok && reply.text.contains("signed in with the password"), "{line}: {}", reply.text);
            assert_eq!(reply.code.as_deref(), Some("refused_role"), "{line}");
        }
        assert_eq!(outputs.take_test_due(), None, "no test held for a device");
        for asked in [Asked::Page, Asked::Device, Asked::Assistant] {
            let listed = run_line(&mut outputs, "list", asked);
            assert!(listed.ok);
            let shown = format!("{} {}", listed.text, listed.data);
            assert!(!shown.contains("stream") && !shown.contains("Stream"), "{shown}");
            assert!(!shown.contains("hooks.example.org") && !shown.contains("192.168.1.30"), "{shown}");
            assert!(listed.data[0].get("target").is_none());
        }
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Each change: planned, it changes nothing, makes no secret and says nothing of where the
    /// output sends; carried out twice, it is refused the second time, as the output has changed.
    #[test]
    fn a_change_is_planned_then_made_and_a_stale_one_is_refused() {
        let (mut outputs, folder) = outputs("plan");
        for (line, id) in [
            ("add osc 192.168.250.20:9000 --paused", "osc-1"),
            ("add webhook https://hooks.example.org/x/k3y0123456789abcdef --paused", "webhook-1"),
            ("set osc-1 rate=7", "osc-1"),
            ("set webhook-1 url=https://hooks.example.org/y/k3y0123456789abcdef", "webhook-1"),
            ("remove webhook-1", "webhook-1"),
            ("remove osc-1", "osc-1"),
        ] {
            let (before, secret) = (outputs.configs.clone(), outputs.secrets.get(SECRET_SERVICE, id).ok());
            let planned =
                outputs.plan(&words(line), Asked::Computer).unwrap_or_else(|no| panic!("{line}: {}", no.text));
            assert!(outputs.configs == before, "{line}: planning it changed the outputs");
            assert_eq!(outputs.secrets.get(SECRET_SERVICE, id).ok(), secret, "{line}: a secret made or lost");
            let said = format!("{} {} {planned:?}", planned.words(), planned.data());
            assert!(said.contains(id) && !["k3y", "example", "192."].iter().any(|word| said.contains(word)), "{said}");
            let done = outputs.carry_out(planned.clone());
            assert!(done.ok, "{line}: {}", done.text);
            let after = outputs.configs.clone();
            let again = outputs.carry_out(planned);
            assert_eq!((again.code.as_deref(), &again.data["moved"]), (Some("changed"), &json!(["output"])), "{line}");
            assert!(outputs.configs == after, "{line}: nothing done");
        }
        outputs.stop();
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A plan is refused for each caller as the change itself is, with the same words and code,
    /// whether the output is there or not.
    #[test]
    fn a_plan_is_refused_for_its_caller_as_the_change_is() {
        let (mut outputs, folder) = outputs("plan-callers");
        assert!(run_line(&mut outputs, "add osc 192.168.250.20:9000 --paused", Asked::Computer).ok);
        assert!(run_line(&mut outputs, &format!("add files {} --paused", files_folder()), Asked::Computer).ok);
        for asked in [Asked::Computer, Asked::Page, Asked::Device, Asked::Assistant] {
            for line in [
                "add osc localhost:9000".to_owned(),
                format!("add files {}", files_folder()),
                "set osc-1 rate=99".to_owned(),
                "set osc-9 rate=5".to_owned(),
                "set files-1 zzz=1".to_owned(),
                "pause files-9".to_owned(),
                "remove osc-9".to_owned(),
            ] {
                let planned = outputs.plan(&words(&line), asked);
                let real = run_line(&mut outputs, &line, asked);
                match planned {
                    Err(refused) => {
                        assert_eq!((refused.code, refused.text), (real.code, real.text), "{asked:?}: {line}");
                    }
                    Ok(_) => assert!(real.ok, "{asked:?}: {line}: {}", real.text),
                }
            }
        }
        outputs.stop();
        let _ = std::fs::remove_dir_all(&folder);
    }
}
