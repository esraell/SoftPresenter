//! Builds: an object that comes onto its slide, or leaves it, with a movement of its own,
//! when the slide goes on screen or when the operator clicks Next.
//!
//! A slide has one order of clicks. An object that came from a presentation keeps its own
//! [`Moment`]s: at which click it, its ground or some of its paragraphs come or leave. One made here
//! has a [`Build`] in and out, which are worked out as moments too: first all that come, in the order
//! the objects lie, then all that leave. Everything else asks [`Slide::click_steps`] and
//! [`Slide::built`].

use std::borrow::Cow;

use serde::{Deserialize, Serialize};

use crate::{Direction, Object, Presentation, Slide, SlideRect, Theme, ThemeTemplate};

/// How an object comes on or goes off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuildEffect {
    /// Fades in, or out.
    Dissolve,
    /// Slides in from a side of the screen, or out to it.
    Fly,
    /// Grows from small as it fades in, or shrinks as it fades out.
    Zoom,
}

impl BuildEffect {
    pub const ALL: [BuildEffect; 3] = [BuildEffect::Dissolve, BuildEffect::Fly, BuildEffect::Zoom];

    /// The effect's name, coming in or going out.
    pub fn name(self, coming_in: bool) -> &'static str {
        match (self, coming_in) {
            (BuildEffect::Dissolve, _) => "Dissolve",
            (BuildEffect::Fly, true) => "Fly In",
            (BuildEffect::Fly, false) => "Fly Out",
            (BuildEffect::Zoom, _) => "Zoom",
        }
    }
}

/// One build of an object: how, from or to which side, how long, and when.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Build {
    pub effect: BuildEffect,
    /// For Fly: the side it comes from, or goes to.
    #[serde(default)]
    pub direction: Direction,
    pub seconds: f32,
    /// Seconds to wait before it starts.
    #[serde(default)]
    pub delay: f32,
    /// A build in waits for a click on Next instead of starting with the slide. A build out
    /// always waits for a click.
    #[serde(default)]
    pub on_click: bool,
    /// For a build in of text: one paragraph at a time (one each click, or one after another
    /// with the slide) instead of all at once.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_paragraph: bool,
}

impl Build {
    pub fn of(effect: BuildEffect) -> Build {
        Build { effect, direction: Direction::FromLeft, seconds: 0.6, delay: 0.0, on_click: false, by_paragraph: false }
    }
}

/// What of an object a moment is about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MomentPart {
    /// All of it.
    #[default]
    Whole,
    /// A text object's own fill, line and shadow, without its words.
    Ground,
    /// Some of a text object's paragraphs, the first and the last, counted from 0 as its text has them
    /// (a line that goes on with the one above it isn't one of its own).
    Paragraphs(u16, u16),
    /// None of it: the presentation did something at this click that isn't shown here. It stays a click,
    /// so that whoever counts theirs is never one off.
    Nothing,
    /// All of it moves, in a straight line, and stays where it goes to. Both ends are so far to the right
    /// and down from its own place, in slide units. It neither comes nor leaves by it. (An older version
    /// doesn't know this one. A [`MomentPart::Nothing`] at the same click keeps its count right there.)
    Moves { from: (f32, f32), to: (f32, f32) },
}

/// Something an object does at a click: it comes, or leaves, or a part of it does. What no moment
/// names is there from the start, and so is what leaves before it ever comes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Moment {
    /// At which click, from 1; 0 is with the slide. The numbers only give the order: one that nothing
    /// on the slide has is no click.
    #[serde(default)]
    pub click: u16,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub leaves: bool,
    #[serde(default)]
    pub part: MomentPart,
    pub effect: BuildEffect,
    /// For Fly: the side it comes from, or goes to.
    #[serde(default)]
    pub direction: Direction,
    /// How long it takes; 0 is at once.
    #[serde(default)]
    pub seconds: f32,
    /// Seconds from the click until it starts.
    #[serde(default)]
    pub after: f32,
}

/// Reads an object's moments from a file. One that only a newer version knows is left out, so what it
/// brings is there from the start, and the rest of the song opens.
pub(crate) fn lenient<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Vec<Moment>, D::Error> {
    let raw = serde_json::Value::deserialize(from)?;
    let sound = |moment: &Moment| {
        let (from, to) = moment.moves().unwrap_or_default();
        [moment.seconds, moment.after, from.0, from.1, to.0, to.1].iter().all(|number| number.is_finite())
    };
    let read = |raw: &serde_json::Value| Moment::deserialize(raw).ok().filter(sound);
    Ok(raw.as_array().map(|all| all.iter().filter_map(read).collect()).unwrap_or_default())
}

impl MomentPart {
    /// What of the object both of them are.
    fn shared_with(self, other: MomentPart) -> Option<MomentPart> {
        match (self, other) {
            (MomentPart::Paragraphs(first, last), MomentPart::Paragraphs(from, to)) => {
                let (first, last) = (first.max(from), last.min(to));
                (first <= last).then_some(MomentPart::Paragraphs(first, last))
            }
            _ => (self == other).then_some(self),
        }
    }
}

/// The most moments of one object that are followed, far more than any has.
const MOST_MOMENTS: usize = 500;

impl Moment {
    /// Whether its object, or some of it, comes or leaves by it.
    pub fn shows_or_hides(&self) -> bool {
        !matches!(self.part, MomentPart::Nothing | MomentPart::Moves { .. })
    }

    /// Whether its object moves by it, and how far from its own place it is then.
    pub fn moves_to(&self) -> Option<(f32, f32)> {
        self.moves().map(|(_, to)| to)
    }

    /// Where a move starts and where it ends.
    fn moves(&self) -> Option<((f32, f32), (f32, f32))> {
        if let MomentPart::Moves { from, to } = self.part { Some((from, to)) } else { None }
    }

    fn of(build: Build, click: u16, leaves: bool) -> Moment {
        let Build { effect, direction, seconds, delay, .. } = build;
        Moment { click, leaves, part: MomentPart::Whole, effect, direction, seconds, after: delay }
    }

    /// How far along it is, from 0 to 1, this long after its click; eased to start and end gently.
    fn progress(&self, elapsed: f32) -> f32 {
        if elapsed < self.after {
            return 0.0;
        }
        let t = if self.seconds <= 0.0 { 1.0 } else { ((elapsed - self.after) / self.seconds).clamp(0.0, 1.0) };
        t * t * (3.0 - 2.0 * t)
    }

    /// True while it is still waiting or moving, this long after its click.
    fn under_way(&self, elapsed: f32) -> bool {
        elapsed < self.after + self.seconds.max(0.0)
    }
}

/// A paragraph on its way in or out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MovingParagraph {
    /// Which, counted from 0.
    pub paragraph: usize,
    pub effect: BuildEffect,
    pub direction: Direction,
    /// How much of it is there, between 0 and 1.
    pub amount: f32,
}

/// Where something whose place is `rect` is when so much of it is there, from 0 to 1, and how much of its
/// colours shows. `edge` is what it is seen within: the slide, or less for what is cut. It flies in from
/// there, so that it is seen as soon as it sets off.
pub fn on_its_way(
    effect: BuildEffect,
    direction: Direction,
    amount: f32,
    rect: SlideRect,
    edge: SlideRect,
) -> (SlideRect, f32) {
    match effect {
        BuildEffect::Fly => {
            let away = 1.0 - amount;
            let moved = match direction {
                Direction::FromLeft => SlideRect { x: rect.x - (rect.x + rect.w - edge.x) * away, ..rect },
                Direction::FromRight => SlideRect { x: rect.x + (edge.x + edge.w - rect.x) * away, ..rect },
                Direction::FromTop => SlideRect { y: rect.y - (rect.y + rect.h - edge.y) * away, ..rect },
                Direction::FromBottom => SlideRect { y: rect.y + (edge.y + edge.h - rect.y) * away, ..rect },
            };
            (moved, 1.0)
        }
        BuildEffect::Zoom => {
            let scale = 0.3 + 0.7 * amount;
            let (w, h) = (rect.w * scale, rect.h * scale);
            (SlideRect { x: rect.x + (rect.w - w) / 2.0, y: rect.y + (rect.h - h) / 2.0, w, h }, amount)
        }
        _ => (rect, amount),
    }
}

/// How much of a part of an object shows, from 0 (none) to 1 (all), and the moment doing it.
#[derive(Clone, Copy)]
struct Showing {
    amount: f32,
    by: Option<Moment>,
}

impl Showing {
    /// As it is before the first of its moments: away if that brings it.
    fn before(first: Option<&Moment>) -> Showing {
        Showing { amount: if first.is_some_and(|first| !first.leaves) { 0.0 } else { 1.0 }, by: None }
    }

    /// Takes it on through a moment of it, `elapsed` after its click (`None` before that).
    fn pass(&mut self, moment: &Moment, elapsed: Option<f32>) {
        let Some(elapsed) = elapsed.filter(|elapsed| *elapsed >= moment.after) else { return };
        let progress = moment.progress(elapsed);
        self.amount = if moment.leaves { self.amount.min(1.0 - progress) } else { self.amount.max(progress) };
        self.by = Some(*moment);
    }
}

/// Where the slide is in its builds: which click it is on, and how long ago the slide was
/// fully on screen and the last click came. `since_on` is `None` while the slide is still
/// transitioning on, so builds that start with the slide wait for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BuildClock {
    pub step: usize,
    pub since_on: Option<f32>,
    pub since_step: f32,
}

impl BuildClock {
    /// Every build done up to this click, with nothing moving.
    pub fn settled(step: usize) -> BuildClock {
        BuildClock { step, since_on: Some(f32::MAX), since_step: f32::MAX }
    }
}

impl Object {
    /// Whether anything says that it comes, or leaves.
    fn has_builds(&self) -> bool {
        self.build_in.is_some() || self.build_out.is_some() || !self.moments.is_empty()
    }

    /// Whether it comes and leaves by its builds, having no moments that say when.
    fn goes_by_its_builds(&self) -> bool {
        !self.moments.iter().any(Moment::shows_or_hides)
    }

    /// Whether it comes and leaves when the file it came in with says.
    pub fn goes_by_its_file(&self) -> bool {
        !self.goes_by_its_builds()
    }
}

/// The words of a text object paragraph by paragraph, noted before they change ([`Object::moments_follow`]).
pub(crate) struct WordsWere(Vec<String>);

impl Object {
    /// Its paragraphs, when it has moments for single ones, for these to follow a change of its words.
    pub(crate) fn words_were(&self) -> Option<WordsWere> {
        let single = self.moments.iter().any(|moment| matches!(moment.part, MomentPart::Paragraphs(..)));
        single.then(|| WordsWere(self.words_by_paragraph()))
    }

    fn words_by_paragraph(&self) -> Vec<String> {
        let own = self.paragraphs();
        let mut all: Vec<String> = Vec::new();
        for (at, line) in self.as_text().unwrap_or_default().split('\n').enumerate() {
            match all.last_mut().filter(|_| own.get(at).is_some_and(|own| own.continued)) {
                Some(above) => *above = format!("{above}\n{line}"),
                None => all.push(line.to_owned()),
            }
        }
        all
    }

    /// Its words were changed: each moment stays with the paragraph it was for, and goes with one that is
    /// gone. A paragraph put in has none: it is there from the start.
    pub(crate) fn moments_follow(&mut self, was: Option<WordsWere>) {
        let Some(WordsWere(was)) = was else { return };
        let now = self.words_by_paragraph();
        if was.len() == now.len() {
            return;
        }
        // The same above the change and under it; those between take the places there are, in order.
        let above = was.iter().zip(&now).take_while(|(was, now)| was == now).count();
        let most = was.len().min(now.len()) - above;
        let under = was.iter().rev().zip(now.iter().rev()).take(most).take_while(|(was, now)| was == now).count();
        let place = |at: usize| {
            if at >= was.len() - under {
                Some(at + now.len() - was.len())
            } else {
                (at < now.len() - under).then_some(at)
            }
        };
        self.moments.retain_mut(|moment| {
            let MomentPart::Paragraphs(first, last) = moment.part else { return true };
            if usize::from(first) >= was.len() || first > last {
                return true;
            }
            let mut stay = (usize::from(first)..=usize::from(last).min(was.len() - 1)).filter_map(place);
            let Some(from) = stay.next() else { return false };
            let to = stay.next_back().unwrap_or(from);
            let number = |at: usize| u16::try_from(at).unwrap_or(u16::MAX);
            moment.part = MomentPart::Paragraphs(number(from), number(to));
            true
        });
    }
}

impl Presentation {
    /// Whether its slides with clicks come whole (Everything at Once): `None` when it has none, or
    /// when they differ.
    pub fn all_at_once(&self) -> Option<bool> {
        let mut set = self.slides().filter(|(_, slide)| slide.has_clicks()).map(|(_, slide)| slide.all_at_once);
        let first = set.next()?;
        set.all(|other| other == first).then_some(first)
    }

    /// The presentation with all its slides that have clicks set to come whole, or as its file has them.
    pub fn with_all_at_once(&self, at_once: bool) -> Presentation {
        let mut changed = self.clone();
        for slide in changed.groups.iter_mut().flat_map(|group| &mut group.slides) {
            if slide.has_clicks() {
                slide.all_at_once = at_once;
            }
        }
        changed
    }
}

impl Slide {
    /// Each object's moments in the order they go, with the clicks numbered from 1 without a gap; and
    /// how many clicks there are.
    fn moments(&self) -> (Vec<Vec<Moment>>, usize) {
        let own = |object: &Object| {
            let mut moments: Vec<Moment> = object.moments.iter().take(MOST_MOMENTS).copied().collect();
            // (Nothing beside a move is for older versions.)
            let moves: Vec<u16> = moments.iter().filter(|one| one.moves_to().is_some()).map(|one| one.click).collect();
            moments.retain(|moment| moment.part != MomentPart::Nothing || !moves.contains(&moment.click));
            if self.all_at_once { at_once(moments) } else { moments }
        };
        let mut all: Vec<Vec<Moment>> = self.objects.iter().map(own).collect();
        let mut numbers: Vec<u16> =
            all.iter().flatten().map(|moment| moment.click).filter(|click| *click > 0).collect();
        numbers.sort_unstable();
        numbers.dedup();
        for moments in &mut all {
            for moment in moments.iter_mut().filter(|moment| moment.click > 0) {
                moment.click = numbers.partition_point(|click| *click < moment.click) as u16 + 1;
            }
            moments.sort_by(|a, b| a.click.cmp(&b.click).then(a.after.total_cmp(&b.after)));
        }
        // Then the builds of the objects that have no moments: all that come, and all that leave.
        let mut clicks = numbers.len();
        let mut click = || {
            clicks += 1;
            u16::try_from(clicks).unwrap_or(u16::MAX)
        };
        for (object, moments) in self.objects.iter().zip(&mut all).filter(|(object, _)| object.goes_by_its_builds()) {
            let Some(build) = object.build_in.filter(|_| !self.all_at_once) else { continue };
            let whole = |click: u16| Moment::of(build, click, false);
            let Some(count) = paragraphs(object).filter(|_| build.by_paragraph) else {
                moments.push(whole(if build.on_click { click() } else { 0 }));
                continue;
            };
            // Its box comes with the first paragraph, and each paragraph is there at once.
            for at in 0..count.min(usize::from(u16::MAX)) {
                let (number, after) =
                    if build.on_click { (click(), 0.0) } else { (0, build.delay + at as f32 * build.seconds.max(0.1)) };
                let at_once = Moment { seconds: 0.0, after, ..whole(number) };
                if at == 0 {
                    moments.push(at_once);
                }
                moments.push(Moment { part: MomentPart::Paragraphs(at as u16, at as u16), ..at_once });
            }
        }
        for (object, moments) in self.objects.iter().zip(&mut all).filter(|(object, _)| object.goes_by_its_builds()) {
            if let Some(build) = object.build_out {
                moments.push(Moment::of(build, click(), true));
            }
        }
        (all, clicks)
    }

    /// What each click on this slide sets going, in order: the objects' places among the objects, each
    /// with what it does. An object of which several parts come at one click is there once.
    pub fn clicks(&self) -> Vec<Vec<(usize, Moment)>> {
        let (all, clicks) = self.moments();
        let mut steps: Vec<Vec<(usize, Moment)>> = vec![Vec::new(); clicks];
        for (at, moments) in all.iter().enumerate() {
            for moment in moments.iter().filter(|moment| moment.click > 0) {
                let Some(step) = steps.get_mut(usize::from(moment.click) - 1) else { continue };
                let alike = |did: &Moment| did.leaves == moment.leaves && did.moves_to() == moment.moves_to();
                if !step.last().is_some_and(|(last, did)| *last == at && alike(did)) {
                    step.push((at, *moment));
                }
            }
        }
        steps
    }

    /// Each object's moments in the order they go, as [`Slide::clicks`] numbers them (0: with the slide),
    /// all of them: also what comes together at one click, and those that show nothing.
    pub fn moments_in_order(&self) -> Vec<Vec<Moment>> {
        self.moments().0
    }

    /// Whether anything on it moves from its place, which its picture as a whole doesn't show.
    pub fn moves(&self) -> bool {
        !self.all_at_once && self.objects.iter().flat_map(|object| &object.moments).any(|one| one.moves().is_some())
    }

    /// [`Slide::clicks`], only saying of each object whether it (or some of it) comes, or moves.
    pub fn click_steps(&self) -> Vec<Vec<(usize, bool)>> {
        let step = |step: Vec<(usize, Moment)>| step.into_iter().map(|(at, moment)| (at, !moment.leaves)).collect();
        self.clicks().into_iter().map(step).collect()
    }

    /// Whether Next has clicks to go through on it, as its file has it (Everything at Once or not).
    pub fn has_clicks(&self) -> bool {
        self.objects.iter().any(|object| {
            object.moments.iter().any(|moment| moment.click > 0)
                || object.goes_by_its_builds()
                    && (object.build_in.is_some_and(|build| build.on_click) || object.build_out.is_some())
        })
    }

    /// Where this slide stands when `clicks` of `was` were done and the two differ in Everything at
    /// Once: at the click with the same things gone. Nothing on the screens goes away by the change.
    pub fn clicks_as_in(&self, was: &Slide, clicks: usize) -> usize {
        if self.all_at_once == was.all_at_once {
            return clicks;
        }
        // The clicks of the file, each with whether it is still one with everything at once.
        let (all, count) = Slide { all_at_once: false, ..self.clone() }.moments();
        let mut stays = vec![false; count];
        for moments in all {
            for moment in at_once(moments).iter().filter(|moment| moment.click > 0) {
                if let Some(stays) = stays.get_mut(usize::from(moment.click) - 1) {
                    *stays = true;
                }
            }
        }
        if self.all_at_once {
            stays.iter().take(clicks).filter(|stays| **stays).count()
        } else {
            let next = stays.iter().enumerate().filter(|(_, stays)| **stays).nth(clicks);
            next.map_or(count, |(at, _)| at)
        }
    }

    /// Whether anything comes, or leaves, with the slide and no click.
    pub fn starts_by_itself(&self) -> bool {
        let itself = |moment: &Moment| moment.click == 0 && moment.part != MomentPart::Nothing;
        self.moments().0.iter().flatten().any(itself)
    }

    /// How long after this many clicks the last thing they bring or take away starts, by itself; 0 with
    /// nothing that waits.
    pub fn waits(&self, clicks: usize) -> f32 {
        let of_it = |moment: &&Moment| usize::from(moment.click) == clicks && moment.part != MomentPart::Nothing;
        self.moments().0.iter().flatten().filter(of_it).fold(0.0, |most, moment| most.max(moment.after))
    }

    /// How long after this many clicks all they bring or take away is done, by itself; 0 with nothing
    /// that waits or moves.
    pub fn lasts(&self, clicks: usize) -> f32 {
        let (all, _) = self.moments();
        let of_object = |(object, moments): (&Object, &Vec<Moment>)| {
            // (The last of the paragraphs that follow each other has its time to be seen, as the others.)
            let build = object.build_in.filter(|build| build.by_paragraph && !build.on_click && clicks == 0);
            let pace = build.filter(|_| object.goes_by_its_builds()).map_or(0.0, |build| build.seconds.max(0.1));
            let of_it = |moment: &&Moment| usize::from(moment.click) == clicks && moment.part != MomentPart::Nothing;
            let end = |moment: &Moment| moment.after + moment.seconds.max(pace);
            moments.iter().filter(of_it).map(end).fold(0.0, f32::max)
        };
        self.objects.iter().zip(&all).map(of_object).fold(0.0, f32::max)
    }

    /// When, after this many clicks, something they bring or take away starts or is done: seconds, in no
    /// order.
    pub fn changes_after(&self, clicks: usize) -> Vec<f32> {
        let of_it = |moment: &Moment| usize::from(moment.click) == clicks && moment.part != MomentPart::Nothing;
        let times = |moment: Moment| [moment.after, moment.after + moment.seconds.max(0.0)];
        self.moments().0.into_iter().flatten().filter(of_it).flat_map(times).collect()
    }

    /// The places among the objects of those not on the slide after this many clicks: they come in at a
    /// later one, or left at one of these.
    pub fn away_at(&self, clicks: usize) -> Vec<usize> {
        self.away_in(BuildClock::settled(clicks))
    }

    /// The same at a point in its builds: one that comes is away until it starts to, and one that leaves
    /// only once it is gone.
    pub fn away_in(&self, clock: BuildClock) -> Vec<usize> {
        let moments = self.moments().0;
        moments.iter().enumerate().filter(|(_, moments)| is_away(moments, clock)).map(|(at, _)| at).collect()
    }

    /// Whether something of the last click, or that comes with the slide by itself, still waits for its
    /// time: the next press brings that first.
    pub fn waiting(&self, clock: BuildClock) -> bool {
        let since = if clock.step == 0 { clock.since_on } else { Some(clock.since_step) };
        // (While the slide is on its way on, all that comes with it by itself waits.)
        since.map_or_else(|| self.starts_by_itself(), |since| since < self.waits(clock.step))
    }

    /// The slide with only the words that are there at this point in its builds, those on their way too:
    /// what is away is left out, and so are the paragraphs still to come. For what tells its words, not for
    /// a picture: the lines left close up.
    pub fn words_in(&self, clock: BuildClock) -> Cow<'_, Slide> {
        if !self.objects.iter().any(Object::has_builds) {
            return Cow::Borrowed(self);
        }
        Cow::Owned(self.with_lines(&self.lines_there(&self.moments().0, clock)))
    }

    /// Of each object, which lines of its words are there at this point; `None` for one that is away. (One
    /// without words has a single line.)
    fn lines_there(&self, moments: &[Vec<Moment>], clock: BuildClock) -> Vec<Option<Vec<bool>>> {
        // (What starts now has started: at that very moment nothing of it would show. And what comes with
        // the slide comes with it: its words are told while the slide is still on its way on.)
        const STARTED: f32 = 0.002;
        let since_on = Some(clock.since_on.unwrap_or(0.0) + STARTED);
        let clock = BuildClock { since_on, since_step: clock.since_step + STARTED, ..clock };
        let of_one = |(object, moments): (&Object, &Vec<Moment>)| {
            if is_away(moments, clock) {
                return None;
            }
            let lines = object.as_text().unwrap_or_default().split('\n').count();
            let Some(count) = paragraphs(object) else { return Some(vec![true; lines]) };
            let (mut shown, on_their_way, _) = paragraphs_shown(moments, count, clock);
            for on_its_way in on_their_way {
                shown[on_its_way.paragraph] = on_its_way.amount;
            }
            let there = |line| {
                crate::paragraphs::is_shown(Some(&shown), crate::paragraphs::paragraph_of(object.paragraphs(), line))
            };
            Some((0..lines).map(there).collect())
        };
        self.objects.iter().zip(moments).map(of_one).collect()
    }

    /// The slide with only these lines of its objects' words, and without the objects that have none here.
    fn with_lines(&self, lines: &[Option<Vec<bool>>]) -> Slide {
        let mut slide = self.clone();
        for (object, lines) in slide.objects.iter_mut().zip(lines) {
            let Some(lines) = lines.as_ref().filter(|lines| lines.contains(&false)) else { continue };
            let text = object.as_text().unwrap_or_default();
            let left: Vec<&str> =
                text.split('\n').zip(lines).filter(|(_, there)| **there).map(|(text, _)| text).collect();
            let left = left.join("\n");
            object.set_text(&left);
        }
        let mut lines = lines.iter();
        slide.objects.retain(|_| lines.next().is_none_or(Option::is_some));
        slide
    }

    /// Whether all that `was` has on the screens after so many of its clicks (`clicks_of_was`) is on them too
    /// with this one, after `clicks` of its own.
    pub fn has_all_of(&self, clicks: usize, was: &Slide, clicks_of_was: usize) -> bool {
        let now = self.lines_there(&self.moments().0, BuildClock::settled(clicks));
        let then = was.lines_there(&was.moments().0, BuildClock::settled(clicks_of_was));
        then.iter().zip(&now).all(|(then, now)| {
            let Some(then) = then else { return true };
            now.as_ref().is_some_and(|now| then.iter().zip(now).all(|(then, now)| *now || !then))
        })
    }

    fn has_words(&self) -> bool {
        self.texts().iter().any(|(_, text)| !text.trim().is_empty())
    }

    /// The slide with the first words it gets: as it starts, or after the first click that brings some.
    pub fn first_words(&self) -> Cow<'_, Slide> {
        let mut steps = (0..=self.click_steps().len()).map(|step| self.words_in(BuildClock::settled(step)));
        steps.find(|slide| slide.has_words()).unwrap_or(Cow::Borrowed(self))
    }

    /// The slide with only the words the next press brings, and not those that are there already; where it
    /// brings none, those of the first press after it that does. (What still waits after the last click comes
    /// with the next press.) `None` when no more words come on this slide.
    pub fn words_next(&self, clock: BuildClock) -> Option<Slide> {
        if !self.objects.iter().any(Object::has_builds) {
            return None;
        }
        let (moments, count) = self.moments();
        let texts: Vec<Vec<&str>> =
            self.objects.iter().map(|object| object.as_text().unwrap_or_default().split('\n').collect()).collect();
        let mut there = self.lines_there(&moments, clock);
        (clock.step..=count).find_map(|step| {
            let then = self.lines_there(&moments, BuildClock::settled(step));
            let mut words = false;
            let come = |(at, then): (usize, &Option<Vec<bool>>)| {
                let was = |line: usize| there[at].as_ref().is_some_and(|there| there[line]);
                let mut new: Vec<bool> =
                    then.as_ref()?.iter().enumerate().map(|(line, then)| *then && !was(line)).collect();
                let said = |line: &usize| new[*line] && !texts[at][*line].trim().is_empty();
                // (Without the empty lines before and after its words.)
                if let Some((first, last)) = (0..new.len()).find(said).zip((0..new.len()).rfind(said)) {
                    words = true;
                    new.iter_mut().enumerate().for_each(|(line, new)| *new &= (first..=last).contains(&line));
                }
                new.contains(&true).then_some(new)
            };
            let new: Vec<_> = then.iter().enumerate().map(come).collect();
            there = then;
            words.then(|| self.with_lines(&new))
        })
    }

    /// The slide as it looks at this point in its builds: objects not yet built in are hidden,
    /// ones built out are gone, and ones on their way are faded, moved or sized part-way.
    /// Also says whether anything is still moving (or waiting to), so it is drawn again.
    pub fn built(&self, theme: &Theme, clock: BuildClock) -> (Slide, bool) {
        if !self.objects.iter().any(Object::has_builds) {
            return (self.clone(), false);
        }
        let template = theme.template_for(self);
        let mut moving = false;
        let mut slide = self.clone();
        for (object, moments) in slide.objects.iter_mut().zip(self.moments().0) {
            if moments.is_empty() {
                continue;
            }
            moving |= build(object, &moments, clock, template);
        }
        (slide, moving)
    }

    /// The one object on its way (or waiting to go) at this point in the slide's builds, when it goes as
    /// a picture of itself could: only its place and how solid it is change, and nothing else on the slide
    /// changes until the next click. `None` when that isn't so, or nothing moves.
    pub fn one_on_its_way(&self, theme: &Theme, clock: BuildClock) -> Option<OneOnItsWay> {
        clock.since_on?;
        let template = theme.template_for(self);
        // (What moves is what [`Slide::built`] says moves.)
        let moves = |at: usize, moments: &[Moment]| {
            let mut object = self.objects[at].clone();
            !moments.is_empty() && build(&mut object, moments, clock, template)
        };
        let mut all = self.moments().0.into_iter().enumerate().filter(|(at, moments)| moves(*at, moments));
        let (at, moments) = all.next().filter(|_| all.next().is_none())?;
        // (What it is cut to stays where it is while the object goes.)
        let object = self.objects.get(at).filter(|object| !object.hidden && object.shown_within().is_none())?;
        let going = |moment: &&Moment| since(moment, clock).is_some_and(|elapsed| moment.under_way(elapsed));
        let as_a_picture = |moment: &Moment| match moment.part {
            MomentPart::Whole => moment.effect != BuildEffect::Zoom,
            MomentPart::Moves { .. } | MomentPart::Nothing => true,
            MomentPart::Ground | MomentPart::Paragraphs(..) => false,
        };
        if !moments.iter().filter(going).all(as_a_picture) {
            return None;
        }
        let in_place = |moment: &Moment| match moment.part {
            MomentPart::Whole => moment.effect == BuildEffect::Dissolve,
            part => part == MomentPart::Nothing,
        };
        let only_fades = moments.iter().filter(going).all(in_place);
        let place = place_of(object, template)?;
        let own = object.opacity;
        let object = Object { frame: Some(place), opacity: 1.0, ..object.clone() };
        Some(OneOnItsWay { at, only_fades, own, place, object, moments })
    }
}

/// An object that alone is on its way on its slide ([`Slide::one_on_its_way`]).
#[derive(Clone, Debug)]
pub struct OneOnItsWay {
    /// Which of the slide's objects.
    pub at: usize,
    /// It stays in its place: only how solid it is changes.
    pub only_fades: bool,
    /// Its own strength.
    own: f32,
    place: SlideRect,
    object: Object,
    moments: Vec<Moment>,
}

impl OneOnItsWay {
    /// Which object it is.
    pub fn id(&self) -> crate::Uuid {
        self.object.id
    }

    /// Where it is at this point, and how much of its own strength it has, from 0 (not there) to 1: just
    /// as [`Slide::built`] draws it then. Good until the next click.
    pub fn stands(&self, clock: BuildClock) -> (SlideRect, f32) {
        let mut object = self.object.clone();
        build(&mut object, &self.moments, clock, None);
        let shows = if object.hidden { 0.0 } else { object.opacity };
        (object.frame.unwrap_or(self.place), shows)
    }

    /// Whether it is still on its way at this point, or waits to go. Good until the next click.
    pub fn is_going(&self, clock: BuildClock) -> bool {
        build(&mut self.object.clone(), &self.moments, clock, None)
    }

    /// Has it all there on its slide, or not at all: the two pictures it fades between.
    /// `built` is the slide as [`Slide::built`] draws it while it is on its way.
    pub fn all_or_nothing(&self, built: &mut Slide, there: bool) {
        if let Some(object) = built.objects.get_mut(self.at) {
            (object.hidden, object.opacity) = (!there, self.own);
        }
    }
}

/// Makes an object look as it does at this point in its builds, and says whether any of it is still moving
/// or waits to.
fn build(object: &mut Object, moments: &[Moment], clock: BuildClock, template: Option<&ThemeTemplate>) -> bool {
    let (to, mut moving) = moved(moments, clock);
    let (whole, whole_moves) = track(moments, MomentPart::Whole, clock);
    let (ground, ground_moves) = track(moments, MomentPart::Ground, clock);
    moving |= whole_moves || ground_moves;
    if let Some(count) = paragraphs(object) {
        let (shown, on_their_way, words_move) = paragraphs_shown(moments, count, clock);
        moving |= words_move;
        object.moving_paragraphs = on_their_way;
        object.shown_paragraphs = shown.iter().any(|shown| *shown < 1.0).then_some(shown);
    }
    fade_ground(object, ground.amount);
    if let Some(from) = place_of(object, template).filter(|_| to != (0.0, 0.0)) {
        object.carry_to(SlideRect { x: from.x + to.0, y: from.y + to.1, ..from });
    }
    if let Some(by) = whole.by {
        let rect = place_of(object, template);
        apply(object, by, whole.amount, rect);
    } else if whole.amount <= 0.0 {
        object.hidden = true;
    }
    moving
}

/// An object's place, its own or its template's. (A build must not give a role-based object a place on a
/// blank template.)
fn place_of(object: &Object, template: Option<&ThemeTemplate>) -> Option<SlideRect> {
    object.frame.or_else(|| {
        template
            .filter(|t| !t.free_form || !t.boxes.is_empty() || object.role.is_none())
            .map(|t| t.place_for(object.role.as_ref()))
    })
}

/// Where an object is that moves, as so far to the right and down from its own place, and whether it is
/// still on its way there or waits to go.
fn moved(moments: &[Moment], clock: BuildClock) -> ((f32, f32), bool) {
    let mut at = (0.0, 0.0);
    let mut moving = false;
    for moment in moments {
        let Some((from, to)) = moment.moves() else { continue };
        // (While the slide itself comes, what moves with it stands where it will start.)
        let coming = (moment.click == 0 && clock.since_on.is_none()).then_some(0.0);
        let Some(elapsed) = since(moment, clock).or(coming) else { continue };
        moving |= coming.is_none() && moment.under_way(elapsed);
        if elapsed < moment.after {
            continue;
        }
        let along = moment.progress(elapsed);
        at = if along >= 1.0 { to } else { (from.0 + (to.0 - from.0) * along, from.1 + (to.1 - from.1) * along) };
    }
    (at, moving)
}

/// What is left of an object's moments with everything at once: what leaves, and what comes again after
/// it left. (What moves stands in its own place, where it is on the slide's picture.)
fn at_once(mut moments: Vec<Moment>) -> Vec<Moment> {
    moments.sort_by(|a, b| a.click.cmp(&b.click).then(a.after.total_cmp(&b.after)));
    let mut left = Vec::new();
    let stays = |moment: Moment| {
        if !moment.shows_or_hides() {
            return None;
        }
        if moment.leaves {
            left.push(moment.part);
            return Some(moment);
        }
        left.iter().find_map(|gone| moment.part.shared_with(*gone)).map(|part| Moment { part, ..moment })
    };
    moments.into_iter().filter_map(stays).collect()
}

/// How long ago a moment's click came; `None` while it is yet to.
fn since(moment: &Moment, clock: BuildClock) -> Option<f32> {
    match usize::from(moment.click) {
        0 => clock.since_on,
        click if click < clock.step => Some(f32::MAX),
        click if click == clock.step => Some(clock.since_step),
        _ => None,
    }
}

/// Whether an object is away: one that comes is until it starts to, one that leaves once it is gone.
fn is_away(moments: &[Moment], clock: BuildClock) -> bool {
    let Showing { amount, by } = track(moments, MomentPart::Whole, clock).0;
    amount <= 0.0 && by.is_none_or(|by| by.leaves)
}

/// How much of an object, or of its ground, shows, and whether that is still moving or waits to.
fn track(moments: &[Moment], part: MomentPart, clock: BuildClock) -> (Showing, bool) {
    let of_it = || moments.iter().filter(|moment| moment.part == part);
    let mut showing = Showing::before(of_it().next());
    let mut moving = false;
    for moment in of_it() {
        let elapsed = since(moment, clock);
        showing.pass(moment, elapsed);
        moving |= elapsed.is_some_and(|elapsed| moment.under_way(elapsed));
    }
    (showing, moving)
}

/// How much of each of so many paragraphs shows in its place, those on their way there or from there, and
/// whether any is still moving or waits to.
fn paragraphs_shown(moments: &[Moment], count: usize, clock: BuildClock) -> (Vec<f32>, Vec<MovingParagraph>, bool) {
    let mut shown: Vec<Option<Showing>> = vec![None; count];
    let mut moving = false;
    for moment in moments {
        let MomentPart::Paragraphs(first, last) = moment.part else { continue };
        let range = usize::from(first).min(count)..(usize::from(last) + 1).min(count);
        let elapsed = since(moment, clock);
        moving |= !range.is_empty() && elapsed.is_some_and(|elapsed| moment.under_way(elapsed));
        for shown in shown.get_mut(range).into_iter().flatten() {
            shown.get_or_insert_with(|| Showing::before(Some(moment))).pass(moment, elapsed);
        }
    }
    let mut on_their_way = Vec::new();
    let mut in_place = |(paragraph, shown): (usize, Option<Showing>)| {
        let Some(Showing { amount, by }) = shown else { return 1.0 };
        if let Some(Moment { effect, direction, .. }) = by.filter(|_| amount > 0.0 && amount < 1.0) {
            on_their_way.push(MovingParagraph { paragraph, effect, direction, amount });
            return 0.0;
        }
        amount
    };
    let shown = shown.into_iter().enumerate().map(&mut in_place).collect();
    (shown, on_their_way, moving)
}

/// Shows so much of a text object's own fill, line and shadow, its words left as they are.
fn fade_ground(object: &mut Object, amount: f32) {
    if amount >= 1.0 {
        return;
    }
    if amount <= 0.0 {
        (object.fill, object.gradient, object.stroke, object.shadow) = (None, None, None, None);
        return;
    }
    let fade = |color: crate::Rgba| crate::Rgba { a: (f32::from(color.a) * amount).round() as u8, ..color };
    object.fill = object.fill.map(fade);
    object.gradient = object.gradient.as_ref().map(|gradient| gradient.coloured(fade));
    object.stroke.iter_mut().for_each(|stroke| stroke.color = fade(stroke.color));
    object.shadow.iter_mut().for_each(|shadow| shadow.color = fade(shadow.color));
}

/// How many paragraphs a text object built paragraph by paragraph has: one more than its line
/// breaks, but for lines that go on with the paragraph above them. `None` for an object that isn't
/// text.
fn paragraphs(object: &Object) -> Option<usize> {
    let last = object.as_text()?.trim_end().matches('\n').count();
    Some(crate::paragraphs::paragraph_of(object.paragraphs(), last) + 1)
}

/// Shows an object part-way through a build: `amount` 1 is all there, 0 is gone.
fn apply(object: &mut Object, build: Moment, amount: f32, rect: Option<SlideRect>) {
    if amount <= 0.0 {
        object.hidden = true;
        return;
    }
    if amount >= 1.0 {
        return;
    }
    // (With no place of its own to move from, it only fades.)
    let Some(place) = rect else {
        object.opacity *= amount;
        return;
    };
    let edge = object.shown_within().unwrap_or(crate::WHOLE_SLIDE);
    let (moved, shows) = on_its_way(build.effect, build.direction, amount, place, edge);
    if moved != place {
        object.carry_to(moved);
    }
    object.opacity *= shows;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Role, Shape};

    fn shape_with(build_in: Option<Build>, build_out: Option<Build>) -> Object {
        let mut object = Object::shape(Shape::Rectangle);
        object.frame = Some(SlideRect { x: 100.0, y: 100.0, w: 200.0, h: 100.0 });
        object.build_in = build_in;
        object.build_out = build_out;
        object
    }

    #[test]
    fn a_build_with_the_slide_waits_for_the_slide_then_fades_in() {
        let slide = Slide::new(vec![shape_with(Some(Build::of(BuildEffect::Dissolve)), None)]);
        let theme = Theme::builtin();
        let at = |since_on| slide.built(&theme, BuildClock { step: 0, since_on, since_step: 0.0 });
        let (during_transition, moving) = at(None);
        assert!(during_transition.objects[0].hidden && !moving);
        let (half, moving) = at(Some(0.3));
        assert!(!half.objects[0].hidden && moving);
        assert!((half.objects[0].opacity - 0.5).abs() < 0.01, "{}", half.objects[0].opacity);
        let (done, moving) = at(Some(5.0));
        assert_eq!((done.objects[0].opacity, done.objects[0].hidden, moving), (1.0, false, false));
        // A slide without builds is left as it is.
        let plain = Slide::new(vec![Object::text(Role::primary(), "Hi")]);
        assert_eq!(plain.built(&theme, BuildClock::settled(0)), (plain.clone(), false));
    }

    #[test]
    fn text_built_by_paragraph_shows_one_more_paragraph_each_click() {
        let mut text = Object::text(Role::primary(), "One\nTwo\nThree");
        text.build_in = Some(Build { on_click: true, by_paragraph: true, ..Build::of(BuildEffect::Dissolve) });
        let slide = Slide::new(vec![text]);
        assert_eq!(slide.click_steps(), [[(0, true)], [(0, true)], [(0, true)]]);
        assert!(slide.away_at(1).is_empty(), "its first paragraph is there");
        let theme = Theme::builtin();
        let at = |step| slide.built(&theme, BuildClock::settled(step)).0.objects[0].clone();
        assert!(at(0).hidden);
        assert_eq!((at(1).hidden, at(1).shown_paragraphs), (false, Some(vec![1.0, 0.0, 0.0])));
        assert_eq!(at(2).shown_paragraphs, Some(vec![1.0, 1.0, 0.0]));
        assert_eq!((at(3).hidden, at(3).shown_paragraphs), (false, None), "all three: shown whole");
        // A line that goes on with the paragraph above it comes in with that one.
        let mut on = slide.clone();
        if let crate::ObjectKind::Text { paragraphs, .. } = &mut on.objects[0].kind {
            *paragraphs = vec![crate::ParagraphStyle::default(); 3];
            paragraphs[1].continued = true;
        }
        assert_eq!(on.click_steps().len(), 2);
        // With the slide: one paragraph each turn of its time.
        let mut timed = Object::text(Role::primary(), "One\nTwo");
        timed.build_in = Some(Build { seconds: 1.0, by_paragraph: true, ..Build::of(BuildEffect::Dissolve) });
        let slide = Slide::new(vec![timed]);
        let after = |since| slide.built(&theme, BuildClock { step: 0, since_on: Some(since), since_step: 0.0 });
        assert_eq!(after(0.5).0.objects[0].shown_paragraphs, Some(vec![1.0, 0.0]));
        assert!(after(0.5).1, "still to come");
        assert_eq!((after(1.5).0.objects[0].shown_paragraphs.clone(), after(1.5).1), (None, false));
    }

    /// What moves goes from place to place at its clicks, and stays; Everything at Once has it in its own.
    #[test]
    fn an_object_moves_at_its_clicks_and_stays_there() {
        let go = |click: u16, from: (f32, f32), to: (f32, f32)| Moment {
            part: MomentPart::Moves { from, to },
            ..Moment::of(Build { seconds: 1.0, ..Build::of(BuildEffect::Dissolve) }, click, false)
        };
        let nothing = |click: u16| Moment { part: MomentPart::Nothing, ..go(click, (0.0, 0.0), (0.0, 0.0)) };
        let mut object = shape_with(None, None);
        let home = object.frame.expect("a place of its own");
        let (own, far) = ((0.0, 0.0), (100.0, 40.0));
        object.moments = vec![go(1, own, far), nothing(1), go(3, far, (-20.0, 0.0)), nothing(3)];
        let mut other = shape_with(None, None);
        other.moments = vec![Moment { part: MomentPart::Whole, seconds: 0.0, ..go(2, own, own) }];
        let mut slide = Slide::new(vec![object, other]);
        let theme = Theme::builtin();
        let place = |slide: &Slide, step: usize, since_step: f32| {
            let (built, moving) = slide.built(&theme, BuildClock { step, since_on: Some(9.0), since_step });
            let frame = built.objects[0].frame.unwrap();
            assert_eq!((frame.w, frame.h, built.objects[0].hidden), (home.w, home.h, false));
            ((frame.x - home.x).round(), (frame.y - home.y).round(), moving)
        };
        assert_eq!(slide.clicks().iter().map(Vec::len).collect::<Vec<_>>(), [1, 1, 1]);
        assert_eq!(slide.clicks()[0][0].1.moves_to(), Some((100.0, 40.0)), "not the nothing beside it");
        assert_eq!(place(&slide, 0, 9.0), (0.0, 0.0, false));
        assert_eq!(place(&slide, 1, 0.5), (50.0, 20.0, true));
        assert_eq!(place(&slide, 1, 1.0), (100.0, 40.0, false));
        assert_eq!(place(&slide, 2, 9.0), (100.0, 40.0, false));
        assert_eq!(place(&slide, 3, 0.5), (40.0, 20.0, true), "from where it is to the next place");
        assert_eq!(place(&slide, 3, 9.0), (-20.0, 0.0, false));
        assert_eq!((slide.lasts(1), slide.away_at(3)), (1.0, vec![]));
        // One that comes home with the slide stands away while the slide comes; one that waits is at home.
        let mut coming = slide.clone();
        coming.objects[0].moments = vec![go(0, far, own)];
        assert_eq!(place(&coming, 0, 0.0), (0.0, 0.0, false));
        let start = |slide: &Slide, since_on| {
            let (built, moving) = slide.built(&theme, BuildClock { step: 0, since_on, since_step: 0.0 });
            ((built.objects[0].frame.unwrap().x - home.x).round(), moving)
        };
        assert_eq!(
            [None, Some(0.0), Some(0.5)].map(|on| start(&coming, on)),
            [(100.0, false), (100.0, true), (50.0, true)]
        );
        coming.objects[0].moments[0].after = 1.0;
        assert_eq!(
            [None, Some(0.5), Some(1.5)].map(|on| start(&coming, on)),
            [(0.0, false), (0.0, true), (50.0, true)]
        );
        slide.all_at_once = true;
        assert_eq!((slide.clicks().len(), place(&slide, 0, 0.0)), (0, (0.0, 0.0, false)));
    }

    #[test]
    fn one_on_its_way_stands_where_the_slide_draws_it() {
        let theme = Theme::builtin();
        let timed = |effect, part, leaves| Moment {
            seconds: 1.0,
            after: 0.25,
            effect,
            direction: Direction::FromRight,
            leaves,
            ..comes(1, part)
        };
        let part = MomentPart::Moves { from: (0.0, 0.0), to: (-700.0, 40.5) };
        let (fade, fly) = (BuildEffect::Dissolve, BuildEffect::Fly);
        let ways = [
            vec![timed(fade, MomentPart::Whole, false)],
            vec![timed(fade, MomentPart::Whole, true)],
            vec![timed(fly, MomentPart::Whole, false)],
            vec![timed(fly, MomentPart::Whole, true)],
            vec![timed(fade, part, false)],
            vec![timed(fade, part, false), timed(fade, MomentPart::Whole, false)],
        ];
        for moments in ways {
            let mut picture = shape_with(None, None);
            (picture.opacity, picture.moments) = (0.8, moments);
            let slide = Slide::new(vec![shape_with(None, None), picture]);
            let clock = |since_step| BuildClock { step: 1, since_on: Some(9.0), since_step };
            let one = slide.one_on_its_way(&theme, clock(0.0)).expect("one is on its way");
            assert_eq!(one.at, 1);
            for tenth in 0..=15 {
                let clock = clock(tenth as f32 / 10.0);
                let drawn = &slide.built(&theme, clock).0.objects[1];
                let (place, shows) = one.stands(clock);
                assert_eq!(shows == 0.0, drawn.hidden, "at {clock:?}");
                if !drawn.hidden {
                    assert_eq!(Some(place), drawn.frame, "at {clock:?}");
                    assert!((shows * 0.8 - drawn.opacity).abs() < 1e-6, "at {clock:?}");
                }
            }
            assert!(slide.one_on_its_way(&theme, clock(1.3)).is_none(), "it has arrived");
            assert!(slide.one_on_its_way(&theme, BuildClock::settled(0)).is_none(), "before its click");
        }
    }

    #[test]
    fn what_a_picture_of_it_could_not_do_is_not_one_on_its_way() {
        let theme = Theme::builtin();
        let clock = BuildClock { step: 1, since_on: Some(9.0), since_step: 0.1 };
        let goes = |effect, part| Moment { seconds: 1.0, effect, ..comes(1, part) };
        let with = |moments: &[Moment]| Object { moments: moments.to_vec(), ..shape_with(None, None) };
        let one = |objects| Slide::new(objects).one_on_its_way(&theme, clock).map(|one| one.at);
        let fade = goes(BuildEffect::Dissolve, MomentPart::Whole);
        assert_eq!(one(vec![with(&[fade])]), Some(0));
        // Another that goes too, or waits to; one that comes at a later click doesn't matter.
        assert_eq!(one(vec![with(&[fade]), with(&[fade])]), None);
        assert_eq!(one(vec![with(&[fade]), with(&[Moment { after: 5.0, seconds: 0.0, ..fade }])]), None);
        assert_eq!(one(vec![with(&[fade]), with(&[Moment { click: 2, ..fade }])]), Some(0));
        // It grows, or only some of it comes, or it is cut to a part of the slide.
        assert_eq!(one(vec![with(&[goes(BuildEffect::Zoom, MomentPart::Whole)])]), None);
        assert_eq!(one(vec![words("a\nb", &[goes(BuildEffect::Dissolve, MomentPart::Paragraphs(0, 0))])]), None);
        assert_eq!(one(vec![words("a", &[goes(BuildEffect::Dissolve, MomentPart::Ground)])]), None);
        let mut cut = with(&[fade]);
        let placed = cut.frame.expect("a place");
        cut.cut = Some(crate::Cut { placed, edge: SlideRect { w: 50.0, ..placed } });
        assert_eq!(one(vec![cut]), None);
        // The slide itself is still coming.
        let slide = Slide::new(vec![with(&[fade])]);
        assert!(slide.one_on_its_way(&theme, BuildClock { since_on: None, ..clock }).is_none());
    }

    /// What the file did at a click and isn't shown here moves nothing: alone it is nothing on its way,
    /// and beside an object that is, it is no second one.
    #[test]
    fn what_shows_nothing_is_not_on_its_way() {
        let theme = Theme::builtin();
        let clock = BuildClock { step: 1, since_on: Some(9.0), since_step: 0.1 };
        let with = |part| Object { moments: vec![Moment { seconds: 1.0, ..comes(1, part) }], ..shape_with(None, None) };
        let one = |objects| {
            let slide = Slide::new(objects);
            let one = slide.one_on_its_way(&theme, clock).map(|one| one.at);
            assert!(one.is_none() || slide.built(&theme, clock).1, "only what is drawn moving");
            one
        };
        assert_eq!(one(vec![with(MomentPart::Nothing)]), None);
        assert_eq!(one(vec![with(MomentPart::Nothing), with(MomentPart::Whole)]), Some(1));
    }

    #[test]
    fn one_that_only_fades_is_told_from_one_that_moves_too() {
        let theme = Theme::builtin();
        let clock = |since_step| BuildClock { step: 1, since_on: Some(9.0), since_step };
        let goes = |effect, part, after| Moment { seconds: 1.0, effect, after, ..comes(1, part) };
        let fade = goes(BuildEffect::Dissolve, MomentPart::Whole, 0.0);
        let part = MomentPart::Moves { from: (0.0, 0.0), to: (50.0, 0.0) };
        let slide = |moments: &[Moment]| {
            Slide::new(vec![Object { moments: moments.to_vec(), opacity: 0.8, ..shape_with(None, None) }])
        };
        let fades = |moments: &[Moment], since| {
            slide(moments).one_on_its_way(&theme, clock(since)).expect("one is on its way").only_fades
        };
        assert!(fades(&[fade], 0.0));
        assert!(!fades(&[goes(BuildEffect::Fly, MomentPart::Whole, 0.0)], 0.0));
        // A move that still waits counts, and one that is over doesn't: it stands where that took it.
        assert!(!fades(&[fade, goes(BuildEffect::Dissolve, part, 0.5)], 0.1));
        let moved = [Moment { seconds: 0.2, ..goes(BuildEffect::Dissolve, part, 0.0) }, fade];
        assert!(!fades(&moved, 0.1) && fades(&moved, 0.3));
        // The two pictures it fades between, in the place it was taken to, at its own strength.
        let slide = slide(&moved);
        let (built, _) = slide.built(&theme, clock(0.5));
        let one = slide.one_on_its_way(&theme, clock(0.5)).expect("one is on its way");
        let (mut without, mut with) = (built.clone(), built);
        one.all_or_nothing(&mut without, false);
        one.all_or_nothing(&mut with, true);
        assert!(without.objects[0].hidden);
        assert_eq!(with, slide.built(&theme, BuildClock::settled(1)).0);
        assert!(one.is_going(clock(0.9)) && !one.is_going(clock(1.0)));
    }

    /// One saved with a move opens where moves aren't known: that moment goes, the click stays.
    #[test]
    fn a_kind_of_moment_that_isnt_known_leaves_its_click() {
        let mut object = shape_with(None, None);
        let nothing = Moment { part: MomentPart::Nothing, ..Moment::of(Build::of(BuildEffect::Dissolve), 1, false) };
        object.moments =
            vec![Moment { part: MomentPart::Moves { from: (0.0, 0.0), to: (5.0, 6.5) }, ..nothing }, nothing];
        let mut saved = serde_json::to_value(&object).unwrap();
        assert_eq!(saved["moments"][0]["part"], serde_json::json!({"moves": {"from": [0.0, 0.0], "to": [5.0, 6.5]}}));
        assert_eq!(serde_json::from_value::<Object>(saved.clone()).unwrap(), object);
        saved["moments"][0]["part"] = serde_json::json!({"spins": [5.0, 6.5]});
        let read: Object = serde_json::from_value(saved).unwrap();
        assert_eq!(read.moments, [nothing]);
        assert_eq!(Slide::new(vec![read]).clicks().len(), 1);
    }

    /// A paragraph on its way isn't in its place yet: it is given with how it comes and how much of it is there.
    #[test]
    fn a_paragraph_moves_by_its_own_effect_while_the_others_stay() {
        let mut words = Object::text(Role::primary(), "One\nTwo\nThree");
        let fly = Moment::of(Build { seconds: 1.0, ..Build::of(BuildEffect::Fly) }, 1, false);
        words.moments = vec![Moment { part: MomentPart::Paragraphs(1, 2), ..fly }];
        let slide = Slide::new(vec![words]);
        let at = |since_step| {
            let (built, moving) =
                slide.built(&Theme::builtin(), BuildClock { step: 1, since_on: Some(9.0), since_step });
            let object = &built.objects[0];
            let way: Vec<_> = object.moving_paragraphs.iter().map(|p| (p.paragraph, p.effect, p.amount)).collect();
            (object.shown_paragraphs.clone(), way, moving)
        };
        assert_eq!(at(0.0), (Some(vec![1.0, 0.0, 0.0]), vec![], true));
        let way = vec![(1, BuildEffect::Fly, 0.5), (2, BuildEffect::Fly, 0.5)];
        assert_eq!(at(0.5), (Some(vec![1.0, 0.0, 0.0]), way, true));
        assert_eq!(at(1.0), (None, vec![], false));
    }

    #[test]
    fn clicks_bring_objects_in_then_take_them_out_in_order() {
        let click_in = Build { on_click: true, ..Build::of(BuildEffect::Fly) };
        let slide = Slide::new(vec![
            shape_with(Some(click_in), Some(Build::of(BuildEffect::Dissolve))),
            shape_with(Some(click_in), None),
        ]);
        assert_eq!(slide.click_steps(), [[(0, true)], [(1, true)], [(0, false)]]);
        assert_eq!(
            [0, 1, 2, 3, 9].map(|clicks| slide.away_at(clicks)),
            [vec![0, 1], vec![1], vec![], vec![0], vec![0]]
        );
        let theme = Theme::builtin();
        let hidden = |step: usize| {
            let (built, _) = slide.built(&theme, BuildClock::settled(step));
            built.objects.iter().map(|o| o.hidden).collect::<Vec<_>>()
        };
        assert_eq!(hidden(0), [true, true]);
        assert_eq!(hidden(1), [false, true]);
        assert_eq!(hidden(2), [false, false]);
        assert_eq!(hidden(3), [true, false], "the first one has gone out");
        // A build set going just now is at its start; one long done stays still. (Stepping back
        // to a step must not count as setting its build going again.)
        let fresh = slide.built(&theme, BuildClock { step: 1, since_on: Some(9.0), since_step: 0.0 }).0;
        assert!(fresh.objects[0].hidden);
        let still = slide.built(&theme, BuildClock { step: 1, since_on: Some(9.0), since_step: 3600.0 }).0;
        assert!(!still.objects[0].hidden && still.objects[0].frame == shape_with(None, None).frame);
        // Flying in from the left, part-way: it is to the left of its place.
        let (flying, moving) = slide.built(&theme, BuildClock { step: 1, since_on: Some(9.0), since_step: 0.3 });
        assert!(moving);
        let frame = flying.objects[0].frame.unwrap();
        assert!(frame.x < 100.0 && frame.x > -200.0, "{frame:?}");
    }

    #[test]
    fn what_is_cut_at_an_edge_flies_in_from_there_and_moved_by_hand_it_is_whole() {
        let mut shape = Object::shape(Shape::Rectangle);
        let placed = SlideRect { x: 400.0, y: 100.0, w: 200.0, h: 100.0 };
        let edge = SlideRect { x: 240.0, y: 0.0, w: 1440.0, h: 1080.0 };
        shape.frame = Some(placed);
        shape.cut = Some(crate::Cut { edge, placed });
        let at = |direction: Direction, amount: f32| {
            let mut shape = shape.clone();
            let build = Build { direction, ..Build::of(BuildEffect::Fly) };
            apply(&mut shape, Moment::of(build, 1, false), amount, Some(placed));
            assert_eq!(shape.shown_within(), Some(edge), "on its way");
            shape.frame.unwrap()
        };
        let near = |a: f32, b: f32| (a - b).abs() < 0.1;
        assert!(near(at(Direction::FromLeft, 0.000_01).x, 40.0), "right beside the edge");
        assert!(near(at(Direction::FromRight, 0.000_01).x, 1680.0));
        assert!(near(at(Direction::FromLeft, 0.5).x, 220.0));
        let saved: Object = serde_json::from_value(serde_json::to_value(&shape).unwrap()).unwrap();
        assert_eq!(saved.shown_within(), Some(edge));
        shape.frame = Some(SlideRect { x: 401.0, ..placed });
        assert_eq!(shape.shown_within(), None);
    }
    fn comes(click: u16, part: MomentPart) -> Moment {
        Moment { part, ..Moment::of(Build { seconds: 0.0, ..Build::of(BuildEffect::Dissolve) }, click, false) }
    }

    fn leaves(click: u16) -> Moment {
        Moment { leaves: true, ..comes(click, MomentPart::Whole) }
    }

    fn words(text: &str, moments: &[Moment]) -> Object {
        Object {
            moments: moments.to_vec(),
            fill: Some(crate::Rgba::rgb(9, 9, 9)),
            ..Object::text(Role::primary(), text)
        }
    }

    /// What is on the slide after so many clicks: each object's words, "[" before those on a ground.
    fn seen(slide: &Slide, clicks: usize) -> String {
        let (built, moving) = slide.built(&Theme::builtin(), BuildClock::settled(clicks));
        assert!(!moving);
        let of = |object: &Object| {
            if object.hidden {
                return "-".to_owned();
            }
            let shown = |at: usize| object.shown_paragraphs.as_ref().is_none_or(|shown| shown[at] > 0.0);
            let lines = object.as_text().unwrap_or("#").lines().enumerate();
            let lines: Vec<&str> = lines.filter(|(at, _)| shown(*at)).map(|(_, line)| line).collect();
            format!("{}{}", if object.fill.is_some() { "[" } else { "" }, lines.join(" "))
        };
        built.objects.iter().map(of).collect::<Vec<_>>().join(" / ")
    }

    fn all_seen(slide: &Slide) -> Vec<String> {
        (0..=slide.click_steps().len()).map(|clicks| seen(slide, clicks)).collect()
    }

    /// Two boxes in two languages, whose paragraphs take turns, each on a ground that comes first.
    #[test]
    fn two_boxes_take_turns_a_paragraph_at_a_time() {
        let line = |click, at| comes(click, MomentPart::Paragraphs(at, at));
        let slide = Slide::new(vec![
            words("a\nb", &[comes(1, MomentPart::Ground), line(2, 0), line(5, 1)]),
            words("x\ny", &[line(6, 1), line(4, 0), comes(3, MomentPart::Ground)]),
        ]);
        let expected = [" / ", "[ / ", "[a / ", "[a / [", "[a / [x", "[a b / [x", "[a b / [x y"];
        assert_eq!(all_seen(&slide), expected);
        assert_eq!(slide.click_steps()[4], [(0, true)]);
        assert!(!slide.starts_by_itself());
    }

    #[test]
    fn things_come_and_leave_in_the_order_of_their_clicks() {
        let slide = Slide::new(vec![
            words("a", &[leaves(2)]),
            words("b", &[comes(2, MomentPart::Whole), leaves(3)]),
            words("c", &[comes(1, MomentPart::Whole), leaves(2), comes(3, MomentPart::Whole)]),
            words("d", &[]),
        ]);
        assert_eq!(all_seen(&slide), ["[a / - / - / [d", "[a / - / [c / [d", "- / [b / - / [d", "- / - / [c / [d"]);
        assert_eq!(
            [0, 1, 2, 3, 9].map(|clicks| slide.away_at(clicks)),
            [vec![1, 2], vec![1], vec![0, 2], vec![0, 1], vec![0, 1]]
        );
        assert_eq!(slide.click_steps()[1], [(0, false), (1, true), (2, false)]);
    }

    /// What nothing names is there: a paragraph without a click, one added later, the ground of a box
    /// whose words have clicks, and what is asked of paragraphs that are gone.
    #[test]
    fn what_no_moment_names_is_there_from_the_start() {
        let at = |first, last| comes(1, MomentPart::Paragraphs(first, last));
        let slide = Slide::new(vec![words("a\nb\nc", &[at(1, 1)]), words("x", &[at(0, 0)]), words("y", &[at(4, 9)])]);
        assert_eq!(all_seen(&slide), ["[a c / [ / [y", "[a b c / [x / [y"]);
        let odd = Slide::new(vec![words("a\nb", &[at(1, 0), at(u16::MAX, u16::MAX)])]);
        assert_eq!(all_seen(&odd), ["[a b"; 2], "still a click: it is in the order");
    }

    /// The numbers only give the order: with an object gone no press is left over, and what is made
    /// here comes after all of them.
    #[test]
    fn a_number_nothing_has_is_no_click_and_builds_made_here_come_last() {
        let click = Build { on_click: true, ..Build::of(BuildEffect::Dissolve) };
        let mut made_here = words("m", &[]);
        (made_here.build_in, made_here.build_out) = (Some(click), Some(click));
        let mut slide = Slide::new(vec![
            made_here,
            words("a", &[comes(10, MomentPart::Whole)]),
            words("b", &[comes(20, MomentPart::Whole)]),
            words("c", &[comes(u16::MAX, MomentPart::Whole)]),
        ]);
        assert_eq!(slide.click_steps(), [[(1, true)], [(2, true)], [(3, true)], [(0, true)], [(0, false)]]);
        slide.objects.remove(2);
        assert_eq!(all_seen(&slide), ["- / - / -", "- / [a / -", "- / [a / [c", "[m / [a / [c", "- / [a / [c"]);
        // An object with moments of its own goes by those alone.
        slide.objects[0].moments = vec![comes(10, MomentPart::Whole)];
        assert_eq!(all_seen(&slide), ["- / - / -", "[m / [a / -", "[m / [a / [c"]);
    }

    /// What a presentation does at a click and we don't show stays a click.
    #[test]
    fn a_click_that_shows_nothing_is_still_a_click() {
        let nothing = |click| comes(click, MomentPart::Nothing);
        let mut slide = Slide::new(vec![
            words("a", &[nothing(2), nothing(4)]),
            words("b", &[comes(1, MomentPart::Whole), comes(3, MomentPart::Ground)]),
            words("c", &[comes(3, MomentPart::Whole)]),
        ]);
        assert_eq!(all_seen(&slide), ["[a / - / -", "[a / b / -", "[a / b / -", "[a / [b / [c", "[a / [b / [c"]);
        assert!(!Slide::new(vec![words("a", &[nothing(0)])]).starts_by_itself());
        // A build made here for the object it is noted on still goes.
        slide.objects[0].build_out = Some(Build::of(BuildEffect::Dissolve));
        assert_eq!((slide.click_steps().len(), seen(&slide, 5).as_str()), (5, "- / [b / [c"));
    }

    #[test]
    fn all_at_once_leaves_only_the_clicks_that_take_something_away() {
        let click = Build { on_click: true, ..Build::of(BuildEffect::Dissolve) };
        let mut made_here = words("m", &[]);
        (made_here.build_in, made_here.build_out) = (Some(click), Some(click));
        let mut slide = Slide::new(vec![
            words("a", &[comes(1, MomentPart::Whole), leaves(3)]),
            words("b\nc", &[comes(2, MomentPart::Paragraphs(1, 1)), comes(4, MomentPart::Nothing)]),
            words("d", &[leaves(2), comes(5, MomentPart::Whole)]),
            words("e", &[comes(0, MomentPart::Whole)]),
            made_here,
        ]);
        assert_eq!(slide.click_steps().len(), 7);
        slide.all_at_once = true;
        assert_eq!(slide.clicks().len(), 4);
        let all = [
            "[a / [b c / [d / [e / [m",
            "[a / [b c / - / [e / [m",
            "- / [b c / - / [e / [m",
            "- / [b c / [d / [e / [m",
            "- / [b c / [d / [e / -",
        ];
        assert_eq!(all_seen(&slide), all);
        assert!(!slide.starts_by_itself());
        assert!(slide.built(&Theme::builtin(), BuildClock { step: 0, since_on: None, since_step: 0.0 }).0 == slide);
    }

    /// Each part by itself: a paragraph that leaves keeps no other waiting, and what comes again at the
    /// click it left at is there again.
    #[test]
    fn all_at_once_looks_at_each_part_of_an_object() {
        use MomentPart::{Paragraphs, Whole};
        let gone = |click, part| Moment { leaves: true, ..comes(click, part) };
        let mut slide = Slide::new(vec![
            words("a\nb", &[comes(1, Paragraphs(0, 0)), gone(2, Paragraphs(0, 0)), comes(3, Paragraphs(1, 1))]),
            words("c", &[comes(1, Whole), gone(4, Whole), Moment { after: 1.0, ..comes(4, Whole) }]),
            words("d\ne", &[gone(2, Paragraphs(0, 0)), comes(5, Paragraphs(0, 1))]),
        ]);
        slide.all_at_once = true;
        assert_eq!(all_seen(&slide), ["[a b / [c / [d e", "[b / [c / [e", "[b / [c / [e", "[b / [c / [d e"]);
    }

    #[test]
    fn moments_stay_with_their_paragraphs_when_the_words_change() {
        let line = |click, at| comes(click, MomentPart::Paragraphs(at, at));
        let object = words("one\ntwo\nthree", &[line(1, 0), line(2, 1), line(3, 2), comes(4, MomentPart::Ground)]);
        let after = |change: &dyn Fn(&mut Object)| {
            let mut object = object.clone();
            change(&mut object);
            all_seen(&Slide::new(vec![object])).join("|")
        };
        assert_eq!(after(&|_| ()), "|one|one two|one two three|[one two three");
        assert_eq!(after(&|o| o.set_text("One\nTWO!\nthree")), "|One|One TWO!|One TWO! three|[One TWO! three");
        assert_eq!(
            after(&|o| o.set_text("new\none\ntwo\nthree")),
            "new|new one|new one two|new one two three|[new one two three"
        );
        assert_eq!(
            after(&|o| o.set_text("one\ntwo\nthirty\nthree")),
            "thirty|one thirty|one two thirty|one two thirty three|[one two thirty three"
        );
        assert_eq!(after(&|o| o.set_text("one\nthree")), "|one|one three|[one three");
        assert_eq!(after(&|o| o.set_text("one\ntwo")), "|one|one two|[one two");
        // Parted and joined by a key in the editor.
        assert_eq!(after(&|o| o.replace_text(5, 5, "\n")), "wo|one wo|one t wo|one t wo three|[one t wo three");
        assert_eq!(after(&|o| o.replace_text(3, 4, "")), "|onetwo|onetwo three|[onetwo three");
        let mut range = words("a\nb\nc", &[comes(1, MomentPart::Paragraphs(0, 1))]);
        range.set_text("a\nx\nb\nc");
        assert_eq!(range.moments, [comes(1, MomentPart::Paragraphs(0, 2))]);
    }

    #[test]
    fn everything_at_once_set_while_the_slide_is_up_takes_nothing_off_it() {
        use MomentPart::Whole;
        // One comes and leaves again, one comes, one leaves by its build, one is always there.
        let mut by_build = words("four", &[]);
        by_build.build_out = Some(Build::of(BuildEffect::Dissolve));
        let file = Slide::new(vec![
            words("one", &[comes(1, Whole), leaves(3)]),
            words("two", &[comes(2, Whole)]),
            words("three", &[]),
            by_build,
        ]);
        let whole = Slide { all_at_once: true, ..file.clone() };
        assert_eq!((file.clicks().len(), whole.clicks().len()), (4, 2));
        for (now, was) in [(&whole, &file), (&file, &whole)] {
            for clicks in 0..=was.clicks().len() {
                let to = now.clicks_as_in(was, clicks);
                assert!(to <= now.clicks().len());
                let gone = now.away_at(to).into_iter().find(|at| !was.away_at(clicks).contains(at));
                assert_eq!(gone, None, "after {clicks} clicks, at {to}");
            }
        }
        assert_eq!([0, 1, 2].map(|clicks| file.clicks_as_in(&whole, clicks)), [2, 3, 4]);
        assert_eq!([0, 2, 3, 4].map(|clicks| whole.clicks_as_in(&file, clicks)), [0, 0, 1, 2]);
        assert_eq!(file.clicks_as_in(&file, 3), 3);
        // For a whole presentation: set on the slides with clicks, said only when they are alike.
        let mut song = crate::parse_song_text("Song", "A\n\nB\n\nC\n");
        assert_eq!(song.all_at_once(), None, "no slide has clicks");
        song.groups[0].slides[0] = file;
        song.groups[0].slides[1] = whole;
        assert_eq!(song.all_at_once(), None, "they differ");
        for at_once in [true, false] {
            let set = song.with_all_at_once(at_once);
            assert_eq!(set.all_at_once(), Some(at_once));
            assert!(!set.groups[0].slides[2].all_at_once);
        }
    }

    #[test]
    fn the_words_after_a_click_are_those_that_are_there() {
        use MomentPart::{Nothing, Paragraphs, Whole};
        let left = words("one\n\ntwo\nthree", &[comes(1, Paragraphs(0, 1)), comes(3, Paragraphs(2, 2))]);
        let gone = words("bye", &[Moment { leaves: true, ..comes(3, Whole) }]);
        let slide = Slide::new(vec![left, words("always", &[comes(2, Nothing)]), gone]);
        let said = |slide: &Slide| slide.texts().into_iter().map(|(_, text)| text).collect::<Vec<_>>();
        let after = |clicks| said(&slide.words_in(BuildClock::settled(clicks)));
        // (A paragraph no click brings is there from the start.)
        assert_eq!(after(0), ["three", "always", "bye"]);
        assert_eq!(after(1), ["one\n\nthree", "always", "bye"]);
        assert_eq!(after(2), after(1), "a click that shows nothing");
        assert_eq!(after(3), ["one\n\ntwo\nthree", "always"]);
        let plain = Slide::new(vec![words("one\ntwo\n", &[])]);
        assert!(matches!(plain.words_in(BuildClock::settled(0)), Cow::Borrowed(same) if *same == plain));
        // One that waits after its click isn't there before its time, and the next press brings it first.
        let late = Moment { after: 10.0, seconds: 0.5, ..comes(1, Paragraphs(1, 1)) };
        let slide =
            Slide::new(vec![words("one\ntwo\nthree", &[comes(1, Paragraphs(0, 0)), late, comes(2, Paragraphs(2, 2))])]);
        let at = |step, since_step| BuildClock { step, since_on: Some(f32::MAX), since_step };
        let now = |clock| said(&slide.words_in(clock));
        let next = |clock| slide.words_next(clock).map(|slide| said(&slide));
        assert_eq!((now(at(1, 5.0)), next(at(1, 5.0))), (vec!["one".to_owned()], Some(vec!["two".to_owned()])));
        assert_eq!([now(at(1, 10.0)), now(at(1, 10.2))], [["one\ntwo"]; 2], "on its way");
        assert_eq!(next(at(1, 11.0)), Some(vec!["three".to_owned()]));
        assert_eq!(next(at(2, 0.0)), None);
        assert_eq!(said(&slide.first_words()), ["one\ntwo"]);
        // What comes with the slide is told while the slide is on its way on, what waits then isn't; and
        // the next press brings all of that first.
        let late = Moment { after: 3.0, seconds: 0.5, ..comes(0, Paragraphs(1, 1)) };
        let first = Moment { seconds: 0.5, ..comes(0, Paragraphs(0, 0)) };
        let slide = Slide::new(vec![words("one\ntwo\nthree", &[first, late, comes(1, Paragraphs(2, 2))])]);
        let on = |since_on| BuildClock { step: 0, since_on, since_step: 0.0 };
        for since_on in [None, Some(1.0)] {
            assert_eq!(said(&slide.words_in(on(since_on))), ["one"]);
            assert_eq!(slide.words_next(on(since_on)).map(|slide| said(&slide)), Some(vec!["two".to_owned()]));
        }
        let next = slide.words_next(on(Some(4.0))).map(|slide| said(&slide));
        assert_eq!(next, Some(vec!["three".to_owned()]));
        // A press that brings no words, or only takes some away, says those of the first after it that does;
        // words that come again are new again.
        let again = [comes(1, Whole), Moment { leaves: true, ..comes(3, Whole) }, comes(5, Whole)];
        let slide = Slide::new(vec![words("a", &again), words("", &[comes(2, Whole)]), words("b", &[comes(4, Whole)])]);
        let next = |step| slide.words_next(BuildClock::settled(step)).map(|slide| said(&slide));
        let is = |words: &str| Some(vec![words.to_owned()]);
        assert_eq!([0, 1, 2, 3, 4, 5].map(next), [is("a"), is("b"), is("b"), is("b"), is("a"), None]);
        assert!(plain.words_next(BuildClock::settled(0)).is_none());
        let slide = Slide::new(vec![words("one\n\ntwo\n", &[comes(1, Paragraphs(0, 0)), comes(2, Paragraphs(1, 3))])]);
        let next = slide.words_next(BuildClock::settled(1)).map(|slide| said(&slide));
        assert_eq!(next, is("two"), "not the empty lines around them");
    }

    #[test]
    fn a_moment_waits_moves_and_ends() {
        let slow = Moment { seconds: 1.0, after: 2.0, ..comes(1, MomentPart::Whole) };
        let ground = Moment { part: MomentPart::Ground, ..slow };
        let slide = Slide::new(vec![words("a", &[slow]), words("b", &[ground])]);
        let at = |since_step| slide.built(&Theme::builtin(), BuildClock { step: 1, since_on: Some(9.0), since_step });
        let look = |since| {
            let (built, moving) = at(since);
            (built.objects[0].hidden, built.objects[0].opacity, built.objects[1].fill.map(|fill| fill.a), moving)
        };
        assert_eq!(look(1.9), (true, 1.0, None, true));
        assert_eq!(look(2.5), (false, 0.5, Some(128), true));
        assert_eq!(look(3.0), (false, 1.0, Some(255), false));
        assert_eq!([0, 1, 2].map(|clicks| slide.waits(clicks)), [0.0, 2.0, 0.0]);
        assert_eq!([0, 1, 2].map(|clicks| slide.lasts(clicks)), [0.0, 3.0, 0.0]);
        assert_eq!(slide.changes_after(1), [2.0, 3.0, 2.0, 3.0]);
        let mut by_line = words("a\nb\nc", &[]);
        by_line.build_in = Some(Build { by_paragraph: true, seconds: 2.0, ..Build::of(BuildEffect::Dissolve) });
        assert_eq!(Slide::new(vec![by_line]).lasts(0), 6.0, "each paragraph its two seconds");
        // Away until it starts to come, and there until it is gone.
        let leaving = Slide::new(vec![words("a", &[slow]), words("b", &[Moment { leaves: true, ..slow }])]);
        let away = |since_step| leaving.away_in(BuildClock { step: 1, since_on: Some(9.0), since_step });
        assert_eq!([1.9, 2.0, 2.5, 3.0].map(away), [vec![0], vec![], vec![], vec![1]]);
        let with = Slide::new(vec![words("a", &[Moment { click: 0, ..slow }])]);
        assert!(with.starts_by_itself() && with.click_steps().is_empty());
        let on = |since_on| with.built(&Theme::builtin(), BuildClock { step: 0, since_on, since_step: 0.0 }).0;
        assert!(on(None).objects[0].hidden && !on(Some(9.0)).objects[0].hidden);
    }

    #[test]
    fn moments_are_saved_and_an_object_without_any_says_nothing_of_them() {
        let all =
            [comes(0, MomentPart::Ground), comes(1, MomentPart::Paragraphs(2, 3)), Moment { after: 1.5, ..leaves(2) }];
        let object = words("a", &all);
        let saved = serde_json::to_value(&object).unwrap();
        assert_eq!(saved["moments"][1]["part"], serde_json::json!({"paragraphs": [2, 3]}));
        assert_eq!(serde_json::from_value::<Object>(saved).unwrap(), object);
        assert!(!serde_json::to_string(&words("a", &[])).unwrap().contains("moments"));
        let least: Moment = serde_json::from_str(r#"{"effect": "dissolve"}"#).unwrap();
        assert_eq!(least, Moment { direction: Direction::default(), ..comes(0, MomentPart::Whole) });
        // What a newer version may say is left out, and the object opens.
        let mut newer = serde_json::to_value(&object).unwrap();
        newer["moments"][1]["effect"] = "spin".into();
        newer["moments"][2]["part"] = serde_json::json!({"letters": 3});
        assert_eq!(serde_json::from_value::<Object>(newer.clone()).unwrap().moments, all[..1]);
        newer["moments"] = "later".into();
        assert!(serde_json::from_value::<Object>(newer).unwrap().moments.is_empty());
    }
}
