//! The mixer as the window's thread keeps it: the settings, how the connection stands, what the
//! desk has said, and the guards every step goes through. Its calls never wait: steps are handed
//! to the worker ([`super::worker`]) and what the worker found is read with [`Connection::tick`].

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::{Map, Value as Json, json};

use super::belief::Beliefs;
use super::guard::{self, Limiter, Origin, Refused, Rules};
use super::store::{self, Settings};
use super::worker::{self, By, BytesWaiting, Heard, Input, Job, Status, Target, Timing, Told, Wires};
use super::{Action, Bus, Fader, LevelTo, Mixer, PanTo, Param, Strip, Value, follow};
use crate::gear::here;
use crate::whole_file::What;

/// Something to say in the window's notices.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    Status(Status),
    /// The desk answered a step's read-back with another value: it didn't take it.
    NotTaken(Param),
    /// The desk didn't answer a step's read-back.
    NoAnswer(Param),
    /// Steps that were never sent.
    Dropped(usize),
}

/// The worker and its channels.
struct Worker {
    jobs: Sender<Input>,
    heard: Told,
    /// How many bytes the desk sent wait for the worker (for the tests).
    #[cfg_attr(not(test), allow(dead_code))]
    bytes: BytesWaiting,
    stop: Arc<AtomicBool>,
    /// How many times its threads have woken.
    wakes: Arc<AtomicU64>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        // Set first, then said: the worker sleeps until something comes.
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.jobs.send(Input::Stop);
        // One still looking for the desk may take seconds: it sends nothing more, and what it says
        // goes nowhere.
        if let Some(thread) = self.thread.take() {
            crate::gear::let_end(thread);
        }
    }
}

/// The mixer, kept on the window's thread.
pub struct Connection {
    file: Option<PathBuf>,
    /// This computer, by which what is switched on here is kept (`gear::here`).
    computer: Option<String>,
    /// Writes the settings (none for a run with no data folder).
    saver: Option<here::Saver>,
    /// The settings file, if it was there and couldn't be read: for the notices, once.
    pub unread: Option<crate::whole_file::Unread>,
    pub settings: Settings,
    pub status: Status,
    /// What the desk is taken to have, and how surely: read whole each time a connection opens,
    /// then kept up to date.
    pub state: Beliefs,
    /// Mixer automations are on: rules, macros and slides may send steps. Off until someone turns
    /// them on, and as they were left when the app starts again ([`Settings::automations`]);
    /// turning it off stops every automatic step at once.
    pub armed: bool,
    /// What the window should say, once each (taken by the app).
    pub said: Vec<Said>,
    /// The mute just sent by a command, whose reply waits for the desk's own word of it (taken by
    /// the app as it answers).
    pub sent_mute: Option<super::SentMute>,
    /// The desk's own last word for each value: how many it has given, and the last.
    words: HashMap<Param, (u64, Value)>,
    /// The connection steps are sent on (counted by the worker).
    epoch: u64,
    /// The mutes and unmutes of the camera last followed that wait until it is known whether a hand on
    /// the desk moved the mic ([`Connection::follow_put_off`]).
    put_off: Vec<PutOff>,
    limiter: Limiter,
    /// Makes the steps' bytes; the worker has its own, which reads.
    encoder: Box<dyn Mixer>,
    timing: Timing,
    /// The most of the desk's bytes that may wait for the worker (`worker::BYTES_WAITING_MOST`;
    /// tests make it small).
    bytes_most: usize,
    worker: Option<Worker>,
}

/// A mute or unmute of the follow rule's that waits.
#[derive(Clone, Copy, Debug)]
struct PutOff {
    strip: Strip,
    /// Shut it, or open it.
    on: bool,
    /// When the mic was last changed on the desk, as far as was known: once that differs, somebody has
    /// moved it.
    changed: Option<Instant>,
    /// When to do it; none: once the desk no longer wins over that change.
    due: Option<Instant>,
}

/// The log's line for a mute or unmute put off that isn't made up for.
fn log_not_done(off: &PutOff, why: &str) {
    let (key, done) = (off.strip.key(), done(off.on));
    crate::applog::event("mixer", &format!("{key} isn't {done} by the camera's row after all: {why}"));
}

/// A mute's or unmute's word in the log.
fn done(on: bool) -> &'static str {
    if on { "shut" } else { "opened" }
}

impl Connection {
    /// The mixer as it was left (`file`: where it is kept, none for a run with no data folder).
    /// Nothing is connected until [`Connection::start`] or [`Connection::connect`].
    pub fn new(file: Option<PathBuf>) -> Connection {
        Connection::with(file, Timing::DESK)
    }

    pub fn with(file: Option<PathBuf>, timing: Timing) -> Connection {
        let computer = file.as_ref().and_then(|_| crate::mcp::this_computer());
        Connection::at(file, timing, computer)
    }

    /// [`Connection::with`], at the computer named.
    pub(crate) fn at(file: Option<PathBuf>, timing: Timing, computer: Option<String>) -> Connection {
        let (settings, unread) = store::load(file.as_deref(), computer.as_deref());
        let encoder = super::mixer_for(&settings.model).unwrap_or_else(|| Box::new(super::cq::Cq::new()));
        let armed = settings.automations;
        Connection {
            saver: file.as_deref().map(|file| store::saver(file, computer.as_deref())),
            file,
            computer,
            unread,
            settings,
            status: Status::Off,
            state: Beliefs::default(),
            armed,
            said: Vec::new(),
            sent_mute: None,
            words: HashMap::new(),
            epoch: 0,
            put_off: Vec::new(),
            limiter: Limiter::new(),
            encoder,
            timing,
            bytes_most: worker::BYTES_WAITING_MOST,
            worker: None,
        }
    }

    /// The app's mixer, kept in its data folder.
    pub fn for_app() -> Connection {
        Connection::new(store::file())
    }

    /// Whether the mixer is set up with this library and nobody has connected it at this computer,
    /// for the notices: said once, as from then on it is kept as off here.
    pub fn take_never_here(&mut self) -> bool {
        let never_here = std::mem::take(&mut self.settings.never_here);
        if never_here
            && let Some(file) = &self.file
            && let Err(problem) = here::told(file, What::Mixer, self.computer.as_deref())
        {
            crate::applog::problem("mixer", &problem);
        }
        never_here
    }

    /// As the app starts: connects when it was left connected at this computer.
    pub fn start(&mut self) {
        if self.settings.connect && !self.settings.address.is_empty() {
            let _ = self.open();
        }
    }

    /// Connects to an address as typed (`192.168.1.20`, on the desk's own port, or with `:PORT`), or
    /// the one kept, with its port. Returns where it connects. The error is a sentence.
    pub fn connect(&mut self, typed: Option<&str>) -> Result<String, String> {
        let before = self.where_to();
        let typed = typed.map(str::to_owned).unwrap_or_else(|| self.where_to());
        let (host, port) = store::address(&typed)?;
        self.settings.address = host;
        self.settings.port = port.unwrap_or(super::cq::PORT);
        self.settings.connect = true;
        self.settings.never_here = false;
        self.save();
        // Another desk: what was last known of the one before says nothing of its values.
        if self.where_to() != before {
            self.state = Beliefs::default();
        }
        self.open()?;
        Ok(self.where_to())
    }

    /// The address and port, as `sp mixer connect` takes them.
    pub fn where_to(&self) -> String {
        self.settings.where_to()
    }

    fn open(&mut self) -> Result<(), String> {
        self.close();
        let mixer = super::mixer_for(&self.settings.model)
            .ok_or_else(|| "That mixer isn't one SoftPresenter knows.".to_owned())?;
        let (jobs, inputs) = channel();
        let (heard, bytes) = (Told::default(), BytesWaiting::default());
        let stop = Arc::new(AtomicBool::new(false));
        let wakes = Arc::new(AtomicU64::new(0));
        let target = Target { host: self.settings.address.clone(), port: self.settings.port };
        let wires = Wires {
            inputs,
            feed: jobs.clone(),
            bytes: bytes.clone(),
            bytes_most: self.bytes_most,
            heard: heard.clone(),
            stop: stop.clone(),
            wakes: wakes.clone(),
        };
        let timing = self.timing;
        let thread = std::thread::Builder::new()
            .name("mixer".to_owned())
            .spawn(move || worker::run(target, mixer, timing, wires))
            .map_err(|_| "SoftPresenter couldn't start talking to the mixer.".to_owned())?;
        self.worker = Some(Worker { jobs, heard, bytes, stop, wakes, thread: Some(thread) });
        self.status = Status::Connecting;
        Ok(())
    }

    fn close(&mut self) {
        self.worker = None;
        self.status = Status::Off;
        self.epoch = 0;
    }

    /// Lets the desk's connection go (for another program to take), and doesn't connect again as
    /// the app starts.
    pub fn disconnect(&mut self) {
        self.close();
        self.settings.connect = false;
        self.settings.never_here = false;
        self.save();
    }

    /// Keeps the settings, on a thread of its own ([`here::Saver`]).
    pub fn save(&mut self) {
        if let Some(saver) = &self.saver {
            saver.save_gear(&self.settings, (self.settings.connect, self.settings.automations));
        }
    }

    pub fn saver(&self) -> Option<&here::Saver> {
        self.saver.as_ref()
    }

    /// Whether SoftPresenter holds the desk's connection and has read it.
    pub fn holds(&self) -> bool {
        self.status.holds() && self.worker.is_some()
    }

    /// Reads what the worker found: the state is brought up to date, and what happened is
    /// returned, for the triggers.
    pub fn tick(&mut self) -> Vec<Heard> {
        let Some(worker) = &self.worker else { return Vec::new() };
        let heard: Vec<Heard> = worker.heard.take();
        let now = Instant::now();
        for item in &heard {
            match item {
                Heard::Status { status, epoch } => {
                    if *status != self.status {
                        self.said.push(Said::Status(*status));
                    }
                    self.status = *status;
                    self.epoch = *epoch;
                    if !status.holds() {
                        self.state.lost();
                    }
                }
                Heard::Snapshot(state) => {
                    self.state.read(state, now);
                }
                Heard::Done(step) => self.state.done(*step),
                Heard::Value { param, raw, value, by } => {
                    let since = self.state.heard(*param, *raw, *value, *by, now);
                    // (`By::Us` is said as a step goes out, before the desk has said anything; and
                    // what it said before a step is no word on that step.)
                    if *by != By::Us && since {
                        let (count, last) = self.words.entry(*param).or_insert((0, *value));
                        (*count, *last) = (*count + 1, *value);
                    }
                }
                Heard::Scene(_) => {
                    self.state.scene(0);
                    self.forget_put_off("a scene was recalled");
                }
                Heard::SceneSent => self.state.scene(0),
                Heard::Settled(param) => self.state.settled(*param),
                Heard::NotTaken(param) => self.said.push(Said::NotTaken(*param)),
                Heard::NoAnswer(param) => {
                    self.state.unanswered(*param);
                    self.said.push(Said::NoAnswer(*param));
                }
                Heard::Dropped(count) => {
                    self.state.dropped();
                    self.said.push(Said::Dropped(*count));
                }
            }
        }
        heard
    }

    /// Whether a step up or down may count from this level (for the tests).
    #[cfg(test)]
    pub(super) fn settled(&self, fader: Fader) -> bool {
        matches!(self.state.sure().level(fader), Ok(Some(_)))
    }

    /// Connected, and read until every value is sure (for the tests).
    #[cfg(test)]
    pub(crate) fn read_through(&self) -> bool {
        self.holds() && self.state.all_sure()
    }

    /// The mics the last camera's row is still to shut (for the tests).
    #[cfg(test)]
    pub(crate) fn still_to_shut(&self) -> Vec<Strip> {
        self.put_off.iter().filter(|off| off.on).map(|off| off.strip).collect()
    }

    /// The mics it is still to open (for the tests).
    #[cfg(test)]
    pub(crate) fn still_to_open(&self) -> Vec<Strip> {
        self.put_off.iter().filter(|off| !off.on).map(|off| off.strip).collect()
    }

    /// How many times the desk itself has said a value, and what it said last.
    pub(super) fn desk_word(&self, param: Param) -> (u64, Option<Value>) {
        self.words.get(&param).map_or((0, None), |(count, value)| (*count, Some(*value)))
    }

    /// Sends a step, after the guards, or says why it isn't sent.
    pub fn act(&mut self, action: Action, origin: Origin) -> Result<Action, Refused> {
        self.act_at(action, origin, Instant::now())
    }

    pub fn act_at(&mut self, action: Action, origin: Origin, now: Instant) -> Result<Action, Refused> {
        self.act_all_at(&[action], origin, now).map(|sent| sent[0])
    }

    /// Sends several steps together, or none of them: each goes through the guards first, and
    /// only when every one may go (and the rate limit has room for them all) is any sent. Each is
    /// read back, as a step sent alone is. The steps as sent, or why none was.
    pub fn act_all(&mut self, actions: &[Action], origin: Origin) -> Result<Vec<Action>, Refused> {
        self.act_all_at(actions, origin, Instant::now())
    }

    pub fn act_all_at(&mut self, actions: &[Action], origin: Origin, now: Instant) -> Result<Vec<Action>, Refused> {
        let checked =
            self.checked(actions, origin, now).into_iter().map(|(_, step)| step).collect::<Result<Vec<_>, _>>()?;
        let jobs = self.jobs(&checked, now)?;
        if !self.limiter.take_all(now, jobs.len()) {
            return Err(Refused::TooMany);
        }
        self.send(checked, jobs)
    }

    /// Each step through the guards, as asked and as it would be sent, or why it isn't. A step for
    /// the second of a stereo-linked pair goes to the first, and goes once.
    fn checked(&self, actions: &[Action], origin: Origin, now: Instant) -> Vec<(Action, Result<Action, Refused>)> {
        let rules = Rules {
            allow: self.settings.allow,
            ceiling_db: self.settings.ceiling_db,
            desk_wins: Duration::from_secs(self.settings.desk_wins_seconds),
            armed: self.armed,
            state: self.state.sure(),
        };
        let mut linked: Vec<Action> = Vec::with_capacity(actions.len());
        for action in actions.iter().map(|action| self.to_pair(*action)) {
            if !linked.contains(&action) {
                linked.push(action);
            }
        }
        let ago = |param: Param| self.state.changed(param).map(|at| now.saturating_duration_since(at));
        linked.into_iter().map(|action| (action, guard::check(action, origin, &rules, ago))).collect()
    }

    /// The bytes of steps the guards let through, for the connection held now.
    fn jobs(&self, checked: &[Action], now: Instant) -> Result<Vec<Job>, Refused> {
        if self.worker.is_none() || !self.status.holds() {
            return Err(Refused::NotConnected(self.status));
        }
        let mut jobs = Vec::with_capacity(checked.len());
        for action in checked {
            let bytes = self.encoder.encode(action).ok_or(Refused::NotOnDesk)?;
            let check = self.encoder.expected(action);
            let scene = matches!(action, Action::Scene(_) | Action::SoftKey { .. });
            jobs.push(Job { epoch: self.epoch, by: now + self.timing.deadline, bytes, check, scene, step: 0 });
        }
        Ok(jobs)
    }

    /// Hands the worker steps that are checked and have their room.
    fn send(&mut self, checked: Vec<Action>, jobs: Vec<Job>) -> Result<Vec<Action>, Refused> {
        let Some(worker) = &self.worker else { return Err(Refused::NotConnected(self.status)) };
        // (One job for each step, in their order.)
        for (action, mut job) in checked.iter().zip(jobs) {
            job.step = self.state.next_step();
            let (step, check) = (job.step, job.check);
            if worker.jobs.send(Input::Job(job)).is_err() {
                return Err(Refused::NotConnected(Status::Lost));
            }
            // Moved from here since: a mute or unmute put off no longer stands.
            self.put_off.retain(|off| {
                let moved = match *action {
                    Action::Scene(_) | Action::SoftKey { .. } => true,
                    Action::Mute { strip: moved, .. } => moved == off.strip,
                    _ => false,
                };
                if moved {
                    log_not_done(off, "it was moved from SoftPresenter since");
                }
                !moved
            });
            match (*action, check) {
                (Action::Scene(_) | Action::SoftKey { .. }, _) => self.state.scene(step),
                (action, Some((param, raw))) => {
                    if let Some(value) = sets(action) {
                        self.state.sent(param, raw, value, step);
                    }
                }
                _ => {}
            }
        }
        Ok(checked)
    }

    /// Mixer automations on or off, kept for the next start. Off stops every automatic step at
    /// once: nothing waiting is sent (steps go out as they are asked for, so none is waiting
    /// longer than a moment).
    pub fn arm(&mut self, on: bool) {
        self.armed = on;
        if std::mem::take(&mut self.settings.never_here) || self.settings.automations != on {
            self.settings.automations = on;
            self.save();
        }
    }

    /// Whether a connection is open or being tried: the worker has something to say now and then.
    pub fn open_or_trying(&self) -> bool {
        self.worker.is_some()
    }

    /// Who holds the desk's one control connection, as far as SoftPresenter can tell: itself,
    /// another program (the desk refused, closed or never answered), or not known.
    pub fn holder(&self) -> Option<&'static str> {
        match self.status {
            _ if self.holds() => Some("SoftPresenter"),
            Status::Taken | Status::Silent | Status::Refused if self.worker.is_some() => Some("Another program"),
            _ => None,
        }
    }

    /// The mixer as pages and paired devices are told it (the `mixer` part, and `sp mixer`'s
    /// data): `{ connected, holder, status, automations, channels: [ { n, name, muted, level_db } ] }`.
    /// `channels` are the desk's inputs whose mute was read on the connection held now, by
    /// number: one that never answered (the second of a linked pair doesn't) is left out, and
    /// with no connection held there are none, so nothing stale is ever shown as a mute.
    /// `level_db` is the channel's level in the main mix (`null` at −∞ or not read). The second
    /// of a pair set as stereo-linked (`mixer link`) is shown with its first's mute and level,
    /// as the desk has them. Never the desk's address.
    pub fn part(&self) -> Json {
        let holds = self.holds();
        let mut inputs: Vec<Strip> = self
            .state
            .mutes()
            .map(|(strip, _)| strip)
            .filter(|strip| matches!(strip, Strip::Input(_)))
            .flat_map(|strip| [Some(strip), self.linked_with(strip)])
            .flatten()
            .collect();
        inputs.sort();
        inputs.dedup();
        let channels: Vec<Json> = inputs
            .into_iter()
            .filter(|_| holds)
            .filter_map(|strip| {
                let Strip::Input(n) = strip else { return None };
                let muted = self.muted(strip)?;
                Some(json!({
                    "n": n,
                    "name": self.name(strip),
                    "muted": muted,
                    "level_db": self.level(Fader::of(strip)).filter(|db| db.is_finite()),
                }))
            })
            .collect();
        json!({
            "connected": holds,
            "holder": self.holder(),
            "status": self.status.word(),
            "automations": self.armed,
            "channels": channels,
        })
    }

    /// Runs the follow rule for an input put on program: its mutes and unmutes, each through the
    /// guards as automation. Each step with what became of it. The steps let through go together:
    /// `None` when the rate limit has no room for them all yet, so that no cut opens its mics
    /// and leaves the others open too.
    pub fn follow(&mut self, program: u16) -> Option<Vec<(Action, Result<Action, Refused>)>> {
        self.forget_put_off("another camera is on program");
        let now = Instant::now();
        let (mut wait, mut go) = (Vec::new(), Vec::new());
        for action in follow::on_program(program, &self.settings.follow) {
            match self.may_be_a_hands(&action, now) {
                Some(off) => wait.push(off),
                None => go.push(action),
            }
        }
        let steps = self.by_rule(&go, now)?;
        for off in wait {
            if self.put_off.iter().any(|already| already.strip == off.strip) {
                continue;
            }
            let (is, done) = (if off.on { "open" } else { "shut" }, done(off.on));
            crate::applog::event(
                "mixer",
                &format!(
                    "input {program} on program: {} isn't {done} yet: the mixer has just said that it is {is}, perhaps because somebody moved it. It is {done} in a moment if nobody did",
                    off.strip.key()
                ),
            );
            self.put_off.push(off);
        }
        for (asked, step) in &steps {
            let (Action::Mute { strip, on: true }, Err(Refused::DeskWins { seconds })) = (asked, step) else {
                continue;
            };
            let param = Param::Mute(*strip);
            // (Shut already: nothing to do, now or later.)
            let Some(at) = self.state.changed(param).filter(|_| self.state.sure().muted(*strip) != Ok(true)) else {
                continue;
            };
            let key = strip.key();
            let why = match self.state.perhaps_no_hand(param) {
                true => {
                    self.put_off.push(PutOff { strip: *strip, on: true, changed: Some(at), due: None });
                    format!(
                        "{key} isn't shut yet: the mixer had never answered for it, so somebody moved it a moment ago or it was a late answer. It is shut in {seconds} s if nobody moves it"
                    )
                }
                false => format!("{key} stays open: somebody moved it on the mixer a moment ago"),
            };
            crate::applog::event("mixer", &format!("input {program} on program: {why}"));
        }
        Some(steps)
    }

    /// The wait of a rule's mute for a mic the desk has just said is open, in an answer, or of its unmute
    /// for one just said to be shut: after a scene that is the scene's doing, but somebody who moves it just
    /// as it is asked for looks the same until the answer itself comes. That is given as long as an answer
    /// gets on connecting ([`Timing::answer`]). None: it needn't wait, as where the desk is set never to win.
    fn may_be_a_hands(&self, action: &Action, now: Instant) -> Option<PutOff> {
        let wins = Duration::from_secs(self.settings.desk_wins_seconds);
        if wins.is_zero() {
            return None;
        }
        let Action::Mute { strip, on } = self.to_pair(*action) else { return None };
        let param = Param::Mute(strip);
        let due = self.state.perhaps_a_hand(param)? + self.timing.answer;
        let changed = self.state.changed(param);
        // (The guards refuse it already, or it is so: nothing to wait for.)
        let refused = changed.is_some_and(|at| now.saturating_duration_since(at) < wins);
        (now < due && !refused && self.state.sure().muted(strip) != Ok(on)).then_some(PutOff {
            strip,
            on,
            changed,
            due: Some(due),
        })
    }

    /// The mutes and unmutes that wait. A mic the desk has just said is open is shut a moment later, and one
    /// just said to be shut is opened then ([`Connection::may_be_a_hands`]). One left open because the desk's very late first answer for it looks like a hand on it is
    /// shut once the desk no longer wins. Each is tried once, and only if nobody has moved it since. After
    /// what can only be a hand it stays as it is: the engineer wins. An unmute waits for nothing longer than
    /// that answer: a mic that opens late may take somebody by surprise, one that opens against the hand that
    /// shut it is worse. With the desk away then it is tried as it is back, `at_most` later. For every look
    /// while `program`, the camera last followed, is still the one; else [`Connection::forget_put_off`].
    pub fn follow_put_off(&mut self, program: u16, at_most: Duration) -> Vec<(Action, Result<Action, Refused>)> {
        if self.put_off.is_empty() {
            return Vec::new();
        }
        let now = Instant::now();
        let wins = Duration::from_secs(self.settings.desk_wins_seconds);
        let row: Vec<(Strip, bool)> = follow::on_program(program, &self.settings.follow)
            .iter()
            .filter_map(|action| match action {
                Action::Mute { strip, on } => Some((self.controlling(*strip), *on)),
                _ => None,
            })
            .collect();
        let mut due = Vec::new();
        for off in std::mem::take(&mut self.put_off) {
            let PutOff { strip, on, changed, due: settled } = off;
            let Some(do_at) = settled.or(changed.map(|at| at + wins)) else { continue };
            if self.state.changed(Param::Mute(strip)) != changed {
                log_not_done(&off, "somebody moved it on the mixer since");
            } else if !row.contains(&(strip, on)) {
                log_not_done(&off, "the camera's row no longer says so");
            } else if now > do_at + at_most {
                log_not_done(&off, "the mixer was away too long");
            } else if now >= do_at && self.holds() {
                due.push(off);
            } else {
                self.put_off.push(off);
            }
        }
        if due.is_empty() {
            return Vec::new();
        }
        let actions: Vec<Action> = due.iter().map(|off| Action::Mute { strip: off.strip, on: off.on }).collect();
        let Some(steps) = self.by_rule(&actions, now) else {
            // No room yet: at the next look.
            self.put_off.extend(due);
            return Vec::new();
        };
        for PutOff { strip, on, .. } in due.iter().zip(&steps).filter(|(_, (_, step))| step.is_ok()).map(|(off, _)| off)
        {
            crate::applog::event(
                "mixer",
                &format!("{} is {} now: nobody moved it since input {program} came on program", strip.key(), done(*on)),
            );
        }
        steps
    }

    /// The mutes and unmutes put off aren't made up for, and `why`, for the log.
    pub fn forget_put_off(&mut self, why: &str) {
        for off in self.put_off.drain(..) {
            log_not_done(&off, why);
        }
    }

    /// Steps of the rule's, through the guards as automation, each with what became of it, or `None`
    /// with no room for them all yet.
    fn by_rule(&mut self, actions: &[Action], now: Instant) -> Option<Vec<(Action, Result<Action, Refused>)>> {
        let mut steps = self.checked(actions, Origin::Automation { because: None }, now);
        let ready: Vec<Action> = steps.iter().filter_map(|(_, step)| step.as_ref().ok().copied()).collect();
        let sent = match self.jobs(&ready, now) {
            Ok(jobs) if !self.limiter.take_row(now, jobs.len()) => return None,
            Ok(jobs) => self.send(ready, jobs),
            Err(refused) => Err(refused),
        };
        if let Err(refused) = sent {
            for (_, step) in steps.iter_mut().filter(|(_, step)| step.is_ok()) {
                *step = Err(refused);
            }
        }
        Some(steps)
    }

    /// A strip's name: the one typed, or none.
    pub fn name(&self, strip: Strip) -> Option<&str> {
        self.settings.names.get(&strip).map(String::as_str)
    }

    /// The mixer as live values, for buttons and the phone page: `mixer.connected`,
    /// `mixer.status`, and for each strip `mixer.ch1.muted`, `mixer.ch1.level_db` (a channel's
    /// level in the main mix, a master's own; `null` at −∞) and `mixer.ch1.name`. A value not read,
    /// or read on a connection SoftPresenter no longer holds, is `null`.
    pub fn values(&self) -> Json {
        let holds = self.holds();
        let mut mixer = Map::new();
        mixer.insert("connected".to_owned(), json!(holds));
        mixer.insert("status".to_owned(), json!(self.status.word()));
        mixer.insert("automations".to_owned(), json!(self.armed));
        let strips = (1..=16)
            .map(Strip::Input)
            .chain([Strip::Stereo(1), Strip::Usb, Strip::Bluetooth])
            .chain((1..=4).map(Strip::Fx))
            .chain(std::iter::once(Strip::Main))
            .chain((1..=6).map(Strip::Out))
            .chain((1..=4).map(Strip::MuteGroup))
            .chain((1..=4).map(Strip::Dca));
        for strip in strips {
            let muted = self.muted(strip).filter(|_| holds);
            let fader = match strip {
                Strip::MuteGroup(_) => None,
                _ => Some(Fader::of(strip)),
            };
            let level = fader.and_then(|fader| self.level(fader)).filter(|_| holds);
            let mut part = Map::new();
            part.insert("muted".to_owned(), json!(muted));
            if fader.is_some() {
                part.insert("level_db".to_owned(), json!(level.filter(|db| db.is_finite())));
            }
            part.insert("name".to_owned(), json!(self.name(strip)));
            mixer.insert(strip.key(), Json::Object(part));
        }
        json!({ "mixer": mixer })
    }

    /// The strip a step for this one goes to: the first of a pair set as stereo-linked, for its
    /// second (the desk answers for the first, and not the second); any other, itself.
    pub fn controlling(&self, strip: Strip) -> Strip {
        match strip.pair() {
            Some((first, second)) if strip == second && self.settings.links.contains(&first) => first,
            _ => strip,
        }
    }

    /// The second of a stereo-linked pair, for its first.
    pub fn linked_with(&self, strip: Strip) -> Option<Strip> {
        match strip.pair() {
            Some((first, second)) if strip == first && self.settings.links.contains(&first) => Some(second),
            _ => None,
        }
    }

    /// A strip as replies show it: `ch7`, or `ch7+8` for a stereo-linked pair.
    pub fn label(&self, strip: Strip) -> String {
        let strip = self.controlling(strip);
        match (self.linked_with(strip), strip.pair()) {
            (Some(_), Some((first, Strip::Input(n) | Strip::Out(n)))) => format!("{}+{n}", first.key()),
            _ => strip.key(),
        }
    }

    /// A strip's mute as last read: a stereo-linked pair's second has its first's.
    pub fn muted(&self, strip: Strip) -> Option<bool> {
        self.state.muted(self.controlling(strip))
    }

    /// A level as last read, the same way.
    pub fn level(&self, fader: Fader) -> Option<f32> {
        self.state.level(self.fader_to_pair(fader))
    }

    /// Whether this desk has the strip.
    pub fn has_strip(&self, strip: Strip) -> bool {
        self.encoder.mute(strip, true).is_some()
    }

    fn fader_to_pair(&self, fader: Fader) -> Fader {
        let bus = |to: Bus| match to {
            Bus::Out(n) => match self.controlling(Strip::Out(n)) {
                Strip::Out(first) => Bus::Out(first),
                _ => to,
            },
            other => other,
        };
        match fader {
            Fader::Send { from, to } => Fader::Send { from: self.controlling(from), to: bus(to) },
            Fader::Master(strip) => Fader::Master(self.controlling(strip)),
            other => other,
        }
    }

    /// A step as it is sent: one for the second of a stereo-linked pair goes to its first.
    fn to_pair(&self, action: Action) -> Action {
        match action {
            Action::Mute { strip, on } => Action::Mute { strip: self.controlling(strip), on },
            Action::ToggleMute(strip) => Action::ToggleMute(self.controlling(strip)),
            Action::Level { fader, to } => Action::Level { fader: self.fader_to_pair(fader), to },
            Action::Pan { fader, to } => Action::Pan { fader: self.fader_to_pair(fader), to },
            other => other,
        }
    }

    /// How many times the worker's threads have woken since it started (for the tests, which
    /// look for a thread that wakes when nothing happens).
    #[cfg(test)]
    pub fn wakes(&self) -> u64 {
        self.worker.as_ref().map_or(0, |worker| worker.wakes.load(Ordering::Relaxed))
    }

    /// How much of what the worker found waits for [`Connection::tick`], and how many of the
    /// desk's bytes wait for the worker (for the tests).
    #[cfg(test)]
    pub fn waiting(&self) -> (usize, usize) {
        self.worker.as_ref().map_or((0, 0), |worker| (worker.heard.count(), worker.bytes.now()))
    }

    /// The most of the desk's bytes that may wait for the worker, for the next connection (for the
    /// tests).
    #[cfg(test)]
    pub fn set_bytes_most(&mut self, most: usize) {
        self.bytes_most = most;
    }

    /// Whether the worker has stopped (for tests).
    #[cfg(test)]
    pub fn running(&self) -> bool {
        self.worker.as_ref().is_some_and(|worker| worker.thread.as_ref().is_some_and(|thread| !thread.is_finished()))
    }
}

/// The value an explicit step sets.
fn sets(action: Action) -> Option<Value> {
    match action {
        Action::Mute { on, .. } => Some(Value::Mute(on)),
        Action::Level { to: LevelTo::Db(db), .. } => Some(Value::Level(db)),
        Action::Level { to: LevelTo::Off, .. } => Some(Value::Level(f32::NEG_INFINITY)),
        Action::Pan { to: PanTo::At(at), .. } => Some(Value::Pan(at)),
        _ => None,
    }
}

/// A value the desk said, for the command line.
pub fn value_words(value: Value) -> String {
    match value {
        Value::Mute(true) => "muted".to_owned(),
        Value::Mute(false) => "unmuted".to_owned(),
        Value::Level(db) if db.is_finite() => format!("{db} dB"),
        Value::Level(_) => "off".to_owned(),
        Value::Pan(0) => "centre".to_owned(),
        Value::Pan(at) if at < 0 => format!("{}% left", -i16::from(at)),
        Value::Pan(at) => format!("{at}% right"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Letting go of a mixer that is still being looked for (a name looked up, an address that
    /// never answers) doesn't hold the window up until the try ends.
    #[test]
    fn a_worker_looking_for_the_desk_is_not_waited_for() {
        let (jobs, inputs) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (let_go, looking) = channel::<()>();
        let thread = std::thread::spawn(move || {
            // As one in the middle of connecting: it hears nothing until that ends.
            let _ = looking.recv_timeout(Duration::from_secs(5));
            drop(inputs);
        });
        let worker = Worker {
            jobs,
            heard: Told::default(),
            bytes: BytesWaiting::default(),
            stop: stop.clone(),
            wakes: Arc::default(),
            thread: Some(thread),
        };
        let asked = Instant::now();
        drop(worker);
        assert!(asked.elapsed() < Duration::from_secs(1), "waited {:?}", asked.elapsed());
        assert!(stop.load(Ordering::SeqCst), "it is told to end");
        let _ = let_go.send(());
    }
}
