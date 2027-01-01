//! What SoftPresenter takes the desk's mutes, levels and pans to be, and whether it is sure of
//! each: one map, for what is shown and for what a step counts from.
//!
//! Every value is there with where it comes from ([`Source`]): said by the desk, sent and not yet
//! read back, or doubtful. A doubtful one is still shown, as the last that is known. Only a sure
//! one is ever counted from: the guards are handed [`Sure`], which gives nothing else, so that a
//! toggle or a step up or down can't be worked out from a memory by forgetting to ask.
//!
//! **When a value is sure after a scene** (or a soft key, which may recall one; or a connection
//! opened, as one may have been recalled just before it). A mute as soon as it is read again: a
//! toggle made from the one before the scene sends what the window shows, at worst what the desk
//! has already. A level only when it was asked for after the desk's settling
//! time, the last of `Timing::scene` (6 s): on 18 Dec the studio's desk answered a get sent at once
//! with the value from before, and one sent six seconds later with the new one. Two readings that
//! agree would not do: both may be from before the scene, and "down" from the old level throws the
//! fader up to just under it.
//!
//! **Steps are numbered**, and the worker says how far it has come ([`Beliefs::done`]). What it
//! found before it came to a step says nothing about a value that step changes, however late the
//! window reads it.
//!
//! **What was changed at the desk by hand** is known across a lost connection, so that a rule leaves
//! it alone as long as it would have: when it was changed is kept, and a value found to be neither
//! what the desk last said nor what was last sent to it was changed there meanwhile. A hand on a value
//! just being asked for looks like the answer, and is known for a hand by the answer that comes after
//! it ([`Beliefs::perhaps_a_hand`]: a rule waits a moment before it shuts such a mic). When the line goes
//! before that, nothing tells it from a scene's, and the engineer is to win.

use std::collections::BTreeMap;
use std::time::Instant;

use super::guard::Refused;
use super::worker::By;
use super::{Fader, Param, State, Strip, Value};

/// Where a value comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    /// The desk said it.
    Desk,
    /// SoftPresenter sent it, and the desk hasn't been heard on it since.
    Sent,
    /// The desk may have another by now.
    Doubtful(Doubt),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Doubt {
    /// A scene or a soft key came after it.
    Scene,
    /// The connection was lost, or a step on it was dropped or never answered for.
    Unsaid,
}

#[derive(Clone, Copy, Debug)]
struct Belief {
    /// None: never read, and nothing sent (or a mute group's or DCA's mute, which is never kept).
    value: Option<Value>,
    /// A level's 14 bits, as the desk has them.
    raw: u16,
    source: Source,
    /// The desk has said it on this connection: it is shown.
    said: bool,
    /// The last the desk itself said it was.
    from_desk: Option<Value>,
    /// The desk has said it at some time, on this connection or an earlier one.
    answered: bool,
    /// When it was last changed on the desk itself.
    changed: Option<Instant>,
    /// That may not have been a hand on it: the desk had never said the value before, so it may have
    /// been its first answer.
    perhaps: bool,
    /// When an answer last said something new of it, with nothing sent to it since. If the connection
    /// ends, that counts as a hand ([`Beliefs::lost`]).
    new_in_answer: Option<Instant>,
    /// The last step that may have changed it.
    step: u64,
}

impl Belief {
    const NONE: Belief = Belief {
        value: None,
        raw: 0,
        source: Source::Doubtful(Doubt::Unsaid),
        said: false,
        from_desk: None,
        answered: false,
        changed: None,
        perhaps: false,
        new_in_answer: None,
        step: 0,
    };

    /// Whether a value read as a connection opens was changed on the desk by hand, which rules
    /// leave alone for a while: when it is neither what the desk last said nor what was last sent
    /// to it. One it never said before was only never read. (Of an answer on a connection that then
    /// ends, whether it may have been.)
    fn by_hand(&self, value: Value) -> bool {
        self.from_desk.is_some_and(|said| said != value) && self.value != Some(value)
    }

    fn doubt(&mut self, doubt: Doubt) {
        if self.source != Source::Doubtful(Doubt::Scene) {
            self.source = Source::Doubtful(doubt);
        }
    }
}

/// Every value, by what it is.
#[derive(Clone, Debug, Default)]
pub struct Beliefs {
    held: BTreeMap<Param, Belief>,
    /// The number of the last step handed to the worker, and of the last it is done with.
    steps: u64,
    done: u64,
}

impl Beliefs {
    /// A connection was read: what the desk said on it, and nothing from before but when each was
    /// last changed there by hand (now, for one changed while the connection was away).
    pub(super) fn read(&mut self, state: &State, now: Instant) {
        let mutes = state.mutes.iter().map(|(strip, on)| (Param::Mute(*strip), Value::Mute(*on), u16::from(*on)));
        let levels = state.levels.iter().map(|(fader, db)| {
            (Param::Level(*fader), Value::Level(*db), state.level_raws.get(fader).copied().unwrap_or_default())
        });
        let pans = state.pans.iter().map(|(fader, at)| (Param::Pan(*fader), Value::Pan(*at), 0));
        let mut before = std::mem::take(&mut self.held);
        for (param, value, raw) in mutes.chain(levels).chain(pans) {
            let was = before.remove(&param).unwrap_or(Belief::NONE);
            let by_hand = was.by_hand(value);
            let belief = Belief {
                value: Some(value),
                raw,
                source: Source::Desk,
                said: true,
                from_desk: Some(value),
                answered: true,
                changed: if by_hand { Some(now) } else { was.changed },
                perhaps: was.perhaps && !by_hand,
                new_in_answer: None,
                step: 0,
            };
            self.held.insert(param, belief);
        }
        // Not answered for this time: not known, but a hand on it a moment ago still counts, and that
        // the desk has answered for it before.
        self.held.extend(before.into_iter().map(|(param, was)| {
            let Belief { answered, changed, perhaps, .. } = was;
            (param, Belief { answered, changed, perhaps, ..Belief::NONE })
        }));
    }

    /// The number of the next step handed to the worker.
    pub(super) fn next_step(&mut self) -> u64 {
        self.steps += 1;
        self.steps
    }

    /// The worker is done with every step up to this one: written, or dropped.
    pub(super) fn done(&mut self, step: u64) {
        self.done = self.done.max(step);
    }

    /// `step` was handed over, which sets a value.
    pub(super) fn sent(&mut self, param: Param, raw: u16, value: Value, step: u64) {
        if !kept(param) {
            return;
        }
        let belief = self.held.entry(param).or_insert(Belief::NONE);
        (belief.value, belief.raw, belief.step) = (Some(value), raw, step);
        belief.new_in_answer = None;
        // After a scene it may be the scene that has the last word.
        if belief.source != Source::Doubtful(Doubt::Scene) {
            belief.source = Source::Sent;
        }
    }

    /// The worker heard a value. Whether it says anything of the last step on it: not when it was
    /// heard before that step was sent.
    pub(super) fn heard(&mut self, param: Param, raw: u16, value: Value, by: By, now: Instant) -> bool {
        let belief = self.held.entry(param).or_insert(Belief::NONE);
        let since = self.done >= belief.step;
        // Neither what the desk last said nor what was last sent. A value it never said is new too.
        let new = belief.from_desk != Some(value) && belief.value != Some(value);
        let by_hand = match by {
            By::Desk => true,
            // Nothing tells a hand from a late answer or a scene, and the engineer is to win.
            By::LateOrDesk => new,
            // What is new in an answer is a scene's. A hand taken for the answer to a get still open
            // is said again by the answer itself, unasked, so it is the desk's then; or the line goes
            // before that ([`Beliefs::lost`]).
            By::Answer | By::Us => false,
        };
        if by_hand {
            belief.changed = Some(now);
            belief.perhaps = by == By::LateOrDesk && !belief.answered;
            belief.new_in_answer = None;
        } else if !since {
            return false;
        }
        if !kept(param) {
            return since;
        }
        if by == By::Answer && belief.by_hand(value) {
            belief.new_in_answer = Some(now);
        }
        // A level first heard on a connection may be from before a scene too: every connection counts
        // as one, and the worker says when the level is settled, whenever that is.
        let level = matches!(param, Param::Level(_));
        let scene = belief.source == Source::Doubtful(Doubt::Scene) || (level && !belief.said);
        (belief.value, belief.raw, belief.said) = (Some(value), raw, true);
        if by != By::Us {
            belief.answered = true;
            belief.from_desk = Some(value);
        }
        belief.source = match by {
            _ if scene && (level || !since) => Source::Doubtful(Doubt::Scene),
            By::Us => Source::Sent,
            By::Answer | By::Desk | By::LateOrDesk => Source::Desk,
        };
        since
    }

    /// What was heard last of a level was asked for once a scene had settled.
    pub(super) fn settled(&mut self, param: Param) {
        if let Some(belief) = self.held.get_mut(&param)
            && self.done >= belief.step
        {
            belief.source = Source::Desk;
        }
    }

    /// A scene, or a soft key, by `step` (0: heard of from the worker): none of them is sure.
    pub(super) fn scene(&mut self, step: u64) {
        self.doubt_all(Doubt::Scene);
        for belief in self.held.values_mut() {
            belief.step = belief.step.max(step);
        }
    }

    /// The connection ended: none of them is sure. What an answer said that was new may have been a
    /// hand, whose own answer can't come any more: it counts as one, from when it was heard.
    pub(super) fn lost(&mut self) {
        self.doubt_all(Doubt::Unsaid);
        for belief in self.held.values_mut() {
            if let Some(at) = belief.new_in_answer.take() {
                (belief.changed, belief.perhaps) = (belief.changed.max(Some(at)), false);
            }
        }
    }

    fn doubt_all(&mut self, doubt: Doubt) {
        self.held.values_mut().for_each(|belief| belief.doubt(doubt));
    }

    /// Steps were dropped, and it isn't said which: none of those sent is sure until it is read.
    pub(super) fn dropped(&mut self) {
        for belief in self.held.values_mut().filter(|belief| belief.source == Source::Sent) {
            belief.doubt(Doubt::Unsaid);
        }
    }

    /// The desk never answered for a value sent. One it has never said is as unknown as before.
    pub(super) fn unanswered(&mut self, param: Param) {
        if let Some(belief) = self.held.get_mut(&param)
            && self.done >= belief.step
        {
            belief.doubt(Doubt::Unsaid);
            belief.value = belief.value.filter(|_| belief.said);
        }
    }

    /// When a value was last changed on the desk itself.
    pub(super) fn changed(&self, param: Param) -> Option<Instant> {
        self.held.get(&param)?.changed
    }

    /// Whether that may have been the desk's first answer for it, and no hand.
    pub(super) fn perhaps_no_hand(&self, param: Param) -> bool {
        self.held.get(&param).is_some_and(|belief| belief.perhaps)
    }

    /// When an answer last said something new of a value, nothing having told since whose it is: a
    /// scene's, or a hand's just as the value was asked for, which the answer itself then tells.
    pub(super) fn perhaps_a_hand(&self, param: Param) -> Option<Instant> {
        self.held.get(&param)?.new_in_answer
    }

    /// Whether every value shown is sure (for the tests).
    #[cfg(test)]
    pub(super) fn all_sure(&self) -> bool {
        self.held.values().filter(|belief| belief.said).all(|belief| !matches!(belief.source, Source::Doubtful(_)))
    }

    /// The values a step may count from.
    pub(super) fn sure(&self) -> Sure<'_> {
        Sure(self)
    }

    /// What is shown for a value: the last known, if the desk has ever said it.
    fn shown(&self, param: Param) -> Option<&Belief> {
        self.held.get(&param).filter(|belief| belief.said)
    }

    /// A mute as it is shown, sure or not.
    pub fn muted(&self, strip: Strip) -> Option<bool> {
        match self.shown(Param::Mute(strip))?.value? {
            Value::Mute(on) => Some(on),
            _ => None,
        }
    }

    /// A level as it is shown, sure or not.
    pub fn level(&self, fader: Fader) -> Option<f32> {
        match self.shown(Param::Level(fader))?.value? {
            Value::Level(db) => Some(db),
            _ => None,
        }
    }

    /// The 14 bits of the level shown.
    pub fn level_raw(&self, fader: Fader) -> Option<u16> {
        self.shown(Param::Level(fader)).map(|belief| belief.raw)
    }

    /// Every mute shown, in the strips' order.
    pub fn mutes(&self) -> impl Iterator<Item = (Strip, bool)> + '_ {
        self.held.keys().filter_map(|param| match param {
            Param::Mute(strip) => self.muted(*strip).map(|on| (*strip, on)),
            _ => None,
        })
    }
}

/// A mute group's or DCA's mute is told as it changes and never kept: a CQ answers "off" for
/// them whatever they are.
fn kept(param: Param) -> bool {
    !matches!(param, Param::Mute(Strip::MuteGroup(_) | Strip::Dca(_)))
}

/// What the desk surely has: the only values the guards are given.
#[derive(Clone, Copy)]
pub struct Sure<'a>(&'a Beliefs);

impl Sure<'_> {
    pub fn muted(self, strip: Strip) -> Result<bool, Refused> {
        match self.value(Param::Mute(strip))? {
            Value::Mute(on) => Ok(on),
            _ => Err(Refused::NotRead),
        }
    }

    /// `None` for a level never read and never sent.
    pub fn level(self, fader: Fader) -> Result<Option<f32>, Refused> {
        let param = Param::Level(fader);
        if self.0.held.get(&param).is_none_or(|belief| belief.value.is_none()) {
            return Ok(None);
        }
        match self.value(param)? {
            Value::Level(db) => Ok(Some(db)),
            _ => Err(Refused::NotRead),
        }
    }

    fn value(self, param: Param) -> Result<Value, Refused> {
        let belief = self.0.held.get(&param).ok_or(Refused::NotRead)?;
        match belief.source {
            Source::Doubtful(Doubt::Scene) => Err(Refused::AfterScene),
            Source::Doubtful(Doubt::Unsaid) => Err(Refused::NotRead),
            Source::Desk | Source::Sent => belief.value.ok_or(Refused::NotRead),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CH1: Strip = Strip::Input(1);

    fn fader() -> Fader {
        Fader::of(CH1)
    }

    /// Read on connecting: ch1 muted, at -5 dB.
    fn read() -> Beliefs {
        let mut desk = Beliefs::default();
        let state = State { mutes: [(CH1, true)].into(), levels: [(fader(), -5.0)].into(), ..State::default() };
        desk.read(&state, Instant::now());
        desk
    }

    fn level(desk: &mut Beliefs, db: f32, by: By) {
        desk.heard(Param::Level(fader()), 0, Value::Level(db), by, Instant::now());
    }

    fn mute(desk: &mut Beliefs, on: bool, by: By) {
        desk.heard(Param::Mute(CH1), u16::from(on), Value::Mute(on), by, Instant::now());
    }

    /// A scene handed over and sent.
    fn scene(desk: &mut Beliefs) {
        let step = desk.next_step();
        desk.scene(step);
        desk.done(step);
        desk.scene(0);
    }

    fn both(desk: &Beliefs) -> (Result<bool, Refused>, Result<Option<f32>, Refused>) {
        (desk.sure().muted(CH1), desk.sure().level(fader()))
    }

    const NEITHER: (Result<bool, Refused>, Result<Option<f32>, Refused>) =
        (Err(Refused::AfterScene), Err(Refused::AfterScene));

    /// What was heard before a step was sent is no word on it, so a mute isn't said to be refused
    /// by an answer that was on its way.
    #[test]
    fn what_was_heard_before_a_step_says_nothing_of_it() {
        let mut desk = read();
        let step = desk.next_step();
        desk.sent(Param::Mute(CH1), 0, Value::Mute(false), step);
        let heard = |desk: &mut Beliefs, on, by| {
            desk.heard(Param::Mute(CH1), u16::from(on), Value::Mute(on), by, Instant::now())
        };
        assert!(!heard(&mut desk, true, By::Answer));
        assert_eq!(desk.muted(CH1), Some(false), "the step's own, not the answer from before it");
        assert!(!heard(&mut desk, true, By::Desk));
        desk.done(step);
        assert!(heard(&mut desk, false, By::Answer));
    }

    #[test]
    fn after_a_scene_a_mute_is_sure_once_read_and_a_level_once_settled() {
        let mut desk = read();
        scene(&mut desk);
        assert_eq!(both(&desk), NEITHER);
        assert_eq!((desk.muted(CH1), desk.level(fader())), (Some(true), Some(-5.0)), "still shown");
        // The first reading may be from before the scene, and so may a second that agrees.
        for _ in 0..2 {
            mute(&mut desk, true, By::Answer);
            level(&mut desk, -5.0, By::Answer);
            assert_eq!(both(&desk), (Ok(true), Err(Refused::AfterScene)));
        }
        level(&mut desk, -30.0, By::Answer);
        assert_eq!(desk.level(fader()), Some(-30.0), "shown as it is read");
        desk.settled(Param::Level(fader()));
        assert_eq!(both(&desk), (Ok(true), Ok(Some(-30.0))));
    }

    #[test]
    fn a_value_never_answered_for_after_a_scene_stays_in_doubt() {
        let mut desk = read();
        scene(&mut desk);
        let other = Param::Level(Fader::of(Strip::Input(2)));
        desk.heard(other, 0, Value::Level(0.0), By::Answer, Instant::now());
        desk.settled(other);
        assert_eq!(both(&desk), NEITHER, "another's answer says nothing of it");
    }

    /// It didn't answer as the connection opened, and does after a scene: that answer may be from
    /// before the scene like any other's.
    #[test]
    fn a_level_first_heard_after_a_scene_is_in_doubt_until_it_is_settled() {
        let mut desk = read();
        scene(&mut desk);
        let late = Fader::of(Strip::Input(2));
        desk.heard(Param::Level(late), 0, Value::Level(-3.0), By::Answer, Instant::now());
        assert_eq!((desk.level(late), desk.sure().level(late)), (Some(-3.0), Err(Refused::AfterScene)));
        desk.settled(Param::Level(late));
        assert_eq!(desk.sure().level(late), Ok(Some(-3.0)));
    }

    /// A slow desk is no engineer: what may be a late answer counts as a hand on the desk only when
    /// it says something new of a value that was sure. What can only be a hand always counts.
    #[test]
    fn what_may_be_a_late_answer_is_a_hand_only_if_it_says_something_new() {
        let changed = |desk: &Beliefs| desk.changed(Param::Mute(CH1)).is_some();
        let mut desk = read();
        mute(&mut desk, true, By::LateOrDesk);
        assert!(!changed(&desk), "as it was");
        mute(&mut desk, false, By::LateOrDesk);
        assert!(changed(&desk) && desk.sure().muted(CH1) == Ok(false), "unmuted at the desk");

        let mut desk = read();
        scene(&mut desk);
        mute(&mut desk, false, By::LateOrDesk);
        assert!(changed(&desk), "the scene's or a hand's: nothing tells, and the engineer is to win");

        let mut desk = read();
        let step = desk.next_step();
        desk.sent(Param::Mute(CH1), 0, Value::Mute(false), step);
        mute(&mut desk, true, By::LateOrDesk);
        assert!(!changed(&desk) && desk.sure().muted(CH1) == Ok(false), "from before the step");
        desk.done(step);
        mute(&mut desk, true, By::LateOrDesk);
        assert!(!changed(&desk), "the same, come after it");

        let mut desk = read();
        mute(&mut desk, true, By::Desk);
        assert!(changed(&desk), "said unasked");
    }

    /// A mute the desk never answered for: what it says of it unasked may be the engineer's, unless
    /// it is what was just sent.
    #[test]
    fn a_hand_on_a_value_the_desk_never_said_counts() {
        let changed = |desk: &Beliefs| desk.changed(Param::Mute(CH1)).is_some();
        let perhaps = |desk: &Beliefs| desk.perhaps_no_hand(Param::Mute(CH1));
        let mut desk = Beliefs::default();
        mute(&mut desk, true, By::LateOrDesk);
        assert!(changed(&desk) && perhaps(&desk), "never heard of before: a hand, or its late answer");
        mute(&mut desk, false, By::LateOrDesk);
        assert!(!perhaps(&desk), "the desk has said it by now, so this is a hand");

        // The desk answered for it on an earlier connection, and not on this one.
        let mut desk = read();
        desk.read(&State::default(), Instant::now());
        assert_eq!(desk.muted(CH1), None);
        mute(&mut desk, false, By::LateOrDesk);
        assert!(changed(&desk) && !perhaps(&desk), "it does answer for it");

        let mut desk = Beliefs::default();
        mute(&mut desk, false, By::Desk);
        assert!(changed(&desk) && !perhaps(&desk), "no answer was awaited");

        let mut desk = Beliefs::default();
        let step = desk.next_step();
        desk.sent(Param::Mute(CH1), 0, Value::Mute(false), step);
        desk.done(step);
        mute(&mut desk, false, By::LateOrDesk);
        assert!(!changed(&desk), "what was sent");
        mute(&mut desk, true, By::LateOrDesk);
        assert!(changed(&desk), "shut at the desk since");
    }

    /// A scene's mutes are read twice, and the first reading may be from before the scene: neither
    /// is a hand. One made while a get is open is said twice, and the second time it is the desk's.
    #[test]
    fn something_new_in_an_answer_is_no_hand() {
        let changed = |desk: &Beliefs| desk.changed(Param::Mute(CH1)).is_some();
        let mut desk = read();
        scene(&mut desk);
        mute(&mut desk, true, By::Answer);
        mute(&mut desk, false, By::Answer);
        assert!(!changed(&desk) && desk.sure().muted(CH1) == Ok(false), "the scene's");
        mute(&mut desk, false, By::Desk);
        assert!(changed(&desk), "opened at the desk");
    }

    #[test]
    fn what_was_said_before_a_second_scene_settles_nothing() {
        let mut desk = read();
        scene(&mut desk);
        // The second is handed over while what the worker found after the first still waits.
        let step = desk.next_step();
        desk.scene(step);
        mute(&mut desk, false, By::Answer);
        level(&mut desk, -30.0, By::Answer);
        desk.settled(Param::Level(fader()));
        assert_eq!(both(&desk), NEITHER);
        desk.done(step);
        desk.scene(0);
        mute(&mut desk, true, By::Answer);
        level(&mut desk, -12.0, By::Answer);
        desk.settled(Param::Level(fader()));
        assert_eq!(both(&desk), (Ok(true), Ok(Some(-12.0))));
    }

    /// Steps pressed quickly count from the last one sent, not from an answer to an earlier one
    /// that the window reads later.
    #[test]
    fn an_answer_from_before_a_step_says_nothing_of_what_it_set() {
        let mut desk = read();
        let steps: Vec<u64> = (0..2).map(|_| desk.next_step()).collect();
        desk.sent(Param::Level(fader()), 0, Value::Level(-4.0), steps[0]);
        desk.sent(Param::Level(fader()), 0, Value::Level(-3.0), steps[1]);
        level(&mut desk, -5.0, By::Answer);
        desk.done(steps[0]);
        level(&mut desk, -4.0, By::Us);
        assert_eq!(desk.sure().level(fader()), Ok(Some(-3.0)));
        desk.done(steps[1]);
        level(&mut desk, -3.0, By::Us);
        level(&mut desk, -5.0, By::Answer);
        assert_eq!(desk.sure().level(fader()), Ok(Some(-5.0)), "the desk didn't take it");
        // The engineer's own move counts at once.
        let step = desk.next_step();
        desk.sent(Param::Level(fader()), 0, Value::Level(-4.0), step);
        level(&mut desk, -20.0, By::Desk);
        assert_eq!(desk.sure().level(fader()), Ok(Some(-20.0)));
        assert!(desk.changed(Param::Level(fader())).is_some());
    }

    #[test]
    fn a_step_dropped_or_never_answered_for_is_not_counted_from() {
        for dropped in [true, false] {
            let mut desk = read();
            let step = desk.next_step();
            desk.sent(Param::Level(fader()), 0, Value::Level(-20.0), step);
            desk.sent(Param::Mute(CH1), 0, Value::Mute(false), step);
            assert_eq!(both(&desk), (Ok(false), Ok(Some(-20.0))));
            desk.done(step);
            match dropped {
                true => desk.dropped(),
                false => {
                    desk.unanswered(Param::Level(fader()));
                    desk.unanswered(Param::Mute(CH1));
                }
            }
            assert_eq!(both(&desk), (Err(Refused::NotRead), Err(Refused::NotRead)));
            level(&mut desk, -5.0, By::Answer);
            mute(&mut desk, true, By::Answer);
            assert_eq!(both(&desk), (Ok(true), Ok(Some(-5.0))));
        }
        // One the desk has never said is not shown, and not known after.
        let mut desk = Beliefs::default();
        let step = desk.next_step();
        desk.sent(Param::Level(fader()), 0, Value::Level(-20.0), step);
        assert_eq!((desk.level(fader()), desk.sure().level(fader())), (None, Ok(Some(-20.0))));
        desk.done(step);
        desk.unanswered(Param::Level(fader()));
        assert_eq!(desk.sure().level(fader()), Ok(None));
    }

    #[test]
    fn a_lost_connection_leaves_nothing_sure_until_it_is_read_again() {
        let mut desk = read();
        desk.lost();
        assert_eq!(both(&desk), (Err(Refused::NotRead), Err(Refused::NotRead)));
        desk.read(&State { levels: [(fader(), -8.0)].into(), ..State::default() }, Instant::now());
        assert_eq!(both(&desk), (Err(Refused::NotRead), Ok(Some(-8.0))));
        assert_eq!(desk.muted(CH1), None, "nothing is kept from the last connection");
    }

    /// The hand on the desk is remembered across a lost connection: when it was, and, for a value
    /// changed while the connection was away, now. A step of our own that did or didn't land before
    /// the connection went is no hand.
    #[test]
    fn a_hand_on_the_desk_is_known_across_a_lost_connection() {
        let muted = |on| State { mutes: [(CH1, on)].into(), ..State::default() };
        let changed = |desk: &Beliefs| desk.changed(Param::Mute(CH1));
        let (then, later) = (Instant::now(), Instant::now() + std::time::Duration::from_secs(3));
        let mut desk = read();
        desk.heard(Param::Mute(CH1), 0, Value::Mute(false), By::Desk, then);
        desk.lost();
        desk.read(&muted(false), later);
        assert_eq!(changed(&desk), Some(then), "changed before, and the same since");
        desk.lost();
        desk.read(&State::default(), later);
        assert_eq!((changed(&desk), desk.muted(CH1)), (Some(then), None), "not answered for");

        for (found, by_hand) in [(true, None), (false, Some(later))] {
            let mut desk = read();
            desk.lost();
            desk.read(&muted(found), later);
            assert_eq!(changed(&desk), by_hand, "muted before, {found} after");
        }
        for landed in [true, false] {
            let mut desk = read();
            let step = desk.next_step();
            desk.sent(Param::Mute(CH1), 0, Value::Mute(false), step);
            desk.done(step);
            desk.lost();
            desk.read(&muted(!landed), later);
            assert_eq!(changed(&desk), None, "our own step, landed {landed}");
        }
    }

    /// Something new said as an answer, and the line lost: it may have been a hand on the desk just as
    /// the value was asked for, whose answer never came. The engineer is to win. Not once SoftPresenter
    /// has set the value since, and not the first the desk ever says of it.
    #[test]
    fn something_new_in_an_answer_before_the_line_went_may_be_a_hand() {
        let changed = |desk: &Beliefs| desk.changed(Param::Mute(CH1));
        let state = |on| State { mutes: [(CH1, on)].into(), ..State::default() };
        let (then, later) = (Instant::now(), Instant::now() + std::time::Duration::from_secs(3));
        let answer = |desk: &mut Beliefs, on| {
            desk.heard(Param::Mute(CH1), u16::from(on), Value::Mute(on), By::Answer, then);
        };
        for back in [state(false), State::default()] {
            let mut desk = read();
            answer(&mut desk, false);
            assert_eq!(changed(&desk), None, "while the line holds, a hand would be said again");
            desk.lost();
            desk.read(&back, later);
            assert_eq!((changed(&desk), desk.perhaps_no_hand(Param::Mute(CH1))), (Some(then), false));
        }

        let mut desk = read();
        answer(&mut desk, true);
        desk.lost();
        assert_eq!(changed(&desk), None, "nothing new");

        let mut desk = read();
        answer(&mut desk, false);
        let step = desk.next_step();
        desk.sent(Param::Mute(CH1), 1, Value::Mute(true), step);
        desk.done(step);
        desk.lost();
        assert_eq!(changed(&desk), None, "set from here since");

        let mut desk = Beliefs::default();
        answer(&mut desk, false);
        desk.lost();
        assert_eq!(changed(&desk), None, "only never read before");
    }
}
