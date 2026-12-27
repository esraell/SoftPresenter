//! What may be sent to the desk, and from where. A step is checked here before it is made into
//! bytes; what is refused is never sent, and says why.
//!
//! - **Each kind of step has its own switch** (mutes, levels, pan, soft keys, scenes), all off
//!   until someone turns them on ([`super::Allow`]).
//! - **By itself** (a rule, a macro, a slide's or a media item's steps), only explicit steps are
//!   sent: a mute on or off, an absolute level or pan; never a toggle or a step up or down, which
//!   would turn the desk's state, whatever it is, into its opposite. Never a scene (it replaces
//!   the desk's gains and mutes, and can't be undone), never a soft key (it does whatever the desk
//!   has it set to, which a scene changes). Never Main LR; outputs, mute groups and DCAs only
//!   with their own switch. Only while mixer automations are on ([`super::Connection::armed`],
//!   off when the app starts). Never back to the value whose change on the desk set it off, and
//!   not to a value changed on the desk in the last few seconds: the engineer wins.
//! - **A person's own press** may toggle a mute, but only one whose state has been read, and it
//!   is sent as the explicit on or off; never a mute group's or DCA's (the desk can't toggle
//!   those, and their state can't be read).
//! - **Levels have a ceiling** (0 dB unless set), for everyone. A person's step up or down is sent
//!   as the level it makes, never as the desk's own step: the desk doesn't say those back, so
//!   where the fader is would no longer be known, nor whether the next step passes the ceiling.
//! - **A toggle or a step counts only from a value that is sure** ([`super::belief`]): not for a
//!   few seconds after a scene or a soft key, when the one known may be from before it, nor from
//!   one sent that the desk never answered for.
//! - **A rate limit** ([`Limiter`]) keeps a run of steps from flooding the desk.

use std::time::{Duration, Instant};

use super::belief::Sure;
use super::store::Allow;
use super::worker::Status;
use super::{Action, Fader, LevelTo, PanTo, Param, Strip};
use crate::i18n::{t, tf};

/// Who asked for a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// A person's own press for this one step: a key in the window, a Stream Deck or Companion
    /// key set to it, or `sp mixer`.
    Person,
    /// Anything that runs by itself: a rule, a macro, a slide's or a media item's steps.
    /// `because` is the value read from the desk whose change set it off, if one did.
    Automation { because: Option<Param> },
}

/// A kind of step, each with its own switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    Mutes,
    Levels,
    Pan,
    SoftKeys,
    Scenes,
}

impl Switch {
    /// Its word, for `sp mixer allow`.
    pub fn word(self) -> &'static str {
        match self {
            Switch::Mutes => "mutes",
            Switch::Levels => "levels",
            Switch::Pan => "pan",
            Switch::SoftKeys => "softkeys",
            Switch::Scenes => "scenes",
        }
    }

    fn of(action: &Action) -> Switch {
        match action {
            Action::Mute { .. } | Action::ToggleMute(_) => Switch::Mutes,
            Action::Level { .. } => Switch::Levels,
            Action::Pan { .. } => Switch::Pan,
            Action::SoftKey { .. } => Switch::SoftKeys,
            Action::Scene(_) => Switch::Scenes,
        }
    }
}

/// Why a step wasn't sent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Refused {
    /// SoftPresenter doesn't hold the desk's connection (or hasn't read it yet).
    NotConnected(Status),
    SwitchedOff(Switch),
    /// Mixer automations are off.
    NotArmed,
    /// A toggle or a step up or down from something that runs by itself.
    NotExplicit,
    SceneByItself,
    SoftKeyByItself,
    MainLr,
    /// An output, mute group or DCA from something that runs by itself, with masters off.
    Masters,
    /// A toggle or step whose value hasn't been read, or was sent and never answered for.
    NotRead,
    /// A toggle or step whose value may have been changed by a scene, or a soft key, and hasn't
    /// been read since (a level twice: the first time may be from before it).
    AfterScene,
    /// A mute group's or DCA's toggle.
    NoToggle,
    /// Changed on the desk a moment ago: the engineer wins, for this many seconds more.
    DeskWins {
        seconds: u64,
    },
    /// Higher than the ceiling, in dB.
    Ceiling {
        db: f32,
    },
    /// Back to the value whose change set it off.
    Loop,
    /// Too many steps at once.
    TooMany,
    /// This desk has no such strip, scene or key.
    NotOnDesk,
}

impl Refused {
    /// In English, for the command line.
    pub fn english(&self) -> String {
        match self {
            Refused::NotConnected(Status::Reading) => {
                "Not sent: SoftPresenter is still reading the mixer's mutes and levels; nothing is sent until it has.".to_owned()
            }
            Refused::NotConnected(status) => format!("Not sent: the mixer isn't connected ({}).", status.word()),
            Refused::SwitchedOff(switch) => format!(
                "Not sent: SoftPresenter isn't allowed to send {} to the mixer. Turn it on with sp mixer allow {} on.",
                switch.word(),
                switch.word()
            ),
            Refused::NotArmed => "Not sent: mixer automations are off (sp mixer automation on).".to_owned(),
            Refused::NotExplicit => {
                "Not sent: a rule or macro only sends a mute on or off, or an exact level, never a toggle or a step up or down.".to_owned()
            }
            Refused::SceneByItself => "Not sent: a scene is only ever recalled by a person's own press, never by a rule or macro.".to_owned(),
            Refused::SoftKeyByItself => "Not sent: a soft key is only ever pressed by a person, never by a rule or macro.".to_owned(),
            Refused::MainLr => "Not sent: a rule or macro never changes Main LR.".to_owned(),
            Refused::Masters => {
                "Not sent: a rule or macro changes outputs, mute groups and DCAs only with sp mixer allow masters on.".to_owned()
            }
            Refused::NotRead => "Not sent: SoftPresenter hasn't read that value from the mixer, so it can't change it by a step.".to_owned(),
            Refused::AfterScene => "Not sent: SoftPresenter is still reading the mixer's mutes and levels, after connecting to it, a scene or a soft key. Try again in a few seconds, or say mute, unmute or an exact level.".to_owned(),
            Refused::NoToggle => "Not sent: a mute group or DCA can't be toggled; mute or unmute it.".to_owned(),
            Refused::DeskWins { seconds } => {
                format!("Not sent: it was changed on the mixer a moment ago, and the desk wins for {seconds} s more.")
            }
            Refused::Ceiling { db } => format!("Not sent: that's higher than the ceiling set for levels, {db} dB."),
            Refused::Loop => "Not sent: it would change back the value whose change set it off.".to_owned(),
            Refused::TooMany => "Not sent: too many mixer steps at once.".to_owned(),
            Refused::NotOnDesk => "Not sent: this mixer has no such channel, scene or key.".to_owned(),
        }
    }

    /// In the window's language, for its notices.
    pub fn said(&self) -> String {
        match self {
            Refused::NotConnected(Status::Reading) | Refused::AfterScene => {
                t("integrations.mixer.refused.reading", "Not sent: the mixer's mutes and levels are still being read.")
                    .to_owned()
            }
            Refused::NotConnected(_) => {
                t("integrations.mixer.refused.not_connected", "Not sent: the mixer isn't connected.").to_owned()
            }
            Refused::SwitchedOff(_) => t(
                "integrations.mixer.refused.switched_off",
                "Not sent: this kind of mixer step is turned off in Settings › Integrations › Allen & Heath CQ.",
            )
            .to_owned(),
            Refused::NotArmed => {
                t("integrations.mixer.refused.not_armed", "Not sent: mixer automations are off.").to_owned()
            }
            Refused::NotExplicit
            | Refused::SceneByItself
            | Refused::SoftKeyByItself
            | Refused::MainLr
            | Refused::Masters => t(
                "integrations.mixer.refused.automation",
                "Not sent: a rule or macro can't send that to the mixer; only a person's own press can.",
            )
            .to_owned(),
            Refused::NotRead | Refused::NoToggle => t(
                "integrations.mixer.refused.not_read",
                "Not sent: SoftPresenter doesn't know that mixer value, so it can't toggle or step it.",
            )
            .to_owned(),
            Refused::DeskWins { seconds } => tf(
                "integrations.mixer.refused.desk_wins",
                "Not sent: it was just changed on the mixer, which wins for {seconds} s more.",
                &[("seconds", &seconds.to_string())],
            ),
            Refused::Ceiling { db } => tf(
                "integrations.mixer.refused.ceiling",
                "Not sent: that level is higher than the ceiling, {db} dB.",
                &[("db", &db.to_string())],
            ),
            Refused::Loop => {
                t("integrations.mixer.refused.loop", "Not sent: it would undo the mixer change that set it off.")
                    .to_owned()
            }
            Refused::TooMany => {
                t("integrations.mixer.refused.too_many", "Not sent: too many mixer steps at once.").to_owned()
            }
            Refused::NotOnDesk => {
                t("integrations.mixer.refused.not_on_desk", "Not sent: the mixer has no such channel, scene or key.")
                    .to_owned()
            }
        }
    }
}

/// What a step is checked against.
pub struct Rules<'a> {
    pub allow: Allow,
    /// The highest level sent, in dB.
    pub ceiling_db: f32,
    /// How long a value changed on the desk is left alone by rules (zero: rules win).
    pub desk_wins: Duration,
    /// Mixer automations are on.
    pub armed: bool,
    /// What the desk surely has.
    pub state: Sure<'a>,
}

/// Checks a step: the step to send (a person's toggle becomes the explicit on or off), or why
/// it isn't sent. `changed_ago` says how long ago a value was last changed on the desk itself.
pub fn check(
    action: Action,
    origin: Origin,
    rules: &Rules,
    changed_ago: impl Fn(Param) -> Option<Duration>,
) -> Result<Action, Refused> {
    let switch = Switch::of(&action);
    if !rules.allow.allows(switch) {
        return Err(Refused::SwitchedOff(switch));
    }
    if let Origin::Automation { because } = origin {
        match action {
            Action::Scene(_) => return Err(Refused::SceneByItself),
            Action::SoftKey { .. } => return Err(Refused::SoftKeyByItself),
            Action::ToggleMute(_)
            | Action::Level { to: LevelTo::Up | LevelTo::Down, .. }
            | Action::Pan { to: PanTo::Left | PanTo::Right, .. } => return Err(Refused::NotExplicit),
            _ => {}
        }
        let target = action.param();
        if matches!(target, Some(Param::Mute(Strip::Main) | Param::Level(Fader::Master(Strip::Main)))) {
            return Err(Refused::MainLr);
        }
        let master = match target {
            Some(Param::Mute(strip)) => !strip.is_channel(),
            Some(Param::Level(fader) | Param::Pan(fader)) => !matches!(fader, Fader::Send { .. }),
            None => false,
        };
        if master && !rules.allow.masters {
            return Err(Refused::Masters);
        }
        if !rules.armed {
            return Err(Refused::NotArmed);
        }
        if because.is_some() && because == target {
            return Err(Refused::Loop);
        }
        if let Some(param) = target
            && let Some(ago) = changed_ago(param)
            && ago < rules.desk_wins
        {
            return Err(Refused::DeskWins { seconds: (rules.desk_wins - ago).as_secs().max(1) });
        }
    }
    match action {
        Action::ToggleMute(strip) => {
            if matches!(strip, Strip::MuteGroup(_) | Strip::Dca(_)) {
                return Err(Refused::NoToggle);
            }
            let on = rules.state.muted(strip)?;
            Ok(Action::Mute { strip, on: !on })
        }
        Action::Level { to: LevelTo::Db(db), .. } if db.is_nan() || db > rules.ceiling_db => {
            Err(Refused::Ceiling { db: rules.ceiling_db })
        }
        Action::Level { fader, to: LevelTo::Up } => {
            let now = rules.state.level(fader)?.ok_or(Refused::NotRead)?;
            // From all the way down, to the lowest level there is.
            let db = tenths(now.max(LOWEST_DB - 1.0) + 1.0);
            match db > rules.ceiling_db {
                true => Err(Refused::Ceiling { db: rules.ceiling_db }),
                false => Ok(Action::Level { fader, to: LevelTo::Db(db) }),
            }
        }
        Action::Level { fader, to: LevelTo::Down } => match rules.state.level(fader)? {
            // Lower than it is, so the ceiling is not asked about.
            Some(now) if now - 1.0 >= LOWEST_DB => Ok(Action::Level { fader, to: LevelTo::Db(tenths(now - 1.0)) }),
            Some(_) => Ok(Action::Level { fader, to: LevelTo::Off }),
            // A send never read is still turned down, by the desk's own step.
            None => Ok(action),
        },
        _ => Ok(action),
    }
}

/// The lowest level a desk is set to but all the way down.
const LOWEST_DB: f32 = -89.0;

/// A level in tenths of a dB, as they are read.
fn tenths(db: f32) -> f32 {
    (db * 10.0).round() / 10.0
}

/// At most `per_second` steps a second, in bursts of at most `most`.
#[derive(Clone, Debug)]
pub struct Limiter {
    per_second: f32,
    most: f32,
    room: f32,
    at: Option<Instant>,
}

impl Limiter {
    /// Ten steps a second, sixteen at once: a camera cut is a few mutes, and one press may mute
    /// every input of the largest desk.
    pub fn new() -> Limiter {
        Limiter::with(10.0, 16.0)
    }

    pub fn with(per_second: f32, most: f32) -> Limiter {
        Limiter { per_second, most, room: most, at: None }
    }

    /// Whether a step may go now; one that may is counted.
    pub fn take(&mut self, now: Instant) -> bool {
        self.take_all(now, 1)
    }

    /// Whether `steps` steps may all go now; if they may, all are counted, and if not, none is.
    pub fn take_all(&mut self, now: Instant, steps: usize) -> bool {
        if let Some(at) = self.at {
            let since = now.saturating_duration_since(at).as_secs_f32();
            self.room = (self.room + since * self.per_second).min(self.most);
        }
        self.at = Some(now);
        let steps = steps as f32;
        if self.room >= steps {
            self.room -= steps;
            true
        } else {
            false
        }
    }

    /// As [`Limiter::take_all`], for steps that belong together however many there are: more than
    /// a burst may go once there is a whole burst's room, and what follows waits longer for it.
    pub fn take_row(&mut self, now: Instant, steps: usize) -> bool {
        let over = steps.saturating_sub(self.most as usize);
        let taken = self.take_all(now, steps - over);
        if taken {
            self.room -= over as f32;
        }
        taken
    }
}

impl Default for Limiter {
    fn default() -> Limiter {
        Limiter::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mixer::belief::Beliefs;
    use crate::mixer::{Bus, Key, State};

    fn all() -> Allow {
        Allow { mutes: true, levels: true, pan: true, soft_keys: true, scenes: true, masters: false }
    }

    /// The desk as just read (kept for the rest of the test's run: the rules borrow it).
    fn rules(allow: Allow, armed: bool, state: &State) -> Rules<'static> {
        let mut desk = Beliefs::default();
        desk.read(state, Instant::now());
        let state = Box::leak(Box::new(desk)).sure();
        Rules { allow, ceiling_db: 0.0, desk_wins: Duration::from_secs(10), armed, state }
    }

    const AUTO: Origin = Origin::Automation { because: None };
    const CH1: Strip = Strip::Input(1);

    fn never(_: Param) -> Option<Duration> {
        None
    }

    #[test]
    fn nothing_is_allowed_until_switched_on() {
        let state = State::default();
        let off = rules(Allow::default(), true, &state);
        for action in [
            Action::Mute { strip: CH1, on: false },
            Action::Level { fader: Fader::of(CH1), to: LevelTo::Db(-10.0) },
            Action::Pan { fader: Fader::of(CH1), to: PanTo::At(0) },
            Action::SoftKey { key: 1, press: Key::Tap },
            Action::Scene(1),
        ] {
            assert!(matches!(check(action, Origin::Person, &off, never), Err(Refused::SwitchedOff(_))), "{action:?}");
            assert!(matches!(check(action, AUTO, &off, never), Err(Refused::SwitchedOff(_))), "{action:?}");
        }
    }

    #[test]
    fn automation_never_toggles_or_steps() {
        let mut state = State::default();
        state.mutes.insert(CH1, true);
        state.levels.insert(Fader::of(CH1), -10.0);
        let armed = rules(all(), true, &state);
        assert_eq!(check(Action::ToggleMute(CH1), AUTO, &armed, never), Err(Refused::NotExplicit));
        assert_eq!(
            check(Action::Level { fader: Fader::of(CH1), to: LevelTo::Up }, AUTO, &armed, never),
            Err(Refused::NotExplicit)
        );
        assert_eq!(
            check(Action::Level { fader: Fader::of(CH1), to: LevelTo::Down }, AUTO, &armed, never),
            Err(Refused::NotExplicit)
        );
        assert_eq!(
            check(Action::Pan { fader: Fader::of(CH1), to: PanTo::Left }, AUTO, &armed, never),
            Err(Refused::NotExplicit)
        );
        // Explicit steps go.
        let unmute = Action::Mute { strip: CH1, on: false };
        assert_eq!(check(unmute, AUTO, &armed, never), Ok(unmute));
        let level = Action::Level { fader: Fader::of(CH1), to: LevelTo::Db(-5.0) };
        assert_eq!(check(level, AUTO, &armed, never), Ok(level));
    }

    #[test]
    fn a_scene_or_soft_key_is_never_automatic() {
        let state = State::default();
        let armed = rules(all(), true, &state);
        assert_eq!(check(Action::Scene(3), AUTO, &armed, never), Err(Refused::SceneByItself));
        assert_eq!(
            check(Action::SoftKey { key: 1, press: Key::Tap }, AUTO, &armed, never),
            Err(Refused::SoftKeyByItself)
        );
        // A person's own press, with the switch on, may.
        assert_eq!(check(Action::Scene(3), Origin::Person, &armed, never), Ok(Action::Scene(3)));
    }

    #[test]
    fn automation_never_touches_main_lr_and_masters_need_their_switch() {
        let state = State::default();
        let armed = rules(all(), true, &state);
        assert_eq!(check(Action::Mute { strip: Strip::Main, on: false }, AUTO, &armed, never), Err(Refused::MainLr));
        assert_eq!(
            check(Action::Level { fader: Fader::Master(Strip::Main), to: LevelTo::Db(-5.0) }, AUTO, &armed, never),
            Err(Refused::MainLr)
        );
        for strip in [Strip::Out(1), Strip::MuteGroup(1), Strip::Dca(1)] {
            assert_eq!(
                check(Action::Mute { strip, on: false }, AUTO, &armed, never),
                Err(Refused::Masters),
                "{strip:?}"
            );
        }
        let mut allow = all();
        allow.masters = true;
        let masters = rules(allow, true, &state);
        let out = Action::Mute { strip: Strip::Out(1), on: true };
        assert_eq!(check(out, AUTO, &masters, never), Ok(out));
        assert_eq!(
            check(Action::Mute { strip: Strip::Main, on: false }, AUTO, &masters, never),
            Err(Refused::MainLr),
            "still never"
        );
        // A person may change Main LR.
        let main = Action::Mute { strip: Strip::Main, on: true };
        assert_eq!(check(main, Origin::Person, &armed, never), Ok(main));
    }

    #[test]
    fn automation_waits_for_mixer_automations_to_be_on() {
        let state = State::default();
        let unarmed = rules(all(), false, &state);
        let unmute = Action::Mute { strip: CH1, on: false };
        assert_eq!(check(unmute, AUTO, &unarmed, never), Err(Refused::NotArmed));
        assert_eq!(check(unmute, Origin::Person, &unarmed, never), Ok(unmute), "a person's press isn't automation");
    }

    #[test]
    fn a_rule_never_changes_back_what_set_it_off_and_the_desk_wins_a_while() {
        let state = State::default();
        let armed = rules(all(), true, &state);
        let unmute = Action::Mute { strip: CH1, on: false };
        let because = Origin::Automation { because: Some(Param::Mute(CH1)) };
        assert_eq!(check(unmute, because, &armed, never), Err(Refused::Loop));
        let just_now = |param: Param| (param == Param::Mute(CH1)).then(|| Duration::from_secs(3));
        assert_eq!(check(unmute, AUTO, &armed, just_now), Err(Refused::DeskWins { seconds: 7 }));
        let long_ago = |_: Param| Some(Duration::from_secs(11));
        assert_eq!(check(unmute, AUTO, &armed, long_ago), Ok(unmute));
        assert_eq!(check(unmute, Origin::Person, &armed, just_now), Ok(unmute), "a person wins too");
        // With no time set, rules win.
        let mut rules_win = rules(all(), true, &state);
        rules_win.desk_wins = Duration::ZERO;
        assert_eq!(check(unmute, AUTO, &rules_win, just_now), Ok(unmute));
    }

    #[test]
    fn a_persons_toggle_is_sent_as_the_opposite_of_what_was_read() {
        let mut state = State::default();
        let unread = rules(all(), true, &state);
        assert_eq!(check(Action::ToggleMute(CH1), Origin::Person, &unread, never), Err(Refused::NotRead));
        state.mutes.insert(CH1, true);
        let read = rules(all(), true, &state);
        assert_eq!(
            check(Action::ToggleMute(CH1), Origin::Person, &read, never),
            Ok(Action::Mute { strip: CH1, on: false })
        );
        assert_eq!(check(Action::ToggleMute(Strip::Dca(1)), Origin::Person, &read, never), Err(Refused::NoToggle));
        assert_eq!(
            check(Action::ToggleMute(Strip::MuteGroup(1)), Origin::Person, &read, never),
            Err(Refused::NoToggle)
        );
    }

    #[test]
    fn levels_stop_at_the_ceiling() {
        let mut state = State::default();
        let fader = Fader::Send { from: CH1, to: Bus::Main };
        state.levels.insert(fader, -0.5);
        let read = rules(all(), true, &state);
        let at = |db| Action::Level { fader, to: LevelTo::Db(db) };
        assert_eq!(check(at(0.0), Origin::Person, &read, never), Ok(at(0.0)));
        assert_eq!(check(at(0.5), Origin::Person, &read, never), Err(Refused::Ceiling { db: 0.0 }));
        assert_eq!(check(at(f32::NAN), Origin::Person, &read, never), Err(Refused::Ceiling { db: 0.0 }));
        assert_eq!(check(at(6.0), AUTO, &read, never), Err(Refused::Ceiling { db: 0.0 }));
        let up = Action::Level { fader, to: LevelTo::Up };
        assert_eq!(check(up, Origin::Person, &read, never), Err(Refused::Ceiling { db: 0.0 }));
        let other = Action::Level { fader: Fader::of(Strip::Input(2)), to: LevelTo::Up };
        assert_eq!(check(other, Origin::Person, &read, never), Err(Refused::NotRead));
        let down = Action::Level { fader, to: LevelTo::Down };
        assert_eq!(check(down, Origin::Person, &read, never), Ok(at(-1.5)), "sent as the level it makes");
        let step = |from: f32, to: LevelTo| {
            let state = State { levels: [(fader, from)].into(), ..State::default() };
            check(Action::Level { fader, to }, Origin::Person, &rules(all(), true, &state), never)
        };
        assert_eq!(step(-5.3, LevelTo::Up), Ok(at(-4.3)));
        assert_eq!(step(-1.0, LevelTo::Up), Ok(at(0.0)), "up to the ceiling");
        assert_eq!(step(6.0, LevelTo::Down), Ok(at(5.0)), "down from above the ceiling, as the desk had it");
        assert_eq!(step(f32::NEG_INFINITY, LevelTo::Up), Ok(at(-89.0)));
        assert_eq!(step(-89.0, LevelTo::Down), Ok(Action::Level { fader, to: LevelTo::Off }));
        assert_eq!(step(f32::NEG_INFINITY, LevelTo::Down), Ok(Action::Level { fader, to: LevelTo::Off }));
        // A send never read.
        let unread = Action::Level { fader: Fader::Send { from: CH1, to: Bus::Out(3) }, to: LevelTo::Down };
        assert_eq!(check(unread, Origin::Person, &read, never), Ok(unread));
    }

    #[test]
    fn a_row_longer_than_a_burst_goes_whole_once_there_is_a_bursts_room() {
        let mut limiter = Limiter::with(10.0, 3.0);
        let start = Instant::now();
        assert!(limiter.take(start));
        assert!(!limiter.take_row(start, 5));
        let full = start + Duration::from_millis(200);
        assert!(limiter.take_row(full, 5));
        // Two over: they are made up for before anything else goes.
        assert!(!limiter.take(full + Duration::from_millis(250)));
        assert!(limiter.take(full + Duration::from_millis(350)));
    }

    #[test]
    fn the_limiter_lets_a_burst_through_then_refills() {
        let mut limiter = Limiter::with(10.0, 3.0);
        let start = Instant::now();
        assert!(limiter.take(start));
        assert!(limiter.take(start));
        assert!(limiter.take(start));
        assert!(!limiter.take(start), "a fourth at once");
        assert!(!limiter.take(start + Duration::from_millis(50)));
        assert!(limiter.take(start + Duration::from_millis(160)));
        assert!(limiter.take(start + Duration::from_secs(5)));
        assert!(limiter.take(start + Duration::from_secs(5)));
        assert!(limiter.take(start + Duration::from_secs(5)));
        assert!(!limiter.take(start + Duration::from_secs(5)), "never more than the burst");
    }
}
