//! A studio's sound desk and video switcher, held together: the app's one place for the two
//! connections ([`crate::mixer`], [`crate::atem`]), the rule that joins them, and what pages and
//! paired devices are told of them.
//!
//! - **Off until set up.** Neither connects until it is given an address (`sp mixer connect`,
//!   `sp atem connect`), and each has its own off switch that keeps the address
//!   (`sp mixer disconnect --yes`, `sp atem off`). With both off nothing here runs: no thread, no
//!   timer, and [`Gear::tick`] asks for no wake.
//! - **They come back with the app, at the computer they were switched on at.** What was
//!   connected connects again as the app starts, and mixer automations are on again if they were
//!   left on. All that is set of them is this computer's own: at another computer with the library
//!   both stay off until somebody connects there ([`here`]).
//! - **The switcher is only read** unless one of its own switches is turned on at the computer.
//! - **The follow rule** ("camera 1 on program unmutes mic 1 and mutes the others") runs here,
//!   from the mix effect's program source and never from tally: a switcher counts a keyer's fill
//!   and key as "on program" in its tally while the keyer is on air. The rule's rows are the
//!   mixer's ([`crate::mixer::follow`]), and every step goes through the mixer's guards as
//!   automation: an explicit mute or unmute of a channel, never a toggle, never Main LR, never a
//!   scene.
//!   - It acts on a **change** of camera. Turning it on, or the app starting, sends nothing: the
//!     mics stay as the engineer left them until the next cut.
//!   - A cut made while the desk's connection was being made, read or found again is made up
//!     for once it can be sent: the rule's result for the camera on program **then**, never the
//!     cuts in between, and only when that cut is a few seconds old ([`MAKE_UP_FOR`]). Later, the
//!     mics are as the engineer set them by hand meanwhile, and stay so until the next cut. A cut
//!     made while no connection to the desk was wanted (never connected, or let go) is not made
//!     up for: connecting sends nothing until the next cut.
//!   - Cuts made while the switcher's connection was down are never made up for: the camera found
//!     on program as it comes back is only noted. If its row would have moved a mic, the notices
//!     say so ([`Gear::cut_missed`]).
//!   - While automations are off the cuts are only watched, and none is made up for later.
//!   - A mic a hand has just moved on the desk is left alone for a while ([`mixer::guard`]), and a
//!     camera cut to meanwhile isn't made up for afterwards: the engineer wins. Only where that may
//!     have been no hand (the desk had never answered for the mic, so it may have been its answer,
//!     come very late) does the camera shut it once that while is over, when it is still on program
//!     and nobody has moved the mic since.
//! - **One built-in rule, kept apart.** There is no general triggers table yet; when there is,
//!   [`Gear::follow_program`] is what moves into it.

pub mod here;

use std::time::{Duration, Instant};

use serde_json::{Value as Json, json};

use crate::atem::{self, Atem};
use crate::control::Reply;
use crate::i18n::t;
use crate::mixer::{self, Connection, Said};

/// How often the two connections are asked what they heard, while either is open. Their threads
/// can't wake the loop themselves, so this is also the longest a cut waits for its mutes.
const LISTEN_EVERY: Duration = Duration::from_millis(40);

/// The mix effect the follow rule watches: the first, the only one a studio's switcher has.
const MIX_EFFECT: u8 = 0;

/// How old a cut may be when the desk can be sent its mutes: a little longer than the studio's
/// desk takes to be read (about five seconds).
const MAKE_UP_FOR: Duration = Duration::from_secs(8);

/// How long the window waits for a connection's thread to end.
const ENDS_WITHIN: Duration = Duration::from_millis(50);

/// Waits for the thread of a connection let go of, which has been told to end: a moment, in which
/// it lets go of the desk or says goodbye to the switcher before anything else connects. One that
/// takes longer (looking for a desk that isn't there) is left to end by itself, so that
/// disconnecting and quitting never hold the window up.
pub(crate) fn let_end(thread: std::thread::JoinHandle<()>) {
    let until = Instant::now() + ENDS_WITHIN;
    while !thread.is_finished() {
        if Instant::now() >= until {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let _ = thread.join();
}

/// What a tick found.
#[derive(Debug, Default, PartialEq)]
pub struct Tick {
    /// Something changed that pages and paired devices are told.
    pub changed: bool,
    /// When to tick again; `None` while both connections are off.
    pub again: Option<Instant>,
}

/// The desk and the switcher, as the app holds them.
pub struct Gear {
    pub mixer: Connection,
    pub atem: Atem,
    /// The camera on program the follow rule last took in: the one it acted on, or the one that
    /// was on program when it began to watch.
    followed: Option<u16>,
    /// The camera cut to since, not acted on yet, and when that was seen.
    cut: Option<(u16, Instant)>,
    /// While the switcher is away: the camera the mics were last left for.
    left_for: Option<u16>,
    /// [`MAKE_UP_FOR`]; tests make it short.
    make_up_for: Duration,
    /// Mixer automations as they stood at the last tick, to see them turned on.
    was_armed: bool,
    /// The parts as last told, to know a change.
    told: Option<(Json, Json)>,
    /// Mutes the desk was sent and answered it hasn't got, for the window's notices: each strip as
    /// replies show it, and whether the desk has it muted.
    pub not_taken: Vec<(String, bool)>,
    /// The switcher came back with another camera on program, whose row wasn't followed: for the
    /// window's notices, once.
    pub cut_missed: bool,
}

impl Gear {
    /// The app's own, from its data folder. Connects to nothing: [`Gear::start`] does.
    pub fn for_app() -> Gear {
        Gear::with(Connection::for_app(), Atem::for_app())
    }

    /// None, for a run that only lists the displays: that may run beside the copy running, so it
    /// neither reads their settings nor keeps a damaged file aside.
    pub fn none() -> Gear {
        Gear::with(Connection::new(None), Atem::new(None, std::sync::Arc::new(|_: &str| {})))
    }

    pub fn with(mixer: Connection, atem: Atem) -> Gear {
        let was_armed = mixer.armed;
        Gear {
            mixer,
            atem,
            followed: None,
            cut: None,
            left_for: None,
            make_up_for: MAKE_UP_FOR,
            was_armed,
            told: None,
            not_taken: Vec::new(),
            cut_missed: false,
        }
    }

    /// The settings files that were there and couldn't be read: for the notices, once.
    pub fn take_unread(&mut self) -> Vec<crate::whole_file::Unread> {
        [self.mixer.unread.take(), self.atem.unread.take()].into_iter().flatten().collect()
    }

    /// What the notices say of gear set up with this library that nobody has connected at this
    /// computer, which leaves it alone: said once.
    pub fn take_never_here(&mut self) -> Vec<&'static str> {
        let rules = !self.mixer.settings.follow.is_empty();
        let mixer = self.mixer.take_never_here().then(|| match rules {
            true => t(
                "notices.mixer.not_here_rules",
                "This library has a mixer set up, but nobody has connected to it at this computer, so SoftPresenter leaves it alone here. To connect to it from this computer too, open Settings › Integrations › Allen & Heath CQ, check the address and connect. The rule that opens and closes microphones with the cameras is off here too: look at its cameras, then turn on Mixer automations there. What SoftPresenter may send is off here until you allow it, and what you change stays on this computer.",
            ),
            false => t(
                "notices.mixer.not_here",
                "This library has a mixer set up, but nobody has connected to it at this computer, so SoftPresenter leaves it alone here. To connect to it from this computer too, open Settings › Integrations › Allen & Heath CQ, check the address and connect. What SoftPresenter may send is off here until you allow it, and what you change stays on this computer.",
            ),
        });
        let atem = self.atem.take_never_here().then(|| {
            t(
                "notices.atem.not_here",
                "This library has an ATEM set up, but nobody has connected to it at this computer, so SoftPresenter leaves it alone here. To connect to it from this computer too, open Settings › Integrations › ATEM, check the address and connect. What SoftPresenter may send is off here until you allow it, and what you change stays on this computer.",
            )
        });
        mixer.into_iter().chain(atem).collect()
    }

    /// As the app starts: each connects if it was left connected at this computer.
    pub fn start(&mut self) {
        self.mixer.start();
        if let Err(problem) = self.atem.start() {
            crate::applog::problem("atem", &problem);
        }
    }

    /// The camera on program now, while the switcher is connected and has been read.
    pub fn program(&self) -> Option<u16> {
        let known = self.atem.known().filter(|known| known.status == atem::Status::Connected)?;
        known.state.mix_effects.get(&MIX_EFFECT)?.program
    }

    /// Takes in what the two connections heard, runs the follow rule, and says whether anything
    /// pages are told changed and when to look again. Never waits.
    pub fn tick(&mut self) -> Tick {
        if !self.mixer.open_or_trying() && self.atem.known().is_none() {
            self.told = None;
            (self.followed, self.cut, self.left_for) = (None, None, None);
            self.mixer.forget_put_off("the mixer and the ATEM are off");
            return Tick::default();
        }
        self.mixer.tick();
        // The switcher's events are taken so they never pile up; the rule reads the state itself.
        let _ = self.atem.events();
        for said in std::mem::take(&mut self.mixer.said) {
            match said {
                Said::Status(status) => crate::applog::event("mixer", status.english()),
                Said::NotTaken(param) => {
                    crate::applog::problem("mixer", &format!("the mixer didn't take {}", param.key()));
                    if let mixer::Param::Mute(strip) = param
                        && let Some(muted) = self.mixer.muted(strip)
                    {
                        let name = self.mixer.name(strip).map(str::to_owned);
                        self.not_taken.push((name.unwrap_or_else(|| self.mixer.label(strip)), muted));
                    }
                }
                Said::NoAnswer(param) => {
                    crate::applog::problem("mixer", &format!("the mixer didn't answer for {}", param.key()));
                }
                Said::Dropped(count) => {
                    crate::applog::problem("mixer", &format!("{count} mixer steps were never sent"));
                }
            }
        }
        self.follow_program();
        self.follow_put_off();
        let parts = (self.mixer.part(), self.atem_part());
        let changed = self.told.as_ref() != Some(&parts);
        if changed {
            self.told = Some(parts);
        }
        Tick { changed, again: Some(Instant::now() + LISTEN_EVERY) }
    }

    /// The follow rule (see the module's notes): on a change of the camera on program, the
    /// mixer's rows for the new camera.
    fn follow_program(&mut self) {
        let armed = self.mixer.armed;
        let turned_on = armed && !std::mem::replace(&mut self.was_armed, armed);
        // The switcher away: whatever is on program when it is back is no cut seen here.
        let Some(program) = self.program() else {
            self.left_for = self.followed.or(self.left_for);
            (self.followed, self.cut) = (None, None);
            return;
        };
        let left_for = self.left_for.take().filter(|was| *was != program);
        if left_for.is_some()
            && armed
            && !turned_on
            && self.mixer.open_or_trying()
            && !mixer::follow::on_program(program, &self.mixer.settings.follow).is_empty()
        {
            self.cut_missed = true;
            crate::applog::event(
                "mixer",
                &format!("input {program} came on program while the ATEM was away: the mics are left as they are"),
            );
        }
        // Only noted: the first camera seen; any while the rule is off, or just turned on (the
        // next cut is the first acted on); and any while no desk connection is wanted (never
        // connected, or let go), so that connecting later opens no mic by itself.
        if self.followed.is_none_or(|was| was == program) || !armed || turned_on || !self.mixer.open_or_trying() {
            (self.followed, self.cut) = (Some(program), None);
            return;
        }
        let cut_at = match self.cut {
            Some((to, at)) if to == program => at,
            _ => self.cut.insert((program, Instant::now())).1,
        };
        // The desk away for longer than a moment since the cut: only noted, as the engineer has
        // had the mics by hand.
        let late = cut_at.elapsed() > self.make_up_for;
        if !late && !self.mixer.holds() {
            return;
        }
        if late {
            (self.followed, self.cut) = (Some(program), None);
            crate::applog::event(
                "mixer",
                &format!("input {program} came on program too long ago to follow now: the mics are left as they are"),
            );
            return;
        }
        // No room for the whole row yet, just after another: at the next look, for the camera
        // on program then.
        let Some(steps) = self.mixer.follow(program) else { return };
        (self.followed, self.cut) = (Some(program), None);
        log_steps(program, steps);
    }

    /// What the row of the camera still on program shuts and couldn't yet
    /// ([`Connection::follow_put_off`]).
    fn follow_put_off(&mut self) {
        let why = match self.followed {
            _ if !self.mixer.armed => "Mixer automations are off",
            _ if !self.mixer.open_or_trying() => "the mixer was disconnected",
            _ if self.cut.is_some() => "another camera is on program",
            None => "the ATEM is away",
            Some(program) => return log_steps(program, self.mixer.follow_put_off(program, self.make_up_for)),
        };
        self.mixer.forget_put_off(why);
    }

    /// The `mixer` part pages and paired devices are sent.
    pub fn mixer_part(&self) -> Json {
        self.mixer.part()
    }

    /// The `atem` part: whether the switcher is connected, what is on program and preview (the
    /// mix effect's own sources, with the names the switcher has for them), its tally, its
    /// keyers, and whether it is streaming and recording. Never its address, and never the
    /// stream's address or key (the state has neither).
    pub fn atem_part(&self) -> Json {
        let Some(known) = self.atem.known() else {
            return json!({ "connected": false, "status": "off" });
        };
        let connected = known.status == atem::Status::Connected;
        if !connected {
            return json!({ "connected": false, "status": known.status });
        }
        let state = &known.state;
        let mix = state.mix_effects.get(&MIX_EFFECT);
        let source = |input: Option<u16>| match input {
            Some(input) => json!({ "input": input, "name": state.input_name(input) }),
            None => Json::Null,
        };
        let tally = |program: bool| -> Vec<u16> {
            state
                .tally
                .iter()
                .filter(|(_, tally)| if program { tally.program } else { tally.preview })
                .map(|(input, _)| *input)
                .collect()
        };
        let downstream: Vec<Json> = state
            .downstream_keyers
            .iter()
            .map(|(keyer, key)| {
                json!({
                    "n": u16::from(*keyer) + 1,
                    "on_air": key.on_air,
                    "in_transition": key.in_transition,
                    "tie": key.tie,
                    "fill": key.fill,
                    "key": key.key,
                })
            })
            .collect();
        let upstream: Vec<Json> = mix
            .map(|mix| {
                mix.keyers
                    .iter()
                    .map(|(keyer, key)| {
                        json!({ "n": u16::from(*keyer) + 1, "on_air": key.on_air, "fill": key.fill, "key": key.key })
                    })
                    .collect()
            })
            .unwrap_or_default();
        json!({
            "connected": true,
            "status": known.status,
            "model": state.product,
            "program": source(mix.and_then(|mix| mix.program)),
            "preview": source(mix.and_then(|mix| mix.preview)),
            "in_transition": mix.is_some_and(|mix| mix.in_transition),
            "tally": { "program": tally(true), "preview": tally(false) },
            "keyers": { "downstream": downstream, "upstream": upstream },
            "graphics_on_air": self.atem.on_air().is_ok_and(|on_air| on_air.is_on()),
            "stream": state.streaming.as_ref().map(|streaming| streaming.state),
            "record": state.recording.as_ref().map(|recording| recording.state),
        })
    }

    /// `sp mixer …`. `outside`: from a page, a paired device or an assistant, not typed at the
    /// computer.
    pub fn mixer_command(&mut self, args: &[String], outside: bool) -> Result<Reply, String> {
        mixer::command_from(&mut self.mixer, args, outside)
    }

    #[cfg(test)]
    fn mixer_command_here(&mut self, args: &[String]) -> Result<Reply, String> {
        self.mixer_command(args, false)
    }

    /// `sp atem …`.
    pub fn atem_command(&mut self, args: &[String]) -> Result<Reply, String> {
        atem::command(&mut self.atem, args)
    }
}

/// The log's lines for the steps the row of the camera `program` asked for.
fn log_steps(program: u16, steps: Vec<(mixer::Action, Result<mixer::Action, mixer::guard::Refused>)>) {
    let mut sent = Vec::new();
    for (asked, result) in steps {
        match result {
            Ok(mixer::Action::Mute { strip, on }) => {
                sent.push(format!("{} {}", if on { "muted" } else { "unmuted" }, strip.key()));
            }
            Ok(_) => {}
            Err(refused) => crate::applog::problem(
                "mixer",
                &format!("the follow rule's step for input {program} ({asked:?}): {}", refused.english()),
            ),
        }
    }
    if !sent.is_empty() {
        crate::applog::event("mixer", &format!("input {program} on program: {}", sent.join(", ")));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::atem::fake as switcher;
    use crate::mixer::fake::{self as desk, Mode};
    use crate::mixer::{Status, Timing};

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_owned).collect()
    }

    use crate::mixer::tests::{QUICK_CONFIRM, QUICK_SCENE};

    /// The pretend desk's waits, with `answer` for how long it is given to answer each get.
    fn timing(answer: Duration) -> Timing {
        Timing {
            connect: Duration::from_secs(1),
            answer,
            late: Duration::from_secs(5),
            pace: Duration::ZERO,
            first_wait: Duration::from_millis(30),
            longest_wait: Duration::from_millis(120),
            stable: Duration::from_secs(30),
            deadline: Duration::from_secs(1),
            check: Duration::from_millis(400),
            confirm: QUICK_CONFIRM,
            scene: QUICK_SCENE,
            heartbeat: None,
            silent: None,
        }
    }

    fn gear(answer: Duration) -> Gear {
        Gear::with(Connection::with(None, timing(answer)), Atem::new(None, Arc::new(|_: &str| {})))
    }

    /// Ticks until `what` holds, at most five seconds.
    fn until(gear: &mut Gear, what: impl Fn(&Gear) -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            gear.tick();
            if what(gear) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        false
    }

    /// The reply to `line` as the app gives it: held until the desk has said it took the mute, a
    /// moment at most (`App::answer_mixer`).
    fn answered(gear: &mut Gear, line: &str) -> Reply {
        let reply = gear.mixer_command_here(&words(line)).expect(line);
        let sent = gear.mixer.sent_mute.take().expect("a mute was sent");
        assert!(reply.text.starts_with("Sent the "), "nothing is claimed before the desk says it: {}", reply.text);
        assert_eq!(reply.data["confirmed"], json!(false));
        let end = Instant::now() + mixer::MUTE_WAIT;
        while Instant::now() < end {
            gear.tick();
            match sent.confirmed(&gear.mixer) {
                Some(true) => return sent.done(reply),
                Some(false) => return reply,
                None => std::thread::sleep(Duration::from_millis(2)),
            }
        }
        reply
    }

    /// A mute is said to be done once the desk says it has it; until then, or when it never says
    /// so, only that it was sent. One the desk answers it hasn't got is said in the notices.
    #[test]
    fn a_mute_is_said_done_only_once_the_desk_says_so() {
        let desk = idle_desk();
        let mut gear = gear(Duration::from_millis(300));
        gear.mixer_command_here(&words("mixer allow mutes on")).expect("allow");
        gear.mixer_command_here(&words(&format!("mixer connect {}", desk.typed()))).expect("the desk");
        assert!(until(&mut gear, |gear| gear.mixer.holds()));
        let done = answered(&mut gear, "mixer mute 1 2");
        assert_eq!((done.text.as_str(), &done.data["confirmed"]), ("Muted ch1, ch2.", &json!(true)));
        let done = answered(&mut gear, "mixer toggle 1");
        assert_eq!(done.text, "Unmuted ch1.");
        assert!(gear.not_taken.is_empty());
        // Hears it, and doesn't take it (ch4 is on, ch1 to ch3 are muted as it starts).
        desk.desk().deaf = true;
        let not = answered(&mut gear, "mixer mute 4");
        assert_eq!(not.text, "Sent the mute for ch4; the mixer hasn't confirmed it.");
        assert_eq!((&not.data["sent"], &not.data["confirmed"]), (&json!(true), &json!(false)));
        assert!(until(&mut gear, |gear| !gear.not_taken.is_empty()), "said in the notices");
        assert_eq!(gear.not_taken, vec![("ch4".to_owned(), false)]);
        // Never answers for it.
        desk.desk().deaf = false;
        desk.desk().never_answers = vec![(0x00, 4)];
        let silent = answered(&mut gear, "mixer mute 5");
        assert_eq!(silent.text, "Sent the mute for ch5; the mixer hasn't confirmed it.");
    }

    /// Ticks for a while, for what must not happen.
    fn a_while(gear: &mut Gear) {
        let end = Instant::now() + Duration::from_millis(150);
        while Instant::now() < end {
            gear.tick();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn mute(channel: u8, on: bool) -> desk::Heard {
        desk::Heard::Set { msb: 0x00, lsb: channel - 1, coarse: 0, fine: u8::from(on) }
    }

    /// The studio's rule: each camera opens its own mic and closes the other two.
    fn three_cameras(gear: &mut Gear) {
        for row in ["1 unmute 1 mute 2 3", "2 unmute 2 mute 1 3", "3 unmute 3 mute 1 2"] {
            gear.mixer_command_here(&words(&format!("mixer follow {row}"))).expect("a row");
        }
    }

    /// The studio as it idles: mics 1 to 3 muted on the desk.
    fn idle_desk() -> desk::Fake {
        let fake = desk::Fake::start(Mode::Answer);
        for lsb in 0..3 {
            fake.set(0x00, lsb, 0x00, 0x01);
        }
        fake
    }

    #[test]
    fn with_nothing_set_up_nothing_runs() {
        let mut gear = gear(Duration::from_millis(300));
        gear.start();
        assert_eq!(gear.tick(), Tick { changed: false, again: None }, "no wake is asked for");
        assert_eq!(gear.mixer_part()["connected"], json!(false));
        assert_eq!(gear.atem_part(), json!({ "connected": false, "status": "off" }));
        assert_eq!(gear.program(), None);
    }

    #[test]
    fn a_change_of_camera_mutes_and_unmutes_the_mics() {
        let desk = idle_desk();
        let atem = switcher::Fake::start(switcher::studio(1));
        let mut gear = gear(Duration::from_millis(300));
        three_cameras(&mut gear);
        gear.mixer_command_here(&words("mixer allow mutes on")).expect("allow");
        gear.mixer_command_here(&words("mixer automation on")).expect("on");
        gear.mixer_command_here(&words(&format!("mixer connect {}", desk.typed()))).expect("the desk");
        gear.atem_command(&words(&format!("atem connect {}", atem.address))).expect("the switcher");
        assert!(until(&mut gear, |gear| gear.mixer.holds() && gear.program() == Some(1)));
        let tick = gear.tick();
        assert!(tick.again.is_some(), "it asks to be woken while a connection is open");
        // Camera 1 was on program as it began: the mics stay as the engineer left them.
        a_while(&mut gear);
        assert_eq!(desk.changes(), vec![], "nothing is sent until a camera changes");

        // Cut to camera 2: its mic opens first, then the others close.
        atem.push(&[switcher::program(0, 2)]);
        assert!(until(&mut gear, |_| desk.changes().len() == 3), "{:?}", desk.changes());
        assert_eq!(desk.changes(), vec![mute(2, false), mute(1, true), mute(3, true)]);
        // The part says what the desk read back, and the switcher's part the camera.
        let muted = |gear: &Gear, n: usize| gear.mixer_part()["channels"][n - 1]["muted"].clone();
        assert!(until(&mut gear, |gear| muted(gear, 2) == json!(false)));
        assert_eq!((muted(&gear, 1), muted(&gear, 3)), (json!(true), json!(true)));
        let part = gear.atem_part();
        assert_eq!(part["program"], json!({ "input": 2, "name": "Camera 2" }));
        assert_eq!(part["connected"], json!(true));
        assert_eq!(
            part["keyers"]["downstream"][0],
            json!({"n": 1, "on_air": false, "in_transition": false, "tie": false, "fill": 7, "key": 8})
        );
        assert!(!part.to_string().contains("127.0.0.1"), "never an address: {part}");

        // Tally is not the camera: our key and fill counted "on program" changes nothing, and
        // neither does preview or another mix effect.
        atem.push(&[
            switcher::tally(&[(2, true, false), (7, true, false), (8, true, false), (3, false, true)]),
            switcher::dsk_state(0, true, false, 0),
            switcher::preview(0, 3),
            switcher::program(1, 3),
        ]);
        assert!(until(&mut gear, |gear| {
            gear.atem_part()["tally"]["program"].as_array().is_some_and(|inputs| inputs.contains(&json!(7)))
        }));
        assert_eq!(gear.atem_part()["graphics_on_air"], json!(true));
        a_while(&mut gear);
        assert_eq!(desk.changes().len(), 3, "{:?}", desk.changes());

        // An input no row names (full-screen graphics) leaves the mics alone.
        atem.push(&[switcher::program(0, 3010)]);
        assert!(until(&mut gear, |gear| gear.program() == Some(3010)));
        a_while(&mut gear);
        assert_eq!(desk.changes().len(), 3);

        // Back to camera 3.
        atem.push(&[switcher::program(0, 3)]);
        assert!(until(&mut gear, |_| desk.changes().len() == 6), "{:?}", desk.changes());
        assert_eq!(desk.changes()[3..], [mute(3, false), mute(1, true), mute(2, true)]);
        // Only explicit mutes ever reached the desk.
        assert!(
            desk.desk()
                .heard
                .iter()
                .all(|heard| matches!(heard, desk::Heard::Get { .. } | desk::Heard::Set { msb: 0x00, lsb: 0..=2, .. }))
        );
    }

    /// Left alone with the desk and the switcher connected, pages are told nothing, and the
    /// mixer's worker sleeps. On 18 Dec the Room build on the Pi used about 11% of a core so;
    /// with the switcher alone, 0.3%.
    #[test]
    fn left_alone_with_both_connected_nothing_changes() {
        let desk = idle_desk();
        let atem = switcher::Fake::start(switcher::studio(1));
        let mut gear = gear(Duration::from_millis(300));
        gear.mixer_command_here(&words(&format!("mixer connect {}", desk.typed()))).expect("the desk");
        gear.atem_command(&words(&format!("atem connect {}", atem.address))).expect("the switcher");
        assert!(until(&mut gear, |gear| gear.mixer.holds() && gear.program() == Some(1)));
        assert!(until(&mut gear, |gear| gear.mixer.read_through()));
        let wakes = gear.mixer.wakes();
        let end = Instant::now() + Duration::from_secs(1);
        let mut changed = 0;
        while Instant::now() < end {
            changed += usize::from(gear.tick().changed);
            std::thread::sleep(LISTEN_EVERY);
        }
        assert_eq!(changed, 0, "nothing changed, so pages are told nothing");
        let woke = gear.mixer.wakes() - wakes;
        assert!(woke <= 10, "the mixer's threads woke {woke} times in an idle second");
    }

    #[test]
    fn the_rule_is_off_until_it_is_turned_on_and_stops_at_once() {
        let desk = idle_desk();
        let atem = switcher::Fake::start(switcher::studio(1));
        let mut gear = gear(Duration::from_millis(300));
        three_cameras(&mut gear);
        gear.mixer_command_here(&words("mixer allow mutes on")).expect("allow");
        gear.mixer_command_here(&words(&format!("mixer connect {}", desk.typed()))).expect("the desk");
        gear.atem_command(&words(&format!("atem connect {}", atem.address))).expect("the switcher");
        assert!(until(&mut gear, |gear| gear.mixer.holds() && gear.program() == Some(1)));
        // Automations off: a cut is watched, and nothing is sent.
        atem.push(&[switcher::program(0, 2)]);
        assert!(until(&mut gear, |gear| gear.program() == Some(2)));
        a_while(&mut gear);
        assert_eq!(desk.changes(), vec![]);
        // Turned on: still nothing, though camera 2 is up and mic 2 is muted. The next cut acts.
        gear.mixer_command_here(&words("mixer automation on")).expect("on");
        a_while(&mut gear);
        assert_eq!(desk.changes(), vec![], "turning the rule on sends nothing by itself");
        atem.push(&[switcher::program(0, 1)]);
        assert!(until(&mut gear, |_| desk.changes().len() == 3), "{:?}", desk.changes());
        assert_eq!(desk.changes(), vec![mute(1, false), mute(2, true), mute(3, true)]);
        // Off again: the next cut sends nothing, and isn't made up for when it comes back on.
        gear.mixer_command_here(&words("mixer automation off")).expect("off");
        atem.push(&[switcher::program(0, 2)]);
        assert!(until(&mut gear, |gear| gear.program() == Some(2)));
        a_while(&mut gear);
        gear.mixer_command_here(&words("mixer automation on")).expect("on");
        a_while(&mut gear);
        assert_eq!(desk.changes().len(), 3, "{:?}", desk.changes());
        // With mutes not allowed the rule's steps are refused, not sent.
        gear.mixer_command_here(&words("mixer allow mutes off")).expect("forbid");
        atem.push(&[switcher::program(0, 3)]);
        assert!(until(&mut gear, |gear| gear.program() == Some(3)));
        a_while(&mut gear);
        assert_eq!(desk.changes().len(), 3, "{:?}", desk.changes());
    }

    /// The real desk takes about five seconds to be read, and never answers for some channels.
    /// Until the read ends nothing is sent; a cut made meanwhile is made up for once, with the
    /// camera on program then.
    #[test]
    fn a_cut_while_the_desk_is_being_read_waits_for_the_read_and_is_made_up_for_once() {
        let desk = idle_desk();
        // Channels 8 and 10 never answer: each costs the whole wait, so the read takes a while.
        desk.desk().never_answers = vec![(0x00, 0x07), (0x00, 0x09)];
        let atem = switcher::Fake::start(switcher::studio(1));
        let mut gear = gear(Duration::from_secs(1));
        three_cameras(&mut gear);
        gear.mixer_command_here(&words("mixer allow mutes on")).expect("allow");
        gear.mixer_command_here(&words("mixer automation on")).expect("on");
        gear.atem_command(&words(&format!("atem connect {}", atem.address))).expect("the switcher");
        assert!(until(&mut gear, |gear| gear.program() == Some(1)));
        gear.mixer_command_here(&words(&format!("mixer connect {}", desk.typed()))).expect("the desk");
        assert!(until(&mut gear, |gear| gear.mixer.status == Status::Reading));
        // Two cuts while it is read: to camera 2, then to camera 3.
        atem.push(&[switcher::program(0, 2)]);
        assert!(until(&mut gear, |gear| gear.program() == Some(2)));
        atem.push(&[switcher::program(0, 3)]);
        assert!(until(&mut gear, |gear| gear.program() == Some(3)));
        assert_eq!(gear.mixer.status, Status::Reading, "still being read");
        assert_eq!(gear.mixer_part()["connected"], json!(false));
        assert_eq!(gear.mixer_part()["channels"], json!([]), "no mute is shown before the read ends");
        assert_eq!(desk.changes(), vec![], "nothing but gets while it is read");
        // The read ends, without channels 8 and 10; camera 3's row is sent, camera 2's never.
        assert!(until(&mut gear, |gear| gear.mixer.holds()), "{:?}", gear.mixer.status);
        assert!(until(&mut gear, |_| desk.changes().len() == 3), "{:?}", desk.changes());
        assert_eq!(desk.changes(), vec![mute(3, false), mute(1, true), mute(2, true)]);
        let numbers: Vec<u64> = gear.mixer_part()["channels"]
            .as_array()
            .expect("channels")
            .iter()
            .filter_map(|channel| channel["n"].as_u64())
            .collect();
        assert_eq!(numbers, [1, 2, 3, 4, 5, 6, 7, 9, 11, 12, 13, 14, 15, 16]);
        a_while(&mut gear);
        assert_eq!(desk.changes().len(), 3, "made up for once");
    }

    /// Cuts one after the other, each with a long row: the rate limit never lets a part of a row
    /// through (the new mics open, the old ones left open too), and the mics end as the last
    /// camera's row has them.
    #[test]
    fn quick_cuts_with_long_rows_end_as_the_last_row_says() {
        let desk = idle_desk();
        let atem = switcher::Fake::start(switcher::studio(1));
        let mut gear = gear(Duration::from_millis(300));
        gear.mixer_command_here(&words("mixer follow 2 unmute 1 2 3 4 5 6 mute 7 8 9 10 11 12")).expect("a row");
        gear.mixer_command_here(&words("mixer follow 3 unmute 7 8 9 10 11 12 mute 1 2 3 4 5 6")).expect("a row");
        gear.mixer_command_here(&words("mixer allow mutes on")).expect("allow");
        gear.mixer_command_here(&words("mixer automation on")).expect("on");
        gear.mixer_command_here(&words(&format!("mixer connect {}", desk.typed()))).expect("the desk");
        gear.atem_command(&words(&format!("atem connect {}", atem.address))).expect("the switcher");
        assert!(until(&mut gear, |gear| gear.mixer.holds() && gear.program() == Some(1)));
        atem.push(&[switcher::program(0, 2)]);
        assert!(until(&mut gear, |_| desk.changes().len() == 12), "{:?}", desk.changes());
        atem.push(&[switcher::program(0, 3)]);
        assert!(until(&mut gear, |gear| gear.program() == Some(3)));
        assert!(until(&mut gear, |_| desk.changes().len() > 12), "once there is room");
        a_while(&mut gear);
        let row: Vec<_> = (7..=12).map(|n| mute(n, false)).chain((1..=6).map(|n| mute(n, true))).collect();
        assert_eq!(desk.changes()[12..], row);
    }

    /// A desk away for longer than a moment: the engineer set the mics by hand meanwhile, so what
    /// was cut to is left alone as the desk comes back, and the next cut is followed again.
    #[test]
    fn a_cut_made_long_before_the_desk_is_back_is_not_made_up_for() {
        let desk = idle_desk();
        // Channels 8 and 10 never answer: the read takes two seconds and more.
        desk.desk().never_answers = vec![(0x00, 0x07), (0x00, 0x09)];
        let atem = switcher::Fake::start(switcher::studio(1));
        let mut gear = gear(Duration::from_secs(1));
        gear.make_up_for = Duration::from_millis(300);
        three_cameras(&mut gear);
        gear.mixer_command_here(&words("mixer allow mutes on")).expect("allow");
        gear.mixer_command_here(&words("mixer automation on")).expect("on");
        gear.atem_command(&words(&format!("atem connect {}", atem.address))).expect("the switcher");
        assert!(until(&mut gear, |gear| gear.program() == Some(1)));
        gear.mixer_command_here(&words(&format!("mixer connect {}", desk.typed()))).expect("the desk");
        assert!(until(&mut gear, |gear| gear.mixer.status == Status::Reading));
        atem.push(&[switcher::program(0, 2)]);
        assert!(until(&mut gear, |gear| gear.program() == Some(2)));
        let cut = Instant::now();
        assert!(!gear.mixer.holds(), "still being read");
        assert!(until(&mut gear, |gear| gear.mixer.holds()), "{:?}", gear.mixer.status);
        assert!(cut.elapsed() > gear.make_up_for, "the desk was away longer than that");
        a_while(&mut gear);
        assert_eq!(desk.changes(), vec![], "camera 2's row is not sent late");
        atem.push(&[switcher::program(0, 3)]);
        assert!(until(&mut gear, |_| desk.changes().len() == 3), "{:?}", desk.changes());
        assert_eq!(desk.changes(), vec![mute(3, false), mute(1, true), mute(2, true)]);
    }

    /// The engineer mutes a mic by hand, just before the desk's connection is lost for a moment or
    /// while it is away, and the camera whose row opens that mic is cut to meanwhile: what is made up
    /// for as the desk is back leaves his mic shut.
    #[test]
    fn a_mic_muted_by_hand_stays_shut_across_a_lost_connection() {
        for (when, before) in [("before it was lost", true), ("while it was away", false)] {
            let desk = idle_desk();
            desk.set(0x00, 0x01, 0x00, 0x00); // mic 2 open, camera 1 on program
            let atem = switcher::Fake::start(switcher::studio(1));
            let mut gear = gear(Duration::from_millis(300));
            three_cameras(&mut gear);
            gear.mixer_command_here(&words("mixer allow mutes on")).expect("allow");
            gear.mixer_command_here(&words("mixer automation on")).expect("on");
            gear.mixer_command_here(&words(&format!("mixer connect {}", desk.typed()))).expect("the desk");
            gear.atem_command(&words(&format!("atem connect {}", atem.address))).expect("the switcher");
            assert!(until(&mut gear, |gear| gear.mixer.holds() && gear.program() == Some(1)));
            let muted = |gear: &Gear| gear.mixer.muted(mixer::Strip::Input(2)) == Some(true);
            if before {
                desk.change(0x00, 0x01, 0x00, 0x01);
                assert!(until(&mut gear, muted), "{when}: heard");
                desk.desk().kick = true;
            } else {
                let mut held = desk.desk();
                held.kick = true;
                held.values.insert((0x00, 0x01), (0x00, 0x01));
            }
            assert!(until(&mut gear, |gear| !gear.mixer.holds()), "{when}: lost");
            atem.push(&[switcher::program(0, 2)]);
            assert!(until(&mut gear, |gear| gear.program() == Some(2)));
            assert!(until(&mut gear, |gear| gear.mixer.holds()), "{when}: back");
            assert!(until(&mut gear, |_| !desk.changes().is_empty()), "{when}: the cut is made up for");
            a_while(&mut gear);
            assert!(!desk.changes().contains(&mute(2, false)), "{when}: {:?}", desk.changes());
            assert!(muted(&gear), "{when}: still shut");
        }
    }

    /// The same, with his mute said by the desk just as the app asks for that value again, so it looks
    /// like the answer, and the line lost before the answer itself comes: nothing more is said of it,
    /// and as the desk is back it has what it last said. The mic stays shut.
    #[test]
    fn a_mic_muted_by_hand_as_it_is_asked_for_and_the_line_goes_stays_shut() {
        let desk = idle_desk();
        desk.set(0x00, 0x01, 0x00, 0x00); // mic 2 open, camera 1 on program
        // Its first get is the read on connecting; the second asks again, as after a scene.
        desk.desk().hand_as_asked = Some((2, ((0x00, 0x01), (0x00, 0x01))));
        let atem = switcher::Fake::start(switcher::studio(1));
        let mut gear = gear(Duration::from_millis(300));
        three_cameras(&mut gear);
        gear.mixer_command_here(&words("mixer allow mutes on")).expect("allow");
        gear.mixer_command_here(&words("mixer automation on")).expect("on");
        gear.atem_command(&words(&format!("atem connect {}", atem.address))).expect("the switcher");
        assert!(until(&mut gear, |gear| gear.program() == Some(1)));
        gear.mixer_command_here(&words(&format!("mixer connect {}", desk.typed()))).expect("the desk");
        let muted = |gear: &Gear| gear.mixer.muted(mixer::Strip::Input(2)) == Some(true);
        assert!(until(&mut gear, |gear| desk.desk().connections == 2 && muted(gear)), "{:?}", gear.mixer.status);
        atem.push(&[switcher::program(0, 2)]);
        assert!(until(&mut gear, |_| !desk.changes().is_empty()), "the cut is made up for");
        a_while(&mut gear);
        assert_eq!(desk.changes(), vec![mute(1, true), mute(3, true)], "mic 2 isn't opened");
        assert!(muted(&gear), "still shut");
    }

    fn past_two_seconds(gear: &mut Gear) {
        let end = Instant::now() + Duration::from_millis(2600);
        while Instant::now() < end {
            a_while(gear);
        }
    }

    /// The engineer opens a mic, and a camera that shuts it is cut to just then: the mic stays open,
    /// also when the desk no longer wins. (Opened once nothing is being asked for any more: a hand on a
    /// value just being asked for is known for one only by the answer that comes after it.)
    #[test]
    fn a_mic_the_engineer_opened_is_never_shut_afterwards() {
        let desk = idle_desk();
        let atem = switcher::Fake::start(switcher::studio(3));
        let mut gear = gear(Duration::from_millis(300));
        // Until this test says otherwise, however slow the computer is.
        gear.mixer.settings.desk_wins_seconds = 600;
        three_cameras(&mut gear);
        gear.mixer_command_here(&words("mixer allow mutes on")).expect("allow");
        gear.mixer_command_here(&words("mixer automation on")).expect("on");
        gear.mixer_command_here(&words(&format!("mixer connect {}", desk.typed()))).expect("the desk");
        gear.atem_command(&words(&format!("atem connect {}", atem.address))).expect("the switcher");
        assert!(until(&mut gear, |gear| gear.mixer.read_through() && gear.program() == Some(3)));
        let muted = |gear: &Gear| gear.mixer.muted(mixer::Strip::Input(1));
        assert_eq!(muted(&gear), Some(true), "the desk answers for it");
        desk.change(0x00, 0x00, 0x00, 0x00);
        assert!(until(&mut gear, |gear| muted(gear) == Some(false)), "opened by hand");
        atem.push(&[switcher::program(0, 2)]);
        assert!(until(&mut gear, |_| desk.changes().len() == 2), "{:?}", desk.changes());
        gear.mixer.settings.desk_wins_seconds = 0;
        a_while(&mut gear);
        assert_eq!(desk.changes(), vec![mute(2, false), mute(3, true)], "nothing shuts mic 1");
        assert_eq!(muted(&gear), Some(false));
        // The next cut that names it does.
        atem.push(&[switcher::program(0, 3)]);
        assert!(until(&mut gear, |_| desk.changes().contains(&mute(1, true))), "{:?}", desk.changes());
    }

    /// The engineer opens a mic just as its mute is asked for again, so that it looks like the answer, and
    /// a camera that shuts it is cut to before the answer itself is there: the rest of the row goes at once,
    /// and the mic stays open. Nor is it shut later when another camera is cut to or the line goes meanwhile.
    #[test]
    fn a_mic_opened_by_hand_just_as_it_is_asked_for_is_not_shut_by_a_cut() {
        for meanwhile in ["the answer comes", "another camera", "the line goes"] {
            let desk = idle_desk();
            // The read on connecting is answered (30 mutes and 34 levels); what is asked again isn't yet.
            desk.desk().answers = Some(64);
            let atem = switcher::Fake::start(switcher::studio(3));
            // An answer may take as long as it likes, so that only what happens ends the wait.
            let mut gear = gear(Duration::from_secs(60));
            three_cameras(&mut gear);
            gear.mixer_command_here(&words("mixer allow mutes on")).expect("allow");
            gear.mixer_command_here(&words("mixer automation on")).expect("on");
            gear.mixer_command_here(&words(&format!("mixer connect {}", desk.typed()))).expect("the desk");
            gear.atem_command(&words(&format!("atem connect {}", atem.address))).expect("the switcher");
            assert!(until(&mut gear, |gear| gear.mixer.holds() && gear.program() == Some(3)));
            let get = desk::Heard::Get { msb: 0x00, lsb: 0x00 };
            let gets = || desk.desk().heard.iter().filter(|heard| **heard == get).count();
            assert!(until(&mut gear, |_| gets() >= 2), "{meanwhile}: asked for again");
            desk.change(0x00, 0x00, 0x00, 0x00);
            let mic = mixer::Strip::Input(1);
            assert!(until(&mut gear, |gear| gear.mixer.muted(mic) == Some(false)), "{meanwhile}: opened by hand");
            atem.push(&[switcher::program(0, 2)]);
            assert!(until(&mut gear, |_| desk.changes().len() >= 2), "{meanwhile}: {:?}", desk.changes());
            a_while(&mut gear);
            assert_eq!(desk.changes(), vec![mute(2, false), mute(3, true)], "{meanwhile}: the others at once");
            assert_eq!(gear.mixer.still_to_shut(), [mic], "{meanwhile}");
            match meanwhile {
                "the answer comes" => desk.desk().answers = None,
                "another camera" => atem.push(&[switcher::program(0, 7)]),
                _ => desk.desk().kick = true,
            }
            assert!(until(&mut gear, |gear| gear.mixer.still_to_shut().is_empty()), "{meanwhile}: known by now");
            a_while(&mut gear);
            assert_eq!(desk.changes().len(), 2, "{meanwhile}: nothing shuts mic 1: {:?}", desk.changes());
        }
    }

    /// The same hand where the desk is set never to win: the cut shuts the mic with the rest of its row.
    #[test]
    fn a_mic_opened_by_hand_is_shut_at_once_where_the_desk_never_wins() {
        let desk = idle_desk();
        // The read on connecting is answered (30 mutes and 34 levels); what is asked again isn't.
        desk.desk().answers = Some(64);
        let atem = switcher::Fake::start(switcher::studio(3));
        // Longer than this test looks, so that a mute that waits isn't sent.
        let mut gear = gear(Duration::from_secs(60));
        gear.mixer.settings.desk_wins_seconds = 0;
        three_cameras(&mut gear);
        gear.mixer_command_here(&words("mixer allow mutes on")).expect("allow");
        gear.mixer_command_here(&words("mixer automation on")).expect("on");
        gear.mixer_command_here(&words(&format!("mixer connect {}", desk.typed()))).expect("the desk");
        gear.atem_command(&words(&format!("atem connect {}", atem.address))).expect("the switcher");
        assert!(until(&mut gear, |gear| gear.mixer.holds() && gear.program() == Some(3)));
        let get = desk::Heard::Get { msb: 0x00, lsb: 0x00 };
        let gets = || desk.desk().heard.iter().filter(|heard| **heard == get).count();
        assert!(until(&mut gear, |_| gets() >= 2), "asked for again");
        desk.change(0x00, 0x00, 0x00, 0x00);
        let mic = mixer::Strip::Input(1);
        assert!(until(&mut gear, |gear| gear.mixer.muted(mic) == Some(false)), "opened by hand");
        atem.push(&[switcher::program(0, 2)]);
        assert!(until(&mut gear, |_| desk.changes().contains(&mute(1, true))), "{:?}", desk.changes());
        assert!(gear.mixer.still_to_shut().is_empty(), "nothing waits");
    }

    /// A scene opens a mic, which is found as the desk is asked again, and a camera that shuts the mic is
    /// cut to just then. No hand was on it: it is shut all the same, a moment later.
    #[test]
    fn a_mic_a_scene_opened_is_shut_by_the_cut_that_follows() {
        let desk = idle_desk();
        desk.desk().scenes.insert(2, vec![((0x00, 0x00), (0x00, 0x00))]);
        let atem = switcher::Fake::start(switcher::studio(3));
        let mut gear = gear(Duration::from_millis(300));
        three_cameras(&mut gear);
        gear.mixer.settings.allow.scenes = true;
        gear.mixer_command_here(&words("mixer allow mutes on")).expect("allow");
        gear.mixer_command_here(&words("mixer automation on")).expect("on");
        gear.mixer_command_here(&words(&format!("mixer connect {}", desk.typed()))).expect("the desk");
        gear.atem_command(&words(&format!("atem connect {}", atem.address))).expect("the switcher");
        assert!(until(&mut gear, |gear| gear.mixer.read_through() && gear.program() == Some(3)));
        gear.mixer.act(mixer::Action::Scene(3), mixer::Origin::Person).expect("the scene");
        let mic = mixer::Strip::Input(1);
        assert!(until(&mut gear, |gear| gear.mixer.muted(mic) == Some(false)), "opened by the scene");
        atem.push(&[switcher::program(0, 2)]);
        assert!(until(&mut gear, |_| desk.changes().contains(&mute(1, true))), "{:?}", desk.changes());
        a_while(&mut gear);
        let mutes: Vec<_> =
            desk.changes().into_iter().filter(|heard| !matches!(heard, desk::Heard::Scene { .. })).collect();
        assert_eq!(mutes.len(), 3, "each once: {mutes:?}");
        assert!(mutes.contains(&mute(2, false)) && mutes.contains(&mute(3, true)), "{mutes:?}");
        assert_eq!(gear.mixer.muted(mic), Some(true));
    }

    /// The engineer shuts a mic just as its mute is asked for again, so that it looks like the answer, and a
    /// camera that opens it is cut to before the answer itself is there: the rest of the row goes at once, and
    /// the mic stays shut. Nor is it opened later when another camera is cut to or the line goes meanwhile.
    #[test]
    fn a_mic_shut_by_hand_just_as_it_is_asked_for_is_not_opened_by_a_cut() {
        for meanwhile in ["the answer comes", "another camera", "the line goes"] {
            let desk = idle_desk();
            // Mic 2 is open. The read on connecting is answered (30 mutes and 34 levels); what is asked again isn't yet.
            desk.set(0x00, 0x01, 0x00, 0x00);
            desk.desk().answers = Some(64);
            let atem = switcher::Fake::start(switcher::studio(3));
            // An answer may take as long as it likes, so that only what happens ends the wait.
            let mut gear = gear(Duration::from_secs(60));
            three_cameras(&mut gear);
            gear.mixer_command_here(&words("mixer allow mutes on")).expect("allow");
            gear.mixer_command_here(&words("mixer automation on")).expect("on");
            gear.mixer_command_here(&words(&format!("mixer connect {}", desk.typed()))).expect("the desk");
            gear.atem_command(&words(&format!("atem connect {}", atem.address))).expect("the switcher");
            assert!(until(&mut gear, |gear| gear.mixer.holds() && gear.program() == Some(3)));
            let get = desk::Heard::Get { msb: 0x00, lsb: 0x01 };
            let gets = || desk.desk().heard.iter().filter(|heard| **heard == get).count();
            assert!(until(&mut gear, |_| gets() >= 2), "{meanwhile}: asked for again");
            let mic = mixer::Strip::Input(2);
            assert_eq!(gear.mixer.muted(mic), Some(false), "{meanwhile}: open before");
            desk.change(0x00, 0x01, 0x00, 0x01);
            assert!(until(&mut gear, |gear| gear.mixer.muted(mic) == Some(true)), "{meanwhile}: shut by hand");
            atem.push(&[switcher::program(0, 2)]);
            assert!(until(&mut gear, |_| desk.changes().len() >= 2), "{meanwhile}: {:?}", desk.changes());
            a_while(&mut gear);
            assert_eq!(desk.changes(), vec![mute(1, true), mute(3, true)], "{meanwhile}: the others at once");
            assert_eq!(gear.mixer.still_to_open(), [mic], "{meanwhile}");
            match meanwhile {
                "the answer comes" => desk.desk().answers = None,
                "another camera" => atem.push(&[switcher::program(0, 7)]),
                _ => desk.desk().kick = true,
            }
            assert!(until(&mut gear, |gear| gear.mixer.still_to_open().is_empty()), "{meanwhile}: known by now");
            a_while(&mut gear);
            assert_eq!(desk.changes().len(), 2, "{meanwhile}: nothing opens mic 2: {:?}", desk.changes());
        }
    }

    /// A scene shuts a mic, which is found as the desk is asked again, and a camera that opens the mic is
    /// cut to just then. No hand was on it: it is opened all the same, a moment later.
    #[test]
    fn a_mic_a_scene_shut_is_opened_by_the_cut_that_follows() {
        let desk = idle_desk();
        desk.set(0x00, 0x01, 0x00, 0x00);
        desk.desk().scenes.insert(2, vec![((0x00, 0x01), (0x00, 0x01))]);
        let atem = switcher::Fake::start(switcher::studio(3));
        let mut gear = gear(Duration::from_millis(300));
        three_cameras(&mut gear);
        gear.mixer.settings.allow.scenes = true;
        gear.mixer_command_here(&words("mixer allow mutes on")).expect("allow");
        gear.mixer_command_here(&words("mixer automation on")).expect("on");
        gear.mixer_command_here(&words(&format!("mixer connect {}", desk.typed()))).expect("the desk");
        gear.atem_command(&words(&format!("atem connect {}", atem.address))).expect("the switcher");
        assert!(until(&mut gear, |gear| gear.mixer.read_through() && gear.program() == Some(3)));
        gear.mixer.act(mixer::Action::Scene(3), mixer::Origin::Person).expect("the scene");
        let mic = mixer::Strip::Input(2);
        assert!(until(&mut gear, |gear| gear.mixer.muted(mic) == Some(true)), "shut by the scene");
        atem.push(&[switcher::program(0, 2)]);
        assert!(until(&mut gear, |_| desk.changes().contains(&mute(2, false))), "{:?}", desk.changes());
        a_while(&mut gear);
        let mutes: Vec<_> =
            desk.changes().into_iter().filter(|heard| !matches!(heard, desk::Heard::Scene { .. })).collect();
        assert_eq!(mutes.len(), 3, "each once: {mutes:?}");
        assert!(mutes.contains(&mute(1, true)) && mutes.contains(&mute(3, true)), "{mutes:?}");
        assert_eq!(gear.mixer.muted(mic), Some(false));
    }

    /// The desk never answered for mic 2's mute, and says very late that it is open, which looks like
    /// a hand on it. A camera cut to just then shuts mic 2: not yet, but once the desk no longer
    /// wins. Not if anybody moves the mic meanwhile, at the desk or here, or cuts to another camera,
    /// or turns the rule off; and a mic to be opened is never opened late.
    #[test]
    fn a_mic_that_perhaps_no_hand_opened_is_shut_once_the_desk_no_longer_wins() {
        for meanwhile in ["nothing", "at the desk", "here", "another camera", "rule off", "to be opened"] {
            let desk = idle_desk();
            desk.desk().never_answers = vec![(0x00, 0x01)];
            let atem = switcher::Fake::start(switcher::studio(3));
            let mut gear = gear(Duration::from_millis(100));
            gear.mixer.settings.desk_wins_seconds = 2;
            three_cameras(&mut gear);
            gear.mixer_command_here(&words("mixer allow mutes on")).expect("allow");
            gear.mixer_command_here(&words("mixer automation on")).expect("on");
            gear.mixer_command_here(&words(&format!("mixer connect {}", desk.typed()))).expect("the desk");
            gear.atem_command(&words(&format!("atem connect {}", atem.address))).expect("the switcher");
            assert!(until(&mut gear, |gear| gear.mixer.holds() && gear.program() == Some(3)));
            let mic = mixer::Strip::Input(2);
            assert_eq!(gear.mixer.muted(mic), None, "never answered for");
            let opened = meanwhile == "to be opened";
            desk.change(0x00, 0x01, 0x00, u8::from(opened));
            assert!(until(&mut gear, |gear| gear.mixer.muted(mic) == Some(opened)), "{meanwhile}: heard");
            let camera = if opened { 2 } else { 1 };
            atem.push(&[switcher::program(0, camera)]);
            assert!(until(&mut gear, |_| desk.changes().len() == 2), "{meanwhile}: {:?}", desk.changes());
            let of_mic = |desk: &desk::Fake| -> Vec<_> {
                desk.changes().into_iter().filter(|heard| [mute(2, true), mute(2, false)].contains(heard)).collect()
            };
            assert_eq!(of_mic(&desk), vec![], "{meanwhile}: the desk wins");
            match meanwhile {
                "at the desk" => {
                    desk.change(0x00, 0x01, 0x00, 0x01);
                    desk.change(0x00, 0x01, 0x00, 0x00);
                }
                "here" => drop(gear.mixer_command_here(&words("mixer unmute 2")).expect("unmute")),
                "another camera" => atem.push(&[switcher::program(0, 7)]),
                "rule off" => drop(gear.mixer_command_here(&words("mixer automation off")).expect("off")),
                _ => {}
            }
            past_two_seconds(&mut gear);
            let sent = match meanwhile {
                // Once, never twice.
                "nothing" => vec![mute(2, true)],
                "here" => vec![mute(2, false)],
                _ => vec![],
            };
            assert_eq!(of_mic(&desk), sent, "{meanwhile}");
        }
    }

    /// The switcher let go and taken up again, with another camera on program by then: nobody cut
    /// to it while the rule watched, so the mics stay as they are until the next cut.
    #[test]
    fn a_cut_made_while_the_switcher_was_away_is_not_made_up_for() {
        let desk = idle_desk();
        let atem = switcher::Fake::start(switcher::studio(1));
        let mut gear = gear(Duration::from_millis(300));
        three_cameras(&mut gear);
        gear.mixer_command_here(&words("mixer allow mutes on")).expect("allow");
        gear.mixer_command_here(&words("mixer automation on")).expect("on");
        gear.mixer_command_here(&words(&format!("mixer connect {}", desk.typed()))).expect("the desk");
        gear.atem_command(&words(&format!("atem connect {}", atem.address))).expect("the switcher");
        assert!(until(&mut gear, |gear| gear.mixer.holds() && gear.program() == Some(1)));
        a_while(&mut gear);
        gear.atem_command(&words("atem off")).expect("off");
        a_while(&mut gear);
        // Another camera on program as it is found again.
        let atem = switcher::Fake::start(switcher::studio(2));
        gear.atem_command(&words(&format!("atem connect {}", atem.address))).expect("the switcher");
        assert!(until(&mut gear, |gear| gear.program() == Some(2)));
        a_while(&mut gear);
        assert_eq!(desk.changes(), vec![], "nothing is sent for a cut nobody saw");
        assert!(std::mem::take(&mut gear.cut_missed), "and the notices say so");
        // Away and back with the same camera: nothing to say.
        gear.atem_command(&words("atem off")).expect("off");
        a_while(&mut gear);
        gear.atem_command(&words("atem on")).expect("on");
        assert!(until(&mut gear, |gear| gear.program() == Some(2)));
        a_while(&mut gear);
        assert!(!gear.cut_missed);
        atem.push(&[switcher::program(0, 3)]);
        assert!(until(&mut gear, |_| desk.changes().len() == 3), "{:?}", desk.changes());
        assert_eq!(desk.changes(), vec![mute(3, false), mute(1, true), mute(2, true)]);
    }

    /// Taking the desk over on the day: automations on, the switcher connected, and cuts made
    /// before the desk's connection is asked for. Connecting opens no mic; the next cut does.
    #[test]
    fn connecting_to_the_desk_sends_nothing_until_the_next_cut() {
        let desk = idle_desk();
        let atem = switcher::Fake::start(switcher::studio(1));
        let mut gear = gear(Duration::from_millis(300));
        three_cameras(&mut gear);
        gear.mixer_command_here(&words("mixer allow mutes on")).expect("allow");
        gear.mixer_command_here(&words("mixer automation on")).expect("on");
        gear.atem_command(&words(&format!("atem connect {}", atem.address))).expect("the switcher");
        assert!(until(&mut gear, |gear| gear.program() == Some(1)));
        atem.push(&[switcher::program(0, 2)]);
        assert!(until(&mut gear, |gear| gear.program() == Some(2)));
        // The switcher's thread may have changed the camera after the rule last looked: one more
        // look, as the window's next tick would take, before the desk is asked for.
        gear.tick();
        gear.mixer_command_here(&words(&format!("mixer connect {}", desk.typed()))).expect("the desk");
        assert!(until(&mut gear, |gear| gear.mixer.holds()));
        a_while(&mut gear);
        assert_eq!(desk.changes(), vec![], "camera 2 was up before the desk was asked for: mic 2 stays muted");
        atem.push(&[switcher::program(0, 1)]);
        assert!(until(&mut gear, |_| desk.changes().len() == 3), "{:?}", desk.changes());
    }

    /// From a page or a paired device only channels are muted, and the desk's address isn't told.
    #[test]
    fn from_outside_only_channels_are_muted_and_no_address_is_told() {
        let desk = idle_desk();
        let mut gear = gear(Duration::from_millis(300));
        gear.mixer_command_here(&words("mixer allow mutes on")).expect("allow");
        gear.mixer_command_here(&words("mixer allow masters on")).expect("allow");
        gear.mixer_command_here(&words("mixer name main House")).expect("name");
        gear.mixer_command_here(&words(&format!("mixer connect {}", desk.typed()))).expect("the desk");
        assert!(until(&mut gear, |gear| gear.mixer.read_through()));
        for switch in ["levels", "pan", "softkeys", "scenes"] {
            gear.mixer_command_here(&words(&format!("mixer allow {switch} on"))).expect("allow");
        }
        for line in [
            "mixer mute main",
            "mixer mute 1 lr",
            "mixer unmute out1",
            "mixer mute mg1",
            "mixer mute dca1",
            "mixer mute House",
            "mixer toggle main",
            "mixer toggle House",
            "mixer toggle out1",
            "mixer level main -10",
            "mixer level lr up",
            "mixer level main off",
            "mixer level out1 0",
            "mixer level dca1 down",
            "mixer level fxin1 -5",
            "mixer level House -10",
            "mixer pan House left",
        ] {
            let refused = gear.mixer_command(&words(line), true).expect_err(line);
            assert!(refused.contains("Only a channel"), "{line}: {refused}");
        }
        // What these do is the desk's to say, and may be Main LR's.
        for line in ["mixer softkey 1", "mixer scene 3 --yes"] {
            let refused = gear.mixer_command(&words(line), true).expect_err(line);
            assert!(refused.contains("only sent at the computer"), "{line}: {refused}");
        }
        a_while(&mut gear);
        assert_eq!(desk.changes(), vec![], "nothing of them reached the desk");
        gear.mixer_command(&words("mixer unmute 1 st1 usb"), true).expect("channels");
        gear.mixer_command(&words("mixer toggle 1"), true).expect("a channel's mute, turned round");
        gear.mixer_command(&words("mixer level 1 -10"), true).expect("a channel's level");
        gear.mixer_command(&words("mixer pan 1 main left"), true).expect("a channel's pan");
        let status = gear.mixer_command(&words("mixer status"), true).expect("status");
        assert!(
            !status.text.contains("127.0.0.1") && !status.data.to_string().contains("127.0.0.1"),
            "{}",
            status.text
        );
        assert!(gear.mixer_command_here(&words("mixer status")).expect("status").text.contains("127.0.0.1"));
        // At the computer the masters are the operator's.
        gear.mixer_command_here(&words("mixer mute out1")).expect("at the computer");
    }

    #[test]
    fn each_has_its_off_switch_and_comes_back_with_the_app() {
        let dir = crate::test_folder::folder().join(format!("sp-gear-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let files = || (dir.join(mixer::store::FILE), dir.join(atem::FILE));
        let open_at = |computer: &str| {
            let (mixer, atem) = files();
            let computer = Some(computer.to_owned());
            Gear::with(
                Connection::at(Some(mixer), timing(Duration::from_millis(300)), computer.clone()),
                Atem::at(Some(atem), Arc::new(|_: &str| {}), computer),
            )
        };
        let open = || open_at("church");
        let desk = idle_desk();
        let atem = switcher::Fake::start(switcher::studio(1));
        {
            let mut gear = open();
            gear.start();
            assert_eq!(gear.tick().again, None, "a new data folder connects to nothing");
            three_cameras(&mut gear);
            gear.mixer_command_here(&words("mixer allow mutes on")).expect("allow");
            gear.mixer_command_here(&words("mixer automation on")).expect("on");
            gear.mixer_command_here(&words(&format!("mixer connect {}", desk.typed()))).expect("the desk");
            gear.atem_command(&words(&format!("atem connect {}", atem.address))).expect("the switcher");
            assert!(until(&mut gear, |gear| gear.mixer.holds() && gear.program() == Some(1)));
        }
        // The library synced to a computer in the office: the names and rows are offered there, and
        // nothing touches the gear, there or at its next start, whatever is set there.
        for (start, said) in [("the first", 2), ("the next", 0)] {
            let mut gear = open_at("office");
            let told = gear.take_never_here();
            assert_eq!(told.len(), said, "{start}: told once");
            assert_eq!(told.iter().any(|told| told.contains("Mixer automations")), said > 0, "{start}: {told:?}");
            gear.start();
            assert_eq!(gear.tick().again, None, "{start}: nothing runs");
            assert!(!gear.mixer.armed, "{start}: no rule acts");
            assert_eq!(gear.mixer.settings.follow.len(), 3, "{start}: offered with the library");
            gear.mixer_command_here(&words("mixer name 1 Pastor")).expect("a name typed there");
        }
        // Connected there by somebody: connected, and its rules still wait to be switched on.
        {
            let mut gear = open_at("office");
            gear.mixer_command_here(&words("mixer connect")).expect("the address is shared");
            assert!(until(&mut gear, |gear| gear.mixer.holds()));
            assert!(!gear.mixer.armed);
            gear.mixer_command_here(&words("mixer disconnect --yes")).expect("off there");
        }
        // The church's computer starts again, whatever was switched at the office: both connect,
        // the rule is on, and the next cut acts. The camera that was on program as it started
        // changes nothing.
        {
            let mut gear = open();
            assert!(gear.take_never_here().is_empty(), "switched on here");
            gear.start();
            assert!(until(&mut gear, |gear| gear.mixer.holds() && gear.program() == Some(1)));
            a_while(&mut gear);
            assert_eq!(desk.changes(), vec![]);
            atem.push(&[switcher::program(0, 2)]);
            assert!(until(&mut gear, |_| desk.changes().len() == 3), "{:?}", desk.changes());
            // Each off switch: the connection is let go, and the address kept.
            gear.atem_command(&words("atem off")).expect("off");
            gear.mixer_command_here(&words("mixer disconnect --yes")).expect("off");
            assert_eq!(gear.tick().again, None, "both off: nothing runs");
            assert_eq!(gear.atem_part(), json!({ "connected": false, "status": "off" }));
            assert!(!gear.atem.config().address.is_empty() && !gear.mixer.settings.address.is_empty());
        }
        // And they stay off when the app starts again, until turned on.
        {
            let mut gear = open();
            gear.start();
            assert_eq!(gear.tick().again, None, "left off, so off");
            gear.atem_command(&words("atem on")).expect("on");
            gear.mixer_command_here(&words("mixer connect")).expect("the address kept");
            assert!(until(&mut gear, |gear| gear.mixer.holds() && gear.program().is_some()));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two rooms with one library, each with its own desk and switcher: each computer comes back to
    /// its own at every start, with its own camera rows, links, names, limits and keyer, its rule on,
    /// whatever is typed or saved in the other room, and nothing has to be said again. A computer that
    /// never had gear is offered what was saved last, and keeps its own once something is set there.
    #[test]
    fn two_rooms_with_one_library_each_keep_their_own_gear() {
        let dir = crate::test_folder::folder().join(format!("sp-gear-rooms-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let open_at = |computer: &str| {
            let computer = Some(computer.to_owned());
            Gear::with(
                Connection::at(
                    Some(dir.join(mixer::store::FILE)),
                    timing(Duration::from_millis(300)),
                    computer.clone(),
                ),
                Atem::at(Some(dir.join(atem::FILE)), Arc::new(|_: &str| {}), computer),
            )
        };
        let rooms = [
            ("church", idle_desk(), switcher::Fake::start(switcher::studio(1)), 1),
            ("chapel", idle_desk(), switcher::Fake::start(switcher::studio(2)), 2),
        ];
        // The same cameras in both rooms, and other microphones.
        let set: [&[&str]; 2] = [
            &["mixer follow 3 unmute 1 mute 2", "mixer allow mutes on", "mixer name 1 Pastor", "atem allow cut"],
            &[
                "mixer follow 3 unmute 2 mute 1",
                "mixer allow mutes on",
                "mixer allow levels on",
                "mixer link 7",
                "mixer ceiling -6",
                "mixer name 2 Reader",
                "atem keyer fill 5 key 6",
            ],
        ];
        let kept = |gear: &Gear| (gear.mixer.settings.clone(), gear.atem.config().clone());
        let mut own = Vec::new();
        for ((computer, desk, switcher, program), set) in rooms.iter().zip(set) {
            let mut gear = open_at(computer);
            gear.mixer_command_here(&words("mixer follow clear")).expect("none of the other room's");
            for line in set {
                match line.starts_with("mixer") {
                    true => gear.mixer_command_here(&words(line)).expect(line),
                    false => gear.atem_command(&words(line)).expect(line),
                };
            }
            gear.mixer_command_here(&words(&format!("mixer connect {}", desk.typed()))).expect("the desk");
            gear.atem_command(&words(&format!("atem connect {}", switcher.address))).expect("the switcher");
            gear.mixer_command_here(&words("mixer automation on")).expect("on");
            assert!(until(&mut gear, |gear| gear.mixer.holds() && gear.program() == Some(*program)));
            own.push(kept(&gear));
        }
        for start in 1..=2 {
            for ((computer, desk, _, program), own) in rooms.iter().zip(&mut own) {
                let connections = desk.desk().connections;
                let mut gear = open_at(computer);
                assert!(gear.take_never_here().is_empty(), "{computer}, start {start}: nothing to say");
                assert_eq!(kept(&gear), *own, "{computer}, start {start}: all of it its own");
                gear.start();
                assert!(
                    until(&mut gear, |gear| gear.mixer.holds() && gear.program() == Some(*program)),
                    "{computer}, start {start}: its own"
                );
                assert!(gear.mixer.armed, "{computer}, start {start}: its rule is on");
                assert_eq!(desk.desk().connections, connections + 1);
                // Saved, so the library has this room's by the other's next start.
                gear.mixer_command_here(&words(&format!("mixer name {} Choir", start + 3))).expect("a name");
                gear.mixer_command_here(&words(&format!("mixer name {}", start + 3))).expect("and off");
                gear.atem_command(&words(if start == 1 { "atem allow cut" } else { "atem forbid cut" }))
                    .expect("a switch");
                *own = kept(&gear);
            }
        }
        // The church's cut opens the church's microphone, though the chapel saved last.
        let (_, desk, switcher, _) = &rooms[0];
        let mut gear = open_at("church");
        gear.start();
        assert!(until(&mut gear, |gear| gear.mixer.holds() && gear.program() == Some(1)));
        switcher.push(&[switcher::program(0, 3)]);
        assert!(until(&mut gear, |_| desk.changes().len() >= 2), "{:?}", desk.changes());
        a_while(&mut gear);
        let changes = desk.changes();
        assert!(
            changes.len() == 2 && changes.contains(&mute(1, false)) && changes.contains(&mute(2, true)),
            "{changes:?}"
        );
        assert_eq!(rooms[1].1.changes(), vec![], "nothing at the chapel's");
        drop(gear);
        // Off, what is set stays this room's.
        let (_, chapel, ..) = &rooms[1];
        let mut gear = open_at("chapel");
        gear.mixer_command_here(&words("mixer disconnect --yes")).expect("off");
        drop(gear);
        let mut gear = open_at("church");
        gear.mixer_command_here(&words("mixer name 3 Choir")).expect("a name");
        gear.atem_command(&words("atem allow cut")).expect("a switch");
        drop(gear);
        assert_eq!(open_at("chapel").mixer.where_to(), chapel.typed());
        // Never switched on at the office: it is offered what the library has, before and after that
        // was said. What is set there is its own, and it takes no more of the library's.
        let mut gear = open_at("office");
        assert_eq!((gear.take_never_here().len(), gear.mixer.where_to()), (2, rooms[0].1.typed()));
        drop(gear);
        drop(open_at("chapel").mixer_command_here(&words("mixer connect")).expect("the chapel's own"));
        let mut gear = open_at("office");
        assert_eq!(gear.mixer.where_to(), chapel.typed(), "the last one saved anywhere");
        gear.mixer_command_here(&words("mixer name 4 Office")).expect("a name");
        drop(gear);
        drop(open_at("church").mixer_command_here(&words("mixer connect")).expect("the church's own"));
        let mut gear = open_at("office");
        assert_eq!(gear.mixer.where_to(), chapel.typed(), "taken once");
        assert!(gear.take_never_here().is_empty() && !gear.mixer.settings.connect);
        drop(gear);
        // Connected in the hall on what it is offered: what the church allowed isn't allowed there.
        let (_, desk, switcher, _) = &rooms[0];
        let (changes, received) = (desk.changes().len(), switcher.inner().received.len());
        let mut gear = open_at("hall");
        gear.mixer_command_here(&words("mixer connect")).expect("the address offered");
        gear.atem_command(&words("atem on")).expect("the address offered");
        assert!(until(&mut gear, |gear| gear.mixer.holds() && gear.program().is_some()));
        let refused = gear.mixer_command_here(&words("mixer mute 1")).expect_err("not allowed in the hall");
        assert!(refused.contains("allow mutes on"), "{refused}");
        let refused = gear.atem_command(&words("atem cut")).expect_err("not allowed in the hall");
        assert!(refused.contains("switch (cut) is off"), "{refused}");
        a_while(&mut gear);
        assert_eq!((desk.changes().len(), switcher.inner().received.len()), (changes, received), "nothing sent");
        drop(gear);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
