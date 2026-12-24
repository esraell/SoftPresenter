//! The mixer as the window's thread keeps it: the settings, how the connection stands, what the
//! desk has said, and the guards every step goes through. Its calls never wait: steps are handed
//! to the worker ([`super::worker`]) and what the worker found is read with [`Connection::tick`].

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::{Map, Value as Json, json};

use super::guard::{self, Limiter, Origin, Refused, Rules};
use super::store::{self, Settings};
use super::worker::{self, By, BytesWaiting, Heard, Input, Job, Status, Target, Timing, Told, Wires};
use super::{Action, Bus, Fader, LevelTo, Mixer, Param, State, Strip, Value, follow};
use crate::gear::here::{self, Here};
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
    /// The settings file, if it was there and couldn't be read: for the notices, once.
    pub unread: Option<crate::whole_file::Unread>,
    pub settings: Settings,
    pub status: Status,
    /// What the desk has said: replaced whole each time a connection is read, then kept up to date.
    pub state: State,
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
    /// When each value was last changed on the desk itself.
    desk_changed: HashMap<Param, Instant>,
    /// The levels sent and when, for a step that comes before the worker says one was written.
    levels_sent: HashMap<Fader, (f32, Instant)>,
    /// The mutes and levels a scene (or a soft key, which may recall one) may have changed since
    /// they were said: as they were until then in what is shown, and never what a toggle or a step
    /// counts from. A mute is out of it as soon as it is said again, a level only once it is
    /// settled ([`Heard::Settled`]): the desk may answer the first time with the level from before
    /// the scene, and a step counted from that would jump there.
    before_scene: HashSet<Param>,
    limiter: Limiter,
    /// Makes the steps' bytes; the worker has its own, which reads.
    encoder: Box<dyn Mixer>,
    timing: Timing,
    /// The most of the desk's bytes that may wait for the worker (`worker::BYTES_WAITING_MOST`;
    /// tests make it small).
    bytes_most: usize,
    worker: Option<Worker>,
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
            file,
            computer,
            unread,
            settings,
            status: Status::Off,
            state: State::default(),
            armed,
            said: Vec::new(),
            sent_mute: None,
            words: HashMap::new(),
            epoch: 0,
            desk_changed: HashMap::new(),
            levels_sent: HashMap::new(),
            before_scene: HashSet::new(),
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

    /// Whether the mixer is set up but was never connected or disconnected at this computer: said
    /// the first time only, as from then on it is kept as off here.
    pub fn take_elsewhere(&mut self) -> bool {
        let elsewhere = std::mem::take(&mut self.settings.elsewhere);
        if elsewhere && let Some(file) = &self.file {
            let kept = here::keep(file, What::Mixer, self.computer.as_deref(), Here::default());
            if let Err(problem) = kept {
                crate::applog::problem("mixer", &problem);
            }
        }
        elsewhere
    }

    /// As the app starts: connects when it was left connected at this computer.
    pub fn start(&mut self) {
        if self.settings.connect && !self.settings.address.is_empty() {
            let _ = self.open();
        }
    }

    /// Connects to an address as typed (`192.168.1.20`, or with `:PORT`), or the one kept. Returns
    /// where it connects. The error is a sentence.
    pub fn connect(&mut self, typed: Option<&str>) -> Result<String, String> {
        let typed = typed.map(str::to_owned).unwrap_or_else(|| self.where_to());
        let (host, port) = store::address(&typed)?;
        self.settings.address = host;
        if let Some(port) = port {
            self.settings.port = port;
        }
        self.settings.connect = true;
        self.save();
        self.open()?;
        Ok(self.where_to())
    }

    /// The address and port, as `sp mixer connect` takes them.
    pub fn where_to(&self) -> String {
        match self.settings.address.contains(':') {
            true => format!("[{}]:{}", self.settings.address, self.settings.port),
            false => format!("{}:{}", self.settings.address, self.settings.port),
        }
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
        self.save();
    }

    /// Keeps the settings. A problem saving is said in the log; that the file is not to be saved
    /// over (`whole_file::refuses`) in the notices too.
    pub fn save(&mut self) {
        if let Err(problem) = store::save(self.file.as_deref(), &self.settings, self.computer.as_deref()) {
            crate::applog::problem("mixer", &problem);
        }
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
                }
                Heard::Snapshot(state) => {
                    self.state = state.clone();
                    self.desk_changed.clear();
                    self.levels_sent.clear();
                    self.before_scene.clear();
                }
                Heard::Value { param, raw, value, by } => {
                    let reading = super::Reading::Value { param: *param, raw: *raw, value: *value };
                    if !matches!(param, Param::Mute(Strip::MuteGroup(_) | Strip::Dca(_))) {
                        self.state.apply(&reading);
                    }
                    if !matches!(param, Param::Level(_)) {
                        self.before_scene.remove(param);
                    }
                    if *by == By::Desk {
                        self.desk_changed.insert(*param, now);
                        if let Param::Level(fader) = param {
                            self.levels_sent.remove(fader);
                        }
                    }
                    // (`By::Us` is said as a step goes out, before the desk has said anything.)
                    if *by != By::Us {
                        let (count, last) = self.words.entry(*param).or_insert((0, *value));
                        (*count, *last) = (*count + 1, *value);
                    }
                }
                Heard::Scene(number) => {
                    self.state.scene = Some(*number);
                    self.scene_recalled();
                }
                Heard::SceneSent => self.scene_recalled(),
                Heard::Settled(param) => {
                    self.before_scene.remove(param);
                }
                Heard::NotTaken(param) => self.said.push(Said::NotTaken(*param)),
                Heard::NoAnswer(param) => self.said.push(Said::NoAnswer(*param)),
                Heard::Dropped(count) => self.said.push(Said::Dropped(*count)),
            }
        }
        heard
    }

    /// A scene brings its own mutes and levels, and a soft key may: none known now is counted on
    /// until it is said again.
    fn scene_recalled(&mut self) {
        self.levels_sent.clear();
        let mutes = self.state.mutes.keys().map(|strip| Param::Mute(*strip));
        let levels = self.state.levels.keys().map(|fader| Param::Level(*fader));
        self.before_scene = mutes.chain(levels).collect();
    }

    /// Whether a step up or down may count from this level (for the tests).
    #[cfg(test)]
    pub(super) fn settled(&self, fader: Fader) -> bool {
        self.state.level(fader).is_some() && !self.before_scene.contains(&Param::Level(fader))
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
        self.send(checked, jobs, now)
    }

    /// Each step through the guards, as asked and as it would be sent, or why it isn't. A step for
    /// the second of a stereo-linked pair goes to the first, and goes once.
    fn checked(&self, actions: &[Action], origin: Origin, now: Instant) -> Vec<(Action, Result<Action, Refused>)> {
        // As the desk was last heard, with the levels sent since; without what a scene may have
        // changed.
        let mut state = std::borrow::Cow::Borrowed(&self.state);
        for (fader, (db, at)) in &self.levels_sent {
            if now.saturating_duration_since(*at) < self.timing.deadline {
                state.to_mut().levels.insert(*fader, *db);
            }
        }
        for param in &self.before_scene {
            match param {
                Param::Mute(strip) => {
                    state.to_mut().mutes.remove(strip);
                }
                Param::Level(fader) => {
                    state.to_mut().levels.remove(fader);
                }
                Param::Pan(_) => {}
            }
        }
        let rules = Rules {
            allow: self.settings.allow,
            ceiling_db: self.settings.ceiling_db,
            desk_wins: Duration::from_secs(self.settings.desk_wins_seconds),
            armed: self.armed,
            state: &state,
        };
        let mut linked: Vec<Action> = Vec::with_capacity(actions.len());
        for action in actions.iter().map(|action| self.to_pair(*action)) {
            if !linked.contains(&action) {
                linked.push(action);
            }
        }
        let ago = |param: Param| self.desk_changed.get(&param).map(|at| now.saturating_duration_since(*at));
        let check = |action: Action| {
            let unsettled = action.param().is_some_and(|param| self.before_scene.contains(&param));
            match guard::check(action, origin, &rules, ago) {
                Err(Refused::NotRead) if unsettled => Err(Refused::AfterScene),
                Ok(Action::Level { to: LevelTo::Down, .. }) if unsettled => Err(Refused::AfterScene),
                checked => checked,
            }
        };
        linked.into_iter().map(|action| (action, check(action))).collect()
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
            jobs.push(Job { epoch: self.epoch, by: now + self.timing.deadline, bytes, check, scene });
        }
        Ok(jobs)
    }

    /// Hands the worker steps that are checked and have their room.
    fn send(&mut self, checked: Vec<Action>, jobs: Vec<Job>, now: Instant) -> Result<Vec<Action>, Refused> {
        let Some(worker) = &self.worker else { return Err(Refused::NotConnected(self.status)) };
        for job in jobs {
            if worker.jobs.send(Input::Job(job)).is_err() {
                return Err(Refused::NotConnected(Status::Lost));
            }
        }
        for action in &checked {
            match *action {
                Action::Scene(number) => {
                    self.state.scene = Some(number);
                    self.scene_recalled();
                }
                Action::SoftKey { .. } => self.scene_recalled(),
                Action::Level { fader, to: LevelTo::Db(db) } => {
                    self.levels_sent.insert(fader, (db, now));
                }
                Action::Level { fader, to: LevelTo::Off } => {
                    self.levels_sent.insert(fader, (f32::NEG_INFINITY, now));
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
        if self.settings.automations != on {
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
            .mutes
            .keys()
            .copied()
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
        let now = Instant::now();
        let actions = follow::on_program(program, &self.settings.follow);
        let mut steps = self.checked(&actions, Origin::Automation { because: None }, now);
        let ready: Vec<Action> = steps.iter().filter_map(|(_, step)| step.as_ref().ok().copied()).collect();
        let sent = match self.jobs(&ready, now) {
            Ok(jobs) if !self.limiter.take_row(now, jobs.len()) => return None,
            Ok(jobs) => self.send(ready, jobs, now),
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
