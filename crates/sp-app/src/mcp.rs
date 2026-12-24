//! AI assistants (MCP): `sp mcp`, a Model Context Protocol server in the app's own program, so
//! an assistant such as Claude can see what is on the screens, find songs and Bible passages,
//! prepare playlists and, when the person at the computer allows it and says yes each time, run
//! the screens. docs/mcp.md says how to connect one, what each tool does and what is refused.
//!
//! - `protocol`: the server, in the `sp mcp` process: JSON-RPC over its standard input and
//!   output, the protocol's revisions, questions (elicitation) and long jobs (tasks).
//! - `tools`: the tools, each one or a few `sp` commands, and the questions they ask.
//! - `skills`: the two skills it serves (MCP's Skills extension).
//! - `policy`: the app's side: which commands an assistant may send, and what each needs.
//! - `untrusted`: which facts in a tool's result hold words from the library or people, marked.
//! - `confirm`: the person's yes in SoftPresenter's window, for what can't be undone and, while
//!   Live lock is on, each change to the screens.
//! - `pane`: Settings › AI assistants (MCP).
//! - `connect`: adding SoftPresenter to Claude Desktop and Claude Code with one click (the card's
//!   buttons) or one command (`sp mcp connect|disconnect|status`).
//!
//! The server reaches the running app through the control socket, as `sp` does, marking each
//! request as an assistant's (`control::McpCall`); `App::mcp_control` checks it against the
//! switches and the policy before anything is done, and logs each one as `[mcp]` without its
//! words.

pub mod audit;
mod by_itself;
pub(crate) mod confirm;
pub mod connect;
mod grant;
mod outlook;
pub mod pane;
pub mod policy;
mod protocol;
mod skills;
mod tools;
mod untrusted;

pub(crate) use grant::OPENS_A_MIC;
pub use policy::Switches;
pub use protocol::serve;
#[cfg(test)]
pub(crate) use tools::WINDOW_MOST;
pub(crate) use tools::{formats_text, plain_line, quoted_in_window, quoted_name};

use crate::commands::codes::Code;
use crate::control::revs::Reader;
use crate::control::{Incoming, McpCall, Reply};

/// Where the switches are kept: `ai-assistants.json` in the data folder.
fn switches_file() -> Option<std::path::PathBuf> {
    crate::bible_store::data_dir().map(|dir| dir.join("ai-assistants.json"))
}

/// What `ai-assistants.json` keeps: the two switches, and whether Full control is the choice,
/// with the computer it was chosen on ([`this_computer`]). Full control is written there only by
/// the window's own question (`pane::View`), and taken out by Revoke, Stop assistants and another
/// level; no command, page or assistant writes the file, and `settings set` has no key for it.
/// Read again only as the app starts, and then said in the notices (`pane::View::load`): on again
/// on the computer it was chosen on, and off on any other (the data folder can be synced or
/// copied to another computer, the choice with it), where the file is left as it is.
#[derive(Debug, Default, PartialEq, Eq, serde::Serialize)]
struct Kept {
    #[serde(flatten)]
    switches: Switches,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    full_control: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    computer: Option<String>,
}

impl Kept {
    /// The file's words: the switches as they are read, and Full control only as
    /// `"full_control": true` (any other value, or none, is not the choice, and leaves the
    /// switches as they are), with the computer it names.
    fn read(text: &str) -> Kept {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else { return Kept::default() };
        Kept {
            switches: serde_json::from_value(value.clone()).unwrap_or_default(),
            full_control: value.get("full_control") == Some(&serde_json::Value::Bool(true)),
            computer: value.get("computer").and_then(serde_json::Value::as_str).map(str::to_owned),
        }
    }
}

/// This computer, as a kept choice of Full control is tied to it, and what is switched on of the
/// studio's gear (`gear::here`): a hash of the operating system's own id for it (the Mac's hardware UUID, Windows's MachineGuid, Linux's machine-id),
/// never the id itself; `None` when none can be read. In a test copy,
/// `SOFTPRESENTER_COMPUTER_TEST` stands in for the id (a second computer, in a test).
pub(crate) fn this_computer() -> Option<String> {
    use sha2::Digest;
    static READ: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    let id = crate::testing_aids::var("SOFTPRESENTER_COMPUTER_TEST").or_else(|| READ.get_or_init(system_id).clone())?;
    let id = id.trim();
    if id.is_empty() {
        return None;
    }
    let hash = sha2::Sha256::digest(format!("SoftPresenter: Full control kept on this computer\n{id}"));
    Some(hash.iter().take(16).map(|byte| format!("{byte:02x}")).collect())
}

/// The operating system's own id for this computer, if it can be read.
fn system_id() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        // `"IOPlatformUUID" = "…"`: the hardware's, the same for every user and after a reinstall.
        let out = std::process::Command::new("/usr/sbin/ioreg")
            .args(["-rd1", "-c", "IOPlatformExpertDevice"])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text.lines().find(|line| line.contains("\"IOPlatformUUID\""))?;
        line.split('"').nth(3).map(str::to_owned)
    }
    #[cfg(windows)]
    {
        sp_winapi::machine_text("SOFTWARE\\Microsoft\\Cryptography", "MachineGuid")
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        ["/etc/machine-id", "/var/lib/dbus/machine-id"]
            .iter()
            .find_map(|path| std::fs::read_to_string(path).ok())
            .map(|id| id.trim().to_owned())
    }
    #[cfg(not(any(unix, windows)))]
    {
        None
    }
}

/// Whether Full control kept for the next start comes back on as SoftPresenter starts: on the
/// computer it was chosen on, or not (chosen on another computer, or this one can't be told
/// apart); `None` when it wasn't the choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeptHere {
    On,
    Elsewhere,
}

/// What the file keeps; nothing chosen when nothing was saved, or the file can't be read.
fn kept() -> Kept {
    switches_file()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .map(|text| Kept::read(&text))
        .unwrap_or_default()
}

/// Writes the file whole, for the next start.
fn keep(kept: &Kept) -> Result<(), String> {
    // A test draws the page and clicks its keys: it never writes this computer's settings.
    if cfg!(test) {
        return Ok(());
    }
    let path = switches_file().ok_or("Could not find where to keep settings on this computer.")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let partial = path.with_extension("json.part");
    std::fs::write(&partial, serde_json::to_string_pretty(kept).unwrap_or_default())
        .and_then(|()| std::fs::rename(&partial, &path))
        .map_err(|e| e.to_string())
}

/// Whether Full control was the choice when SoftPresenter last closed (chosen in the window, and
/// not taken back since), and whether on this computer.
pub fn full_control_kept() -> Option<KeptHere> {
    let kept = kept();
    if !kept.full_control {
        return None;
    }
    let here = kept.computer.is_some() && kept.computer == this_computer();
    Some(if here { KeptHere::On } else { KeptHere::Elsewhere })
}

/// Keeps whether Full control is the choice, with the switches it goes back to, and this
/// computer, the one it comes back on.
pub fn keep_full_control(switches: Switches, on: bool) -> Result<(), String> {
    // A test draws the page and clicks its keys: it never asks which computer this is.
    if cfg!(test) {
        return Ok(());
    }
    keep(&Kept { switches, full_control: on, computer: if on { this_computer() } else { None } })
}

impl Switches {
    /// The switches as last saved; both off when nothing was saved, or the file can't be read.
    pub fn load() -> Switches {
        kept().switches
    }

    /// Keeps the switches for the next start, with Full control not the choice (choosing a level
    /// ends it).
    pub fn save(self) -> Result<(), String> {
        keep(&Kept { switches: self, full_control: false, computer: None })
    }
}

/// A tool's name as the log shows it: the letters a tool's name is made of, at most 48 of them
/// (the server is the app's own, but what it says is still only words from another program).
fn shown_tool(tool: &str) -> String {
    let kept: String = tool
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | ' ' | ':'))
        .take(48)
        .collect();
    if kept.trim().is_empty() { "(unnamed)".to_owned() } else { kept }
}

/// The name in `agent hello NAME` (empty when none was given); `None` for any other command.
fn hello_name(args: &[String]) -> Option<&str> {
    match args {
        [agent, hello] if agent == "agent" && hello == "hello" => Some(""),
        [agent, hello, name] if agent == "agent" && hello == "hello" => Some(name),
        _ => None,
    }
}

/// The jobs an assistant's tools started (a Bible download), by number, with the tool: the log
/// says "started" when one starts and "done" or "failed" when it ends, however the assistant
/// waits for it (a task it may never ask about again, or the call waiting).
#[derive(Debug, Default)]
pub struct Jobs {
    started: Vec<(u64, String)>,
}

impl Jobs {
    /// Keeps a job a tool started; the log's line for it.
    fn started(&mut self, job: u64, tool: &str) -> String {
        self.started.push((job, tool.to_owned()));
        // As many as the app keeps jobs for.
        if self.started.len() > 50 {
            self.started.remove(0);
        }
        format!("{tool}: started (job {job})")
    }

    /// Keeps the jobs a reply says go on after it (a download, songs still being read, each pack of
    /// several); the log's line for each.
    fn started_by(&mut self, reply: &Reply, tool: &str) -> Vec<String> {
        if !reply.ok {
            return Vec::new();
        }
        let several = reply.data.get("jobs").and_then(serde_json::Value::as_array).into_iter().flatten();
        let jobs = reply.data.get("job").into_iter().chain(several).filter_map(serde_json::Value::as_u64);
        jobs.map(|job| self.started(job, tool)).collect()
    }

    /// The log's line for a job that ended, when a tool started it.
    pub fn ended(&mut self, job: u64, ok: bool) -> Option<String> {
        let at = self.started.iter().position(|(have, _)| *have == job)?;
        let (_, tool) = self.started.remove(at);
        Some(format!("{tool}: {} (job {job})", if ok { "done" } else { "failed" }))
    }
}

impl crate::App {
    /// Carries out a request from an AI assistant (`sp mcp`), once the switches and the policy
    /// allow it: with `check`, only says whether they would. Files are closed while it runs, as
    /// for a remote page. The log has the tool and the outcome, never the command's words.
    ///
    /// Who sent it is the session its token names (`mcp.session`, given at the hello), never what
    /// the request says of itself: for the assistants' log, the history (`By::Assistant`) and the
    /// window's notices. While Full control is the choice a request needs a session; at any level
    /// a token that names none is refused, and `sp mcp` says hello again.
    pub(crate) fn mcp_control(&mut self, el: &dyn crate::host::Host, incoming: Incoming) {
        let Incoming { request, mut reply } = incoming;
        reply.for_an_assistant();
        let mut call: McpCall = request.mcp.clone().unwrap_or_default();
        let tool = shown_tool(&call.tool);
        let now = std::time::Instant::now();
        // The level chosen in Settings › AI assistants: the two switches, and Full control, which
        // only the window's own question sets (`pane`).
        let level = self.running.as_ref().map(|running| {
            let view = &running.home_state.mcp;
            (view.switches, view.full_control())
        });
        // The session the token names, and nothing the request says of itself: a request with
        // none is named by no one (the log says "an assistant").
        let token = call.session.take().filter(|token| !token.is_empty());
        let session = self.running.as_mut().and_then(|running| running.home_state.mcp.session(token.as_deref(), now));
        call.session_id = session.as_ref().map(|who| who.id.clone());
        call.client = session.as_ref().map(|who| who.client.clone());
        // A refusal `sp mcp` made itself, for the assistants' log: one refusal line is added,
        // while assistants are let in (at any level), and nothing else is done. It comes only
        // this way, on the control socket with an assistant's `mcp` field, which pages, keys and
        // `run_command` never set.
        if let Some(refusal) = &call.refusal {
            let record = level
                .filter(|(switches, full)| switches.allowed || *full)
                .and_then(|_| audit::refusal_record(&call, refusal, &request.args, &tool));
            let answer = match record {
                Some(record) => {
                    audit::keep(&record);
                    Reply::done("Kept.")
                }
                None => Reply::refused(Code::RefusedAssistant, "Not kept."),
            };
            let _ = reply.send(answer);
            return;
        }
        // `agent hello NAME`, which `sp mcp` sends once when an assistant connects, from its own
        // greeting (the tool `hello`, which no tool an assistant calls is): a new session, whose
        // token goes back in the reply's data to that process alone; the window says who (a
        // notice), and it is told the level. The token is never in the reply's words, the log or
        // a notice.
        if let (Some((switches, full)), Some(name), "hello") = (level, hello_name(&request.args), call.tool.as_str()) {
            let made = (switches.allowed || full)
                .then(|| self.running.as_mut().map(|running| running.home_state.mcp.hello(name, now)))
                .flatten();
            let answer = match made {
                Some(Ok((token, who))) => {
                    self.assistant_heard(&who);
                    let word = self.running.as_ref().map_or("off", |running| running.home_state.mcp.level_word());
                    Reply::with("Hello.", serde_json::json!({ "level": word, "session": token.as_str(), "id": who.id }))
                }
                Some(Err(refused)) => refused.reply(),
                None => Reply::refused(Code::RefusedAssistant, policy::SWITCHED_OFF),
            };
            let _ = reply.send(answer);
            return;
        }
        // `agent goodbye`, which `sp mcp` sends as it ends (the tool `goodbye`, which no tool an
        // assistant calls is): the session its token names is over, and no other. It only takes a
        // session away, so no level is asked.
        if call.tool == "goodbye" && request.args == tools::GOODBYE {
            if let (Some(who), Some(running)) = (&session, self.running.as_mut()) {
                running.home_state.mcp.goodbye(who);
                running.home_window.request_redraw();
            }
            let _ = reply.send(Reply::done("Goodbye."));
            return;
        }
        // A dry run (`run_command` with `dry_run`): what the command would meet if it were sent
        // now, in the order it meets it: the decision at the level chosen, what it depends on
        // (`if_rev`), Hold and the session's rate (nothing taken from it), then one that would
        // wait on the person's yes in this window answers `needs_confirmation`, with the question
        // and no token; any other is the dry run itself (`control::dry`): a row's plan, or for
        // any other command what needs no change looked at. Nothing is carried out or asked, and
        // the window shows nothing; a refusal goes in the assistants' log, as a check's does. A
        // command `sp mcp` asks about (`tools::asks_itself`, at Full control too), or that the
        // decision lets by only with the person's yes, is said asked first.
        if request.is_dry_run() {
            let answer = match level {
                None => Reply::refused(Code::NotReady, "SoftPresenter is still starting; try again in a moment.")
                    .retry_after(std::time::Duration::from_secs(1)),
                // As for any request: a token that names no session, or none under Full control.
                Some((_, full)) if session.is_none() && (token.is_some() || full) => grant::no_session(),
                Some((switches, full)) => {
                    let unasked = McpCall { asked: false, ..call.clone() };
                    let asked = McpCall { asked: true, ..call.clone() };
                    let reader = Reader::Assistant { switches, full };
                    // What would wait on the person's yes in this window is said so, with the
                    // question it would ask, and no token: nothing is asked.
                    let in_window = |app: &Self, kind, asks_first| {
                        app.dry_run_window_yes(kind, &request.args, session.as_ref(), reader, asks_first)
                    };
                    // An assistant's `screen set` is carried out by its own rules
                    // (`mcp_screen_setup`), never by its row's plan: it is checked, not planned.
                    let tried = |app: &Self, kind, asks_first| match kind {
                        policy::Kind::SetsUp => {
                            app.dry_run_unplanned(&request.args, request.if_rev.as_ref(), asks_first, reader)
                        }
                        _ => app.dry_run(&request.args, request.if_rev.as_ref(), asks_first, reader),
                    };
                    // An assistant's, while it is planned as while it is carried out: what it may
                    // not change is refused in its plan.
                    self.mcp_call = true;
                    let decided = match policy::decide_at(switches, full, &request.args, &unasked) {
                        Ok(kind) => Ok((kind, tools::asks_itself(&request.args))),
                        Err(_) if let Ok(kind) = policy::decide_at(switches, full, &request.args, &asked) => {
                            Ok((kind, true))
                        }
                        Err(refused) => Err(refused),
                    };
                    let answer = match decided {
                        Ok((kind, asks_first)) => {
                            let refused = self
                                .refused_place(kind, &request.args, call.items_rev.as_deref())
                                .or_else(|| self.refused_by_if_rev(request.if_rev.as_ref(), reader))
                                .or_else(|| {
                                    let refused =
                                        self.mcp_refused_now(token.as_deref(), full, kind, &request.args, false, now);
                                    refused.map(|refused| refused.reply())
                                })
                                .map(|refused| crate::control::dry::marked(refused, crate::control::dry::KIND));
                            refused.or_else(|| in_window(self, kind, asks_first)).unwrap_or_else(|| {
                                let mut tried = tried(self, kind, asks_first);
                                // Which change it would take back: its session's newest.
                                if tried.ok && policy::first_word_is(&request.args, "undo") {
                                    let id = session.as_ref().map(|who| who.id.as_str());
                                    match self.assistant_undo_foreseen(id) {
                                        Ok(what) => {
                                            tried.text = format!(
                                                "This would undo {what}. Nothing was done: this was a dry run."
                                            );
                                            tried.put("would_undo", serde_json::json!(what));
                                        }
                                        Err(refused) => {
                                            tried = crate::control::dry::marked(refused, crate::control::dry::KIND);
                                        }
                                    }
                                }
                                tried
                            })
                        }
                        Err((code, why, word)) => {
                            crate::applog::event("mcp", &format!("{tool}: refused ({word})"));
                            crate::control::dry::refused(code, why)
                        }
                    };
                    self.mcp_call = false;
                    answer
                }
            };
            if !answer.ok && answer.code.as_deref() != Some(Code::NotReady.word()) {
                audit::keep(&audit::record(&call, &request.args, &tool, &answer));
            }
            let _ = reply.send(answer);
            return;
        }
        let decided = match level {
            // A token that names no session, at any level, and none at all while Full control is
            // the choice: hello again (nothing is done; `sp mcp` asks for a new token itself).
            Some((_, full)) if session.is_none() && (token.is_some() || full) => {
                Err((Code::RefusedAssistant, grant::NO_SESSION.to_owned(), "no session"))
            }
            Some((switches, full)) => policy::decide_at(switches, full, &request.args, &call),
            None => {
                Err((Code::NotReady, "SoftPresenter is still starting; try again in a moment.".to_owned(), "not ready"))
            }
        };
        // With Full control, the session that sends a request holds it: the window says so.
        if decided.is_ok()
            && !call.check
            && level.is_some_and(|(_, full)| full)
            && let Some(who) = &session
        {
            self.assistant_heard(who);
        }
        // A playlist or an item of one named by its place, with nothing that says as of when.
        if let Ok(kind) = &decided
            && let Some(refused) = self.refused_place(*kind, &request.args, call.items_rev.as_deref())
        {
            crate::applog::event("mcp", &format!("{tool}: not done (a number that may have moved)"));
            audit::keep(&audit::record(&call, &request.args, &tool, &refused));
            let _ = reply.send(refused);
            return;
        }
        // Done only if what it names is as the assistant read it (`if_rev`), and named only if it
        // may read it; a check carries nothing out, so it has nothing to compare.
        if decided.is_ok()
            && !call.check
            && let Some((switches, full)) = level
            && let Some(refused) = self.refused_by_if_rev(request.if_rev.as_ref(), Reader::Assistant { switches, full })
        {
            crate::applog::event("mcp", &format!("{tool}: not done (changed since it was read)"));
            let _ = reply.send(refused);
            return;
        }
        // Right before it is carried out (or said to be allowed): under Full control the grant,
        // the never-list, Hold and the session's rate (`grant::Grants::admit`, a check taking
        // nothing from the rate); below it, Hold. Both for what changes what is on the screens
        // (`App::changes_whats_up`): what puts something up, moves on or takes it off, a deletion,
        // a screen's setup, an edit to what is up.
        let mut retry_after_ms = None;
        let decided = decided.and_then(|kind| {
            let full = level.is_some_and(|(_, full)| full);
            match self.mcp_refused_now(token.as_deref(), full, kind, &request.args, !call.check, now) {
                Some(refusal) => {
                    retry_after_ms = refusal.retry_after_ms;
                    Err((refusal.code, refusal.text, refusal.code.word()))
                }
                None => Ok(kind),
            }
        });
        match decided {
            Err((code, why, word)) => {
                crate::applog::event("mcp", &format!("{tool}: refused ({word})"));
                let reply_now = if why == grant::NO_SESSION { grant::no_session() } else { Reply::refused(code, why) };
                let reply_now = match (code, retry_after_ms) {
                    (Code::NotReady, _) => reply_now.retry_after(std::time::Duration::from_secs(1)),
                    (_, Some(wait)) => reply_now.retry_after(std::time::Duration::from_millis(wait)),
                    _ => reply_now,
                };
                if code != Code::NotReady {
                    // Every refusal goes in the assistants' log, reads and checks too.
                    audit::keep(&audit::record(&call, &request.args, &tool, &reply_now));
                }
                let _ = reply.send(reply_now);
            }
            Ok(policy::Kind::SetsUp) if call.check => {
                // A refusal with its code, as a command's (`not_found`, `changed`; else `failed`).
                let checked = self.mcp_screen_setup(&request.args, &call);
                let _ = reply.send(checked.unwrap_or_else(|why| crate::control::refusal_of(why, "screen")));
            }
            Ok(_) if call.check => {
                // With the level the person chose, which `list_commands` asks for (`level`, the
                // word the hello gave; `screens` for an `sp mcp` older than it), and whether Hold
                // or Live lock is on, which that level's commands meet too.
                let screens = level.is_some_and(|(switches, full)| full || switches.screens);
                let view = self.running.as_ref().map(|running| &running.home_state.mcp);
                let mut said = serde_json::json!({
                    "screens": screens,
                    "level": view.map_or("off", |view| view.level_word()),
                    "hold": view.is_some_and(|view| view.held_since().is_some()),
                    "live_lock": view.is_some_and(|view| view.live_lock()),
                });
                // Of a step, what it would do now, which its question says (`next_slide`).
                if let Some(step) = self.step_foreseen(&request.args) {
                    said["step"] = step;
                }
                let _ = reply.send(Reply::with("Allowed.", said));
            }
            Ok(kind) => {
                // Last, once every other check let it by: the person's yes in this window for
                // what needs one (`confirm`: what can't be undone, and each change to the screens
                // while Live lock is on). Until then the assistant is told `needs_confirmation`,
                // with the question and its token; nothing is carried out.
                let reader = level.map_or(Reader::Computer, |(switches, full)| Reader::Assistant { switches, full });
                let args = match self.window_yes(kind, &request.args, &call, session.as_ref(), reader, now) {
                    Ok(args) => args,
                    Err(waiting) => {
                        // `ok`: there was nothing to change (Next at the end), so nobody was asked.
                        let word = waiting.code.as_deref().unwrap_or("nothing to change");
                        crate::applog::event("mcp", &format!("{tool}: not done yet ({word})"));
                        audit::keep(&audit::record(&call, &request.args, &tool, &waiting));
                        let _ = reply.send(waiting);
                        return;
                    }
                };
                self.keep_removed();
                let acting = crate::showstate::act_as(crate::showstate::Who::Assistant);
                // Each step it takes in the history is its session's, to undo by session.
                self.history.by = crate::By::Assistant {
                    session: session.as_ref().map(|who| who.id.clone()).unwrap_or_default(),
                    name: session.as_ref().map(|who| who.client.clone()).unwrap_or_default(),
                };
                // An assistant set up at this box is the room's admin, by the rule `sp` here
                // has (`room::follow`): while a main computer drives the room, its change to the
                // show takes the screens until the main's next change; its preparing doesn't.
                let asker = self.room_asker();
                let admitted = self.room_admitted(&args, asker);
                self.mcp_call = true;
                self.picture_reply_due = None;
                let answer = if kind == policy::Kind::SetsUp {
                    self.mcp_screen_setup(&args, &call).unwrap_or_else(|why| crate::control::refusal_of(why, "screen"))
                } else if policy::first_word_is(&args, "undo") {
                    // Its own session's newest change, never whoever's is newest (`redo` is
                    // refused in `policy::decide_full`).
                    self.assistant_undo(session.as_ref().map(|who| who.id.as_str()))
                } else {
                    self.command_from_outside(el, &args)
                };
                self.mcp_call = false;
                // What it took out goes in the history now, before any later change.
                self.keep_removed();
                self.history.by = crate::By::Computer;
                if kind != policy::Kind::Reads && !crate::control::only_reads(&args) {
                    crate::showstate::command_done(&args, answer.ok, answer.code.as_deref());
                }
                drop(acting);
                let changed = answer.ok && kind != policy::Kind::Reads;
                // `source test` is the computer's alone (`policy`): never held for an assistant.
                let answer = match self.source_test_due.take() {
                    Some(_) => {
                        Reply::refused(Code::RefusedHere, "That is done at the computer, never by an AI assistant.")
                    }
                    None => answer,
                };
                // Nor `output test` (refused before it is due; never held here either way).
                let answer = match self.output_test_due.take() {
                    Some(_) => {
                        Reply::refused(Code::RefusedHere, "That is done at the computer, never by an AI assistant.")
                    }
                    None => answer,
                };
                if let Some(ready) = self.ready_reply_due.take() {
                    // Reading isn't logged (as below); its reply comes when the check is done.
                    self.hold_ready_reply(ready, move |answer: Reply| {
                        let _ = reply.send(answer);
                    });
                    self.sync_screens_and_show_notices(el);
                    return;
                }
                let audio = self.audio_reply_due.take();
                let capture = self.capture_reply_due.take();
                let muted = self.mixer_reply_due.take().filter(|_| answer.ok && reply.waits_for_audio());
                let picture = self.picture_reply_due.take().filter(|_| answer.ok);
                let picture = picture.map(|id| (id, self.did_besides(&args, id)));
                // Songs being read, or a camera's permission being asked for.
                let brought = self.bringing.reply_due.take().filter(|due| answer.ok && due.page_waits);
                let saving = std::mem::take(&mut self.saves_due);
                let waits = audio.is_some() || capture.is_some() || muted.is_some() || picture.is_some();
                if waits || brought.is_some() || !saving.is_empty() {
                    // Its reply waits for the track, camera, sound desk, picture, songs or save while the window
                    // goes on.
                    let logged = kind != policy::Kind::Reads;
                    // Songs being read are a job: started now, and how it ended when it does,
                    // however long the reply waits for them (`finish_job`).
                    let started = match &brought {
                        Some(due) if logged => self.mcp_jobs.started_by(&due.late, &tool),
                        _ => Vec::new(),
                    };
                    for line in &started {
                        crate::applog::event("mcp", line);
                    }
                    let says_how = logged && started.is_empty();
                    let (call, args) = (call.clone(), request.args.clone());
                    // Carried out now, for the timing a tester may ask for (`cli_timing`).
                    let mut reply = reply;
                    let wait = reply.waits_for_audio();
                    if wait || capture.is_some() || picture.is_some() || brought.is_some() || !saving.is_empty() {
                        reply.held_from(std::time::Instant::now());
                    }
                    let send = move |answer: Reply| {
                        if says_how {
                            let outcome = if answer.ok { "done" } else { "not done" };
                            crate::applog::event("mcp", &format!("{tool}: {outcome}"));
                        }
                        if logged {
                            audit::keep(&audit::record(&call, &args, &tool, &answer));
                        }
                        let _ = reply.send(answer);
                    };
                    if let Some((picture, besides)) = picture {
                        self.hold_picture_reply(picture, answer, besides, false, send);
                    } else if let Some(due) = brought {
                        self.bringing.hold(due, false, send);
                    } else if let Some(track) = audio {
                        self.send_audio_reply(track, answer, wait, send);
                    } else if let Some(capture) = capture {
                        self.hold_capture_reply(capture, answer, send);
                    } else if let Some(muted) = muted {
                        self.hold_mixer_reply(muted, answer, send);
                    } else {
                        self.hold_saving_reply(saving, answer, send);
                    }
                } else {
                    // As for `sp`, reading isn't logged: a tool reads several times to find
                    // exactly what it names (before the person is even asked), and an assistant
                    // may look often. What reads is the policy's word, by the command's shape.
                    if kind != policy::Kind::Reads {
                        // A download goes on after the reply: started now, and how it ended when
                        // it does (`finish_job`).
                        let mut lines = self.mcp_jobs.started_by(&answer, &tool);
                        if lines.is_empty() {
                            lines.push(format!("{tool}: {}", if answer.ok { "done" } else { "not done" }));
                        }
                        for line in &lines {
                            crate::applog::event("mcp", line);
                        }
                        // What changes something goes in the assistants' log (`audit`), done or
                        // not; what only reads doesn't, as above.
                        audit::keep(&audit::record(&call, &request.args, &tool, &answer));
                    }
                    let _ = reply.send(answer);
                }
                if changed {
                    self.room_gate_after_command(&args, asker, admitted);
                }
                // A change reaches the screens now, not at the window's next redraw, and the
                // remote pages now, not once the window has been drawn for it (`run_control`).
                self.sync_screens_and_show_notices(el);
                if changed {
                    self.publish_remote_after_command();
                }
            }
        }
    }

    /// The refusal of an assistant's command that changes something and names a playlist by its
    /// place in the list without the order it was read in (`--rev`): after a reorder the place is
    /// another playlist's. Reading one goes on: its answer says which it is. `sp` and pages, whose
    /// person sees the list, are not asked for it. An item is refused so too ([`Self::refused_item`]).
    fn refused_place(&self, kind: policy::Kind, args: &[String], items_rev: Option<&str>) -> Option<Reply> {
        use crate::commands::{catalog, resolve, structured};
        let (args, rev) = crate::control::playlist_order_words(args);
        if kind == policy::Kind::Reads {
            return None;
        }
        let parsed = resolve::resolve(args)?;
        if rev.is_some() {
            return self.refused_item(&parsed, items_rev);
        }
        let named = |param: &catalog::Param| match crate::control::dry::bare(param) {
            catalog::Param::Name { key, of: catalog::Kind::Playlist } => Some(*key),
            _ => None,
        };
        let keys: Vec<&str> = parsed.spec.params.iter().filter_map(named).collect();
        if keys.is_empty() {
            return self.refused_item(&parsed, items_rev);
        }
        let list = &self.running.as_ref()?.home_state.services.list;
        let names: Vec<String> = list.iter().map(|playlist| playlist.name.clone()).collect();
        let place = |typed: &str| crate::control::names_a_place(&names, typed);
        let by_place = match structured::params_of(parsed.spec, &parsed.words) {
            Ok(params) => keys
                .iter()
                .filter_map(|key| params.get(*key))
                .any(|given| place(&given.as_str().map_or_else(|| given.to_string(), str::to_owned))),
            // Words that don't read as the row's (a name of two words, not quoted): any number
            // where a playlist may be named.
            Err(_) => crate::commands::playlists::named_loosely(&parsed, &keys).iter().any(|typed| place(typed)),
        };
        if by_place {
            return Some(Reply::refused(Code::BadRequest, crate::control::PLACE_WITHOUT_REV));
        }
        self.refused_item(&parsed, items_rev)
    }

    /// The refusal of an assistant's command on an item of a playlist: named by its number with no
    /// revision of the playlist it was read at (`items_rev`, or `--rev` with an `--aim`), or with
    /// one the playlist is no longer at. By its uid or title it needs none.
    fn refused_item(&self, parsed: &crate::commands::resolve::Parsed, items_rev: Option<&str>) -> Option<Reply> {
        use crate::commands::playlists;
        let named = playlists::item_named(parsed)?;
        let services = &self.running.as_ref()?.home_state.services;
        let at = match &named.playlist {
            None => services.front_at(),
            Some(typed) => {
                let names: Vec<String> = services.list.iter().map(|playlist| playlist.name.clone()).collect();
                let found = crate::control::find("playlist", &names, typed);
                crate::control::forget_noted();
                // One that isn't there is the command's own to refuse.
                found.ok()?
            }
        };
        let playlist = services.list.get(at)?;
        if let Some(given) = items_rev.or(named.rev.as_deref()) {
            return (given != playlist.rev()).then(|| {
                let mut reply = Reply::refused(Code::Changed, crate::control::ITEMS_MOVED);
                reply.put("moved", serde_json::json!(["playlists"]));
                reply
            });
        }
        let titles: Vec<String> = playlist.items.iter().map(|item| item.title().to_owned()).collect();
        playlists::named_by_place(&titles, &named.item)
            .then(|| Reply::refused(Code::BadRequest, crate::control::ITEM_PLACE_WITHOUT_REV))
    }

    /// Whether Hold or the session's rate refuses a command the decision let by, right before it
    /// is carried out (or a check or a dry run says it would be: `count` is then false, and
    /// nothing is taken from the rate).
    fn mcp_refused_now(
        &mut self,
        token: Option<&str>,
        full: bool,
        kind: policy::Kind,
        args: &[String],
        count: bool,
        now: std::time::Instant,
    ) -> Option<grant::Refusal> {
        let changes = self.changes_whats_up(kind, args);
        let live = changes != policy::Changes::Nothing;
        let view = &mut self.running.as_mut()?.home_state.mcp;
        let refused = match token {
            Some(token) if full => view.admit(token, args, live, count, now).err(),
            _ if live => view.hold_refusal(),
            _ => None,
        };
        refused.map(|mut refused| {
            // Nothing it names is on the screens: the refusal says why it is held all the same.
            if refused.code == Code::Held && changes == policy::Changes::ComesUp {
                refused.text = policy::HELD_COMES_UP.to_owned();
            }
            refused
        })
    }

    /// A session said hello, or sent a request while Full control is the choice: the window's
    /// notice, when it is news (`pane::View::heard_from_session`). One with full control is a
    /// warning that no page and no assistant can clear.
    fn assistant_heard(&mut self, who: &grant::Who) {
        let Some(running) = self.running.as_mut() else { return };
        let state = &mut running.home_state;
        if let Some(connected) = state.mcp.heard_from_session(who) {
            if connected.full {
                state.notices.secure(crate::notices::Kind::Warning, connected.words);
            } else {
                state.notices.info(connected.words);
            }
            running.home_window.request_redraw();
        }
    }

    /// True while a command that didn't come from the computer's own user runs (a remote
    /// page's, or an AI assistant's): the handlers that would open a file or folder, or say
    /// where the user's things are, don't then.
    pub(crate) fn outside_call(&self) -> bool {
        self.remote_call || self.mcp_call
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_is_logged_by_its_name_only() {
        assert_eq!(shown_tool("show_song"), "show_song");
        assert_eq!(shown_tool("resource softpresenter://status"), "resource softpresenter://status");
        assert_eq!(shown_tool("a\nb\u{202e}c"), "abc");
        assert_eq!(shown_tool(""), "(unnamed)");
        assert_eq!(shown_tool(&"x".repeat(100)).len(), 48);
    }

    /// A download an assistant started is logged as started, and as done or failed when it ends,
    /// once; a job no tool started (one from `sp` or the window) has no `[mcp]` line.
    #[test]
    fn an_assistants_download_is_logged_started_then_done_or_failed() {
        let mut jobs = Jobs::default();
        assert_eq!(jobs.started(3, "install_bible"), "install_bible: started (job 3)");
        assert_eq!(jobs.started(4, "install_bible"), "install_bible: started (job 4)");
        assert_eq!(jobs.ended(2, true), None, "not an assistant's");
        assert_eq!(jobs.ended(4, false), Some("install_bible: failed (job 4)".to_owned()));
        assert_eq!(jobs.ended(3, true), Some("install_bible: done (job 3)".to_owned()));
        assert_eq!(jobs.ended(3, true), None, "once");
        for job in 0..60 {
            jobs.started(job, "install_bible");
        }
        assert!(jobs.started.len() <= 50);
    }

    /// So is every other job a reply says goes on: songs still being read, and each pack of several.
    #[test]
    fn the_jobs_a_reply_leaves_going_are_an_assistants() {
        let mut jobs = Jobs::default();
        let going = |data| Reply::with("The songs are still being read.", data);
        let one = going(serde_json::json!({ "job": 5, "run": "a", "wait": true }));
        assert_eq!(jobs.started_by(&one, "run_command"), ["run_command: started (job 5)"]);
        let several = going(serde_json::json!({ "run": "a", "jobs": [6, 7] }));
        assert_eq!(jobs.started_by(&several, "run_command").len(), 2);
        assert_eq!(jobs.ended(5, false), Some("run_command: failed (job 5)".to_owned()));
        assert_eq!(jobs.ended(7, true), Some("run_command: done (job 7)".to_owned()));
        assert!(jobs.started_by(&Reply::done("Done."), "run_command").is_empty());
        assert!(jobs.started_by(&Reply { ok: false, ..one }, "run_command").is_empty());
    }

    #[test]
    fn a_hello_is_two_words_and_a_name() {
        let words = |list: &[&str]| list.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
        assert_eq!(hello_name(&words(&["agent", "hello", "claude-code"])), Some("claude-code"));
        assert_eq!(hello_name(&words(&["agent", "hello"])), Some(""));
        assert_eq!(hello_name(&words(&["agent", "hello", "a", "b"])), None);
        assert_eq!(hello_name(&words(&["agent", "grant", "a"])), None);
        assert_eq!(hello_name(&words(&["status"])), None);
    }

    /// The file keeps Full control beside the switches, as `full_control: true` only; it isn't one
    /// of the switches, and words it doesn't know choose nothing.
    #[test]
    fn the_file_keeps_full_control_beside_the_switches() {
        let read = Kept::read(r#"{"allowed": true, "screens": true, "full_control": true, "computer": "0a1b"}"#);
        let switches = Switches { allowed: true, screens: true };
        assert_eq!(read, Kept { switches, full_control: true, computer: Some("0a1b".to_owned()) });
        for other in [
            r#"{"allowed": true, "full": true, "level": "full"}"#,
            r#"{"allowed": true, "full_control": "yes"}"#,
            r#"{"allowed": true, "full_control": 1}"#,
        ] {
            let read = Kept::read(other);
            let switches = Switches { allowed: true, screens: false };
            assert_eq!(read, Kept { switches, full_control: false, computer: None }, "{other}");
        }
        assert_eq!(Kept::read("not json"), Kept::default());
        let switches: Switches = serde_json::from_str(r#"{"allowed": true, "full_control": true}"#).unwrap();
        assert_eq!(switches, Switches { allowed: true, screens: false });
        assert!(!serde_json::to_string(&switches).unwrap().contains("full"));
        let off = Kept { switches: Switches { allowed: true, screens: false }, full_control: false, computer: None };
        let written = serde_json::to_string(&off).unwrap();
        assert!(!written.contains("full") && !written.contains("computer"), "written only when it is the choice");
        // A view made in a test never reads it.
        assert!(!pane::View::default().full_control());
    }

    /// The computer a kept choice is tied to: the system's id for it, hashed (never the id
    /// itself), the same each time it is asked; or none, where the system has none to read.
    #[test]
    fn this_computer_is_told_by_a_hash_of_the_systems_id() {
        // A Mac always has its hardware's id to read.
        #[cfg(target_os = "macos")]
        assert!(system_id().is_some_and(|id| !id.trim().is_empty()), "the Mac's hardware UUID read");
        let Some(here) = this_computer() else { return };
        assert!(here.len() == 32 && here.bytes().all(|b| b.is_ascii_hexdigit()), "{here}");
        assert_eq!(this_computer().as_deref(), Some(here.as_str()));
        if let Some(id) = system_id() {
            assert!(!here.contains(id.trim()) && !id.trim().is_empty(), "the id itself is never kept");
        }
    }

    #[test]
    fn the_switches_are_off_unless_saved_on() {
        assert_eq!(Switches::default(), Switches { allowed: false, screens: false });
        let read: Switches = serde_json::from_str("{}").unwrap();
        assert_eq!(read, Switches::default());
        let read: Switches = serde_json::from_str(r#"{"allowed": true}"#).unwrap();
        assert!(read.allowed && !read.screens);
    }
}
