//! What a slide's animation does, press by press, as the file says it: what comes, goes or changes,
//! at which press and how long after it; and its moments on the objects the shapes became
//! ([`SlideCx::follow_clicks`]).
//!
//! In the file each press is a step of the slide's main sequence. In a step lie groups, which wait as
//! long as what is before them takes, so "after the previous" is worked out there already; and in the
//! groups the effects, each with a wait of its own.

use roxmltree::NodeId;
use sp_model::{BuildEffect, Direction, Moment, MomentPart};

use super::*;

/// The most effects read on one slide, far more than any real one has.
const MOST_EFFECTS: usize = 2_000;
/// The longest wait or effect, in seconds: longer than any service.
const LONGEST: f64 = 86_400.0;

/// What an effect does to its thing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Does {
    Comes,
    Leaves,
    /// Moves it to where its path ends ([`Effect::path`]).
    Moves,
    /// Changes its size, colour or turn, or moves it in a way we don't follow.
    Changes,
    /// Turns it all the way round, so that it ends as it began.
    TurnsRound,
    /// Starts a film or a sound.
    Starts,
    /// Pauses or stops one.
    Halts,
}

/// What of the thing it does that to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Part {
    Whole,
    /// The box without its words.
    Ground,
    /// From this paragraph to that one, counted from 0 as the file has them.
    Paragraphs([u32; 2]),
    /// A part of a chart or a diagram, or some of the letters.
    Piece,
}

/// One effect on one thing.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Effect<'a> {
    /// The id the shape has in the file.
    pub shape: &'a str,
    pub part: Part,
    pub does: Does,
    /// The press it goes with, from 1; 0 goes with the slide.
    pub click: usize,
    /// Seconds from that press until it begins, and how long it takes.
    pub after: f64,
    pub seconds: f64,
    /// Which of the program's effects it is, and which form of that one.
    pub preset: [u32; 2],
    /// It goes round, or there and back.
    pub repeats: bool,
    /// Where it moves its thing.
    pub path: Option<Path>,
}

/// Where a move starts and ends: how far to the right and down from the thing's own place, as shares of the slide.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Path {
    pub from: [f64; 2],
    pub to: [f64; 2],
    /// It goes there in a straight line, and nothing is fastened to what it moves.
    pub plain: bool,
}

/// All that a slide's animation does.
#[derive(Debug, Default)]
pub(super) struct Clicks<'a> {
    /// How many presses the slide takes before the next one comes, also those that change nothing.
    pub presses: usize,
    /// In the file's order, which is the order of the presses.
    pub effects: Vec<Effect<'a>>,
    /// What is done at a click on a thing on the slide, at no press of its order.
    pub by_things: Vec<(&'a str, Does)>,
    /// There was more than is read.
    pub cut_short: bool,
}

/// Where in the timing a node lies.
#[derive(Clone, Copy)]
enum Within {
    /// In none of the sequences.
    Show,
    /// In the main one: each time in it is a step.
    Main,
    /// In a step, so many seconds after the press.
    Step(usize, f64),
    /// In one that a click on a thing begins.
    Thing,
}

/// The conditions a time waits for.
fn waits<'a, 'b>(time: Node<'a, 'b>) -> impl Iterator<Item = Node<'a, 'b>> {
    child(time, "stCondLst").into_iter().flat_map(|list| children(list, "cond"))
}

/// A number of milliseconds as seconds.
fn seconds(node: Node, name: &str) -> Option<f64> {
    num(node, name).map(|thousandths| (thousandths / 1000.0).clamp(0.0, LONGEST))
}

/// How long a time waits before it begins. (What waits for a press or for an event says no number.)
fn wait_of(time: Node) -> f64 {
    waits(time).find_map(|cond| seconds(cond, "delay")).unwrap_or(0.0)
}

/// What the slide's animation does; `None` for a slide without any.
pub(super) fn clicks<'a>(slide: &'a Document<'_>) -> Option<Clicks<'a>> {
    let timing = slide.descendants().find(|n| is(*n, "timing"))?;
    let mut found = Clicks::default();
    let mut todo = vec![(timing, Within::Show)];
    while let Some((node, mut within)) = todo.pop() {
        if is(node, "cTn") {
            if node.attribute("presetClass").is_some() {
                found.read(node, within);
                if found.cut_short {
                    break;
                }
                continue;
            }
            within = match (node.attribute("nodeType"), within) {
                (Some("mainSeq"), _) => Within::Main,
                (Some("interactiveSeq"), _) => Within::Thing,
                (_, Within::Main) => {
                    // (The step that begins with the slide is written as one for a press too.)
                    let with_slide = waits(node).any(|cond| cond.attribute("evt") == Some("onBegin"));
                    let pressed = waits(node).any(|cond| cond.attribute("delay") == Some("indefinite"));
                    found.presses += usize::from(pressed && !with_slide);
                    Within::Step(if with_slide { 0 } else { found.presses }, wait_of(node))
                }
                (_, Within::Step(click, after)) => Within::Step(click, (after + wait_of(node)).min(LONGEST)),
                (_, within) => within,
            };
        }
        // (The first of them has to be the next one.)
        todo.extend(node.children().filter(Node::is_element).rev().map(|inside| (inside, within)));
    }
    if found.effects.iter().any(|effect| effect.does == Does::Moves) {
        // (Something that also changes its size, say, is left where it is: whole, it would lie elsewhere.)
        let changed: HashSet<&str> =
            found.effects.iter().filter(|effect| effect.does == Does::Changes).map(|effect| effect.shape).collect();
        let stays = |effect: &&mut Effect| effect.does == Does::Moves && changed.contains(effect.shape);
        for effect in found.effects.iter_mut().filter(stays) {
            (effect.does, effect.path) = (Does::Changes, None);
        }
        let fastened = fastened(slide);
        for effect in found.effects.iter_mut().filter(|effect| fastened.contains(effect.shape)) {
            effect.path.iter_mut().for_each(|path| path.plain = false);
        }
    }
    // (What goes at the press after the last one never does: that press brings the next slide.)
    found.effects.retain(|effect| effect.click <= found.presses);
    Some(found)
}

impl<'a> Clicks<'a> {
    /// Reads one effect, with all it is made of.
    fn read(&mut self, effect: Node<'a, '_>, within: Within) {
        let does = match effect.attribute("presetClass") {
            Some("entr") => Does::Comes,
            Some("exit") => Does::Leaves,
            Some("path") if path_of(effect).is_some() => Does::Moves,
            Some("emph") if turns_round(effect) => Does::TurnsRound,
            Some("emph" | "path") => Does::Changes,
            Some("mediacall" | "verb") if effect.descendants().any(videos::starts_a_video) => Does::Starts,
            Some("mediacall" | "verb") => Does::Halts,
            _ => return,
        };
        let made_of = || child(effect, "childTnLst").into_iter().flat_map(|list| list.descendants());
        // (A thing is shown or hidden by a step that takes a thousandth of a second.)
        let takes = made_of()
            .filter(|n| is(*n, "cTn"))
            .filter_map(|time| Some((seconds(time, "dur").filter(|long| *long > 0.001)?, wait_of(time))))
            .fold(0.0, |most: f64, (long, wait)| most.max(long + wait));
        let mut seen = HashSet::new();
        let targets = made_of().filter(|n| is(*n, "spTgt")).filter_map(|target| {
            let shape = target.attribute("spid").filter(|id| id.len() <= LONGEST_ID)?;
            Some((shape, part_of(target)))
        });
        let targets: Vec<_> = targets.filter(|target| seen.insert(*target)).take(MOST_EFFECTS + 1).collect();
        let Within::Step(click, before) = within else {
            self.cut_short |= self.by_things.len() + targets.len() > MOST_EFFECTS;
            let room = MOST_EFFECTS - self.by_things.len();
            self.by_things.extend(targets.into_iter().take(room).map(|(shape, _)| (shape, does)));
            return;
        };
        let after = (before + wait_of(effect)).min(LONGEST);
        let number = |name| num(effect, name).filter(|number| *number >= 0.0).map_or(0, |number| number as u32);
        let repeats = !matches!(effect.attribute("repeatCount"), None | Some("1000"))
            || effect.has_attribute("repeatDur")
            || flag(effect, "autoRev") == Some(true);
        let path = path_of(effect).filter(|_| does == Does::Moves);
        let gone = matches!(does, Does::Comes | Does::Moves | Does::TurnsRound).then(|| gone_after(effect)).flatten();
        for (shape, part) in targets {
            if self.effects.len() >= MOST_EFFECTS {
                self.cut_short = true;
                return;
            }
            let preset = [number("presetID"), number("presetSubtype")];
            // (Single paragraphs, or parts of a chart, can't go to another place here.)
            let does = if does == Does::Moves && part != Part::Whole { Does::Changes } else { does };
            let made = Effect { shape, part, does, click, after, seconds: takes, preset, repeats, path };
            let away =
                Effect { does: Does::Leaves, seconds: 0.0, preset: [1, 0], repeats: false, path: None, ..made.clone() };
            self.effects.push(made);
            match gone {
                Some(Gone::AtTheEnd) => self.effects.push(Effect { after: (after + takes).min(LONGEST), ..away }),
                Some(Gone::AtTheNextPress) => self.effects.push(Effect { click: click + 1, after: 0.0, ..away }),
                None => {}
            }
        }
    }
}

/// The longest path that is read, far longer than any drawn by hand.
const LONGEST_PATH: usize = 100_000;
/// How far a path may stray from the straight line, as a share of the slide.
const STRAIGHT: f64 = 0.005;

/// Whether a time runs once, forward, without a wait of its own, and leaves things as they are at its end.
fn runs_once_and_holds(time: Node) -> bool {
    matches!(time.attribute("fill"), Some("hold" | "freeze"))
        && matches!(time.attribute("repeatCount"), None | Some("1000"))
        && !time.has_attribute("repeatDur")
        && flag(time, "autoRev") != Some(true)
        && matches!(time.attribute("spd"), None | Some("100000" | BACKWARDS))
}

/// The speed of an effect that goes from its end to its beginning.
const BACKWARDS: &str = "-100000";

/// The one thing an effect does, when it is one of this name.
fn only<'a, 'b>(effect: Node<'a, 'b>, name: &str) -> Option<Node<'a, 'b>> {
    let mut does = child(effect, "childTnLst")?.children().filter(Node::is_element);
    does.next().filter(|first| is(*first, name) && does.next().is_none())
}

/// The path of an effect that does nothing but move its thing, once, and leaves it there.
fn path_of(effect: Node) -> Option<Path> {
    let moves = only(effect, "animMotion").filter(|_| runs_once_and_holds(effect) && ends_known(effect))?;
    let own = child(child(moves, "cBhvr")?, "cTn").filter(|time| runs_once_and_holds(*time) && wait_of(*time) == 0.0);
    let by_numbers = ["by", "from", "to"].iter().any(|name| child(moves, name).is_some());
    if own.is_none()
        || by_numbers
        || moves.attribute("origin").is_some_and(|origin| origin != "layout")
        || num(moves, "rAng").is_some_and(|turned| turned != 0.0)
    {
        return None;
    }
    let (points, to) = points_of(moves.attribute("path").filter(|path| path.len() <= LONGEST_PATH)?)?;
    let from = *points.first()?;
    let way = [to[0] - from[0], to[1] - from[1]];
    let long = way[0].hypot(way[1]);
    let near = |point: &[f64; 2]| {
        let off = [point[0] - from[0], point[1] - from[1]];
        let along = if long > 0.0 { (off[0] * way[0] + off[1] * way[1]) / (long * long) } else { 0.0 }.clamp(0.0, 1.0);
        (off[0] - way[0] * along).hypot(off[1] - way[1] * along) <= STRAIGHT
    };
    let plain = points.iter().all(near);
    let times = [effect.attribute("spd"), own?.attribute("spd")];
    let back = times.iter().filter(|spd| **spd == Some(BACKWARDS)).count() == 1;
    Some(if back { Path { from: to, to: from, plain } } else { Path { from, to, plain } })
}

/// The points a path goes by (of a curve, those that bend it too), and where it ends. `None` for one we
/// can't read.
fn points_of(path: &str) -> Option<(Vec<[f64; 2]>, [f64; 2])> {
    // (An E is the end of the path only by itself: in a number it is its power of ten.)
    let mut spaced = String::new();
    for c in path.chars() {
        let letter = "MLCZmlcz".contains(c);
        spaced.extend([letter.then_some(' '), Some(c), letter.then_some(' ')].into_iter().flatten());
    }
    let mut words = spaced.split(|c: char| c.is_whitespace() || c == ',').filter(|word| !word.is_empty()).peekable();
    let (mut points, mut at, mut first) = (Vec::new(), [0.0; 2], [0.0; 2]);
    let mut step = "";
    while let Some(word) = words.peek().copied() {
        // (Numbers without a letter before them go on with the last one.)
        if word.len() == 1 && word.chars().all(|c| c.is_ascii_alphabetic()) {
            step = words.next()?;
            match step {
                "Z" | "z" => {
                    at = first;
                    points.push(at);
                    continue;
                }
                "E" | "e" => break,
                _ => {}
            }
        }
        let from = if step.chars().all(|c| c.is_ascii_lowercase()) { at } else { [0.0; 2] };
        let pairs = match step {
            "M" | "m" | "L" | "l" => 1,
            "C" | "c" => 3,
            _ => return None,
        };
        for _ in 0..pairs {
            let mut number = || words.next()?.parse::<f64>().ok().filter(|number| number.abs() <= 100.0);
            at = [from[0] + number()?, from[1] + number()?];
            points.push(at);
        }
        if matches!(step, "M" | "m") {
            first = at;
        }
    }
    (points.len() > 1).then_some((points, at))
}

/// Whether an effect only turns its thing, all the way round.
fn turns_round(effect: Node) -> bool {
    let whole = |turns: Node| {
        let own = child(turns, "cBhvr").and_then(|own| child(own, "cTn"));
        num(turns, "by").is_some_and(|by| by != 0.0 && by % 21_600_000.0 == 0.0) && own.is_some_and(runs_once_and_holds)
    };
    only(effect, "animRot").is_some_and(whole) && runs_once_and_holds(effect) && ends_known(effect)
}

/// Whether nothing is done to the thing after an effect, or only what we follow: it is hidden.
fn ends_known(effect: Node) -> bool {
    child(effect, "subTnLst").is_none() || gone_after(effect).is_some()
}

/// The shapes on a slide that a line is fastened to, and the groups they are in.
fn fastened<'a>(slide: &'a Document<'_>) -> HashSet<&'a str> {
    let ends = slide.descendants().filter(|node| is(*node, "stCxn") || is(*node, "endCxn"));
    let held: HashSet<&str> = ends.filter_map(|end| end.attribute("id")).collect();
    let mut all = HashSet::new();
    if held.is_empty() {
        return all;
    }
    // (What has an id, by the element it is of. All of it is gone through once, however it is nested.)
    let named = slide.descendants().filter(|node| is(*node, "cNvPr"));
    let ids: HashMap<NodeId, &str> =
        named.filter_map(|name| Some((name.parent()?.parent()?.id(), name.attribute("id")?))).collect();
    let mut seen = HashSet::new();
    for shape in ids.iter().filter(|(_, id)| held.contains(**id)).filter_map(|(shape, _)| slide.get_node(*shape)) {
        for around in shape.ancestors().take_while(|around| seen.insert(around.id())) {
            all.extend(ids.get(&around.id()).copied());
        }
    }
    all
}

/// What of the shape a target names.
fn part_of(target: Node) -> Part {
    let Some(inside) = target.children().find(Node::is_element) else { return Part::Whole };
    if is(inside, "bg") {
        return Part::Ground;
    }
    let range = child(inside, "pRg").filter(|_| is(inside, "txEl"));
    let end = |name| range.and_then(|range| range.attribute(name)?.trim().parse::<u32>().ok());
    match (end("st"), end("end")) {
        (Some(from), Some(to)) => Part::Paragraphs([from.min(to), from.max(to)]),
        _ => Part::Piece,
    }
}

/// When something that came is hidden again by its own effect.
#[derive(Clone, Copy)]
enum Gone {
    AtTheEnd,
    AtTheNextPress,
}

fn gone_after(effect: Node) -> Option<Gone> {
    let after = child(effect, "subTnLst")?;
    let hides = after.children().filter(|n| is(*n, "set")).find(|set| {
        let seen = set.descendants().any(|n| is(n, "attrName") && n.text() == Some("style.visibility"));
        seen && set.descendants().any(|n| is(n, "strVal") && n.attribute("val") == Some("hidden"))
    })?;
    let time = hides.descendants().find(|n| is(*n, "cTn"))?;
    Some(if time.attribute("masterRel") == Some("nextClick") { Gone::AtTheNextPress } else { Gone::AtTheEnd })
}

impl Effect<'_> {
    /// The one of ours that is most like it, the side it comes from or goes to, and how long it takes.
    pub(super) fn ours(&self) -> (BuildEffect, Direction, f64) {
        let [effect, form] = self.preset;
        match effect {
            // (Two sides at once are a corner: the upright one is taken.)
            2 => {
                let side = match form {
                    _ if form & 1 != 0 => Direction::FromTop,
                    _ if form & 4 != 0 => Direction::FromBottom,
                    _ if form & 2 != 0 => Direction::FromRight,
                    _ if form & 8 != 0 => Direction::FromLeft,
                    _ => Direction::FromBottom,
                };
                (BuildEffect::Fly, side, self.seconds)
            }
            23 | 53 => (BuildEffect::Zoom, Direction::default(), self.seconds),
            // (1 is there at once, and has no length.)
            _ => (BuildEffect::Dissolve, Direction::default(), self.seconds),
        }
    }
}

/// Whether the slide gives way to the next one by itself, after a time. (A transition of a newer kind is
/// in the file in two forms, each with the time.)
pub(super) fn goes_on_by_time(slide: &Document) -> bool {
    slide.descendants().any(|n| is(n, "transition") && n.attribute("advTm").is_some())
}

/// The id a shape has in the file, which its animation names it by.
pub(super) fn id_of<'a>(shape: Node<'a, '_>) -> Option<&'a str> {
    // (A newer chart or an equation has two forms, of which the first says what it is.)
    let shape =
        if is(shape, "AlternateContent") { child(shape, "Choice")?.children().find(Node::is_element)? } else { shape };
    let named = shape.children().filter(Node::is_element).find_map(|inside| child(inside, "cNvPr"))?;
    named.attribute("id").filter(|id| id.len() <= LONGEST_ID)
}

/// Where each paragraph of the file is among those of a text object, whose lines are of these.
pub(super) fn paragraphs_here(text: &Object, line_of: &[usize]) -> Vec<Option<[u16; 2]>> {
    let mut here: Vec<Option<[u16; 2]>> = Vec::new();
    let mut at = 0;
    for (line, there) in line_of.iter().enumerate() {
        at += u16::from(line > 0 && !text.paragraphs().get(line).is_some_and(|own| own.continued));
        if at == u16::MAX {
            break;
        }
        if here.len() <= *there {
            here.resize(there + 1, None);
        }
        let first = here[*there].map_or(at, |[first, _]| first);
        here[*there] = Some([first, at]);
    }
    here
}

/// The most moments on one slide and on one object, far more than any real one has. (A group's are on
/// each of the objects in it.)
const MOST_MOMENTS: usize = 20_000;
const MOST_OF_ONE: usize = 500;

impl SlideCx<'_, '_> {
    /// Gives the objects the moments the slide's animation has for the shapes they are of. A slide with
    /// something in it that isn't followed is marked, and that is there from the start.
    pub(super) fn follow_clicks(&mut self) {
        let Some(clicks) = self.clicks.take() else { return };
        let mut made: HashMap<&str, Vec<std::ops::Range<usize>>> = HashMap::new();
        for (id, objects) in self.made.iter().filter(|(_, objects)| !objects.is_empty()) {
            made.entry(id).or_default().push(objects.clone());
        }
        let mut moments: HashMap<usize, Vec<Moment>> = HashMap::new();
        let mut all_followed = !clicks.cut_short
            && !clicks
                .by_things
                .iter()
                .any(|(id, does)| matches!(does, Does::Comes | Does::Leaves) && made.contains_key(id));
        let mut changed = false;
        // (A film that has its place in the order is there from when it starts, over its still picture.)
        let starts: HashSet<&str> =
            clicks.effects.iter().filter(|effect| effect.does == Does::Starts).map(|effect| effect.shape).collect();
        let mut count = 0;
        let (kept, gone) = self.words_over_the_edge(&clicks, &made);
        let films_alone = self.video_clicks.values().any(|alone| *alone);
        for (number, effect) in clicks.effects.iter().enumerate().filter(|_| !clicks.cut_short) {
            let Some(objects) = made.get(effect.shape) else { continue };
            // (Beside a film's own clicks nothing that is hidden after its turn would be.)
            changed |= films_alone && effect.does == Does::TurnsRound;
            if effect.does == Does::Moves && (films_alone || kept.contains(effect.shape)) {
                changed = true;
                continue;
            }
            changed |= matches!(effect.does, Does::Changes | Does::Halts)
                || (effect.repeats && effect.does != Does::Starts)
                || effect.path.is_some_and(|path| !path.plain);
            if matches!(effect.does, Does::Changes | Does::Halts | Does::TurnsRound) {
                continue;
            }
            // (Nor are the words of what didn't become a text object, such as a chart's.)
            let has_lines = || objects.iter().cloned().flatten().any(|at| self.paragraphs.contains_key(&at));
            all_followed &= match effect.part {
                Part::Whole | Part::Ground => true,
                Part::Paragraphs(_) => has_lines(),
                Part::Piece => false,
            };
            for at in objects.iter().cloned().flatten() {
                let object = &self.objects[at];
                let film = object.build_in.is_some() && starts.contains(effect.shape);
                let wanted = match effect.does {
                    Does::Comes => !film,
                    Does::Starts => film,
                    _ => true,
                };
                let Some(part) = self.part_here(at, effect.part).filter(|_| wanted) else { continue };
                count += 1;
                let of_this = moments.entry(at).or_default();
                if count > MOST_MOMENTS || of_this.len() >= MOST_OF_ONE {
                    self.flag(t("notices.pptx.animated", "what comes and goes by animation shows all at once"));
                    return;
                }
                let own = self.geometry.slide();
                let place = |[right, down]: [f64; 2]| (right as f32 * own.w, down as f32 * own.h);
                let goes = effect.path.map(|path| MomentPart::Moves { from: place(path.from), to: place(path.to) });
                let part = goes.unwrap_or(part);
                let (look, direction, seconds) = match effect.does {
                    Does::Moves => (BuildEffect::Dissolve, Direction::default(), effect.seconds),
                    Does::Starts => (BuildEffect::Dissolve, Direction::default(), 0.0),
                    _ => effect.ours(),
                };
                let moment = Moment {
                    click: u16::try_from(effect.click).unwrap_or(u16::MAX),
                    leaves: effect.does == Does::Leaves,
                    part,
                    effect: look,
                    direction,
                    seconds: seconds as f32,
                    after: effect.after as f32,
                };
                of_this.push(moment);
                if gone.contains(&number) {
                    let after = moment.after + moment.seconds;
                    of_this.push(Moment { leaves: true, part: MomentPart::Whole, seconds: 0.0, after, ..moment });
                }
                if goes.is_some() && moment.click > 0 {
                    // (For versions that don't know moves: it is a click there too.)
                    of_this.push(Moment { part: MomentPart::Nothing, seconds: 0.0, after: 0.0, ..moment });
                }
            }
        }
        // (Films alone on their slide keep their own clicks, which older versions know too.)
        if !films_alone {
            for (at, moments) in moments {
                let object = &mut self.objects[at];
                if moments.iter().any(Moment::shows_or_hides) {
                    object.build_in = None;
                }
                object.moments = moments;
            }
            if !clicks.cut_short {
                self.keep_empty_presses(&clicks, &made);
            }
        }
        if !all_followed {
            self.flag(t("notices.pptx.animated", "what comes and goes by animation shows all at once"));
        }
        if changed {
            self.flag(t("notices.pptx.animated_change", "a move or a change by animation was left out"));
        }
    }

    /// Where the file's slide is smaller than ours, words that move over its edge would show beside it, as
    /// words aren't cut there. The shapes whose moves are left out for that; and the effects, by their
    /// number, that take their words off the slide for good: those are gone at the end of the way.
    fn words_over_the_edge<'a>(
        &self,
        clicks: &Clicks<'a>,
        made: &HashMap<&str, Vec<std::ops::Range<usize>>>,
    ) -> (HashSet<&'a str>, HashSet<usize>) {
        let (mut kept, mut gone) = (HashSet::new(), HashSet::new());
        let edge = self.geometry.slide();
        if edge.x < 0.5 && edge.y < 0.5 {
            return (kept, gone);
        }
        // (The last by its time, and of two at once the later one in the file.)
        let when = |at: usize| (clicks.effects[at].click, clicks.effects[at].after);
        let mut last: HashMap<&str, usize> = HashMap::new();
        for (number, effect) in clicks.effects.iter().enumerate() {
            let known = last.entry(effect.shape).or_insert(number);
            if when(*known) <= when(number) {
                *known = number;
            }
        }
        // (The place each object takes as it is turned, and whether it has words.)
        let place = |object: &Object| {
            let own = object.frame?;
            let (down, across) = object.rotation.to_radians().sin_cos();
            let (w, h) = (own.w * across.abs() + own.h * down.abs(), own.w * down.abs() + own.h * across.abs());
            let turned = SlideRect { x: own.x + (own.w - w) / 2.0, y: own.y + (own.h - h) / 2.0, w, h };
            let words = matches!(&object.kind, ObjectKind::Text { text, .. } if !text.trim().is_empty());
            Some((turned, words))
        };
        let places: Vec<_> = self.objects.iter().map(place).collect();
        // (How far a box at this place is over the edge, and whether all of it is.)
        let over = |frame: SlideRect, [right, down]: [f64; 2]| {
            let (x, y) = (frame.x + right as f32 * edge.w, frame.y + down as f32 * edge.h);
            let sides = [edge.x - x, x + frame.w - edge.x - edge.w, edge.y - y, y + frame.h - edge.y - edge.h];
            let off = sides[0].max(sides[1]) >= frame.w || sides[2].max(sides[3]) >= frame.h;
            (sides.into_iter().fold(0.0, f32::max), off)
        };
        for (number, effect) in clicks.effects.iter().enumerate() {
            let (Some(path), Some(objects)) = (effect.path, made.get(effect.shape)) else { continue };
            let places = objects.iter().cloned().flatten().filter_map(|at| *places.get(at)?);
            for (frame, _) in places.filter(|(_, words)| *words) {
                let most = over(frame, [0.0; 2]).0 + 0.5;
                let (to, off) = over(frame, path.to);
                if over(frame, path.from).0 > most || (to > most && !(off && last.get(effect.shape) == Some(&number))) {
                    kept.insert(effect.shape);
                } else if to > most {
                    gone.insert(number);
                }
            }
        }
        // (One of a group's words may be off the slide while others are still on it.)
        for number in gone.clone() {
            let effect = &clicks.effects[number];
            let on = |(frame, _): (SlideRect, bool)| effect.path.is_some_and(|path| !over(frame, path.to).1);
            if made[effect.shape].iter().cloned().flatten().filter_map(|at| *places.get(at)?).any(on) {
                kept.insert(effect.shape);
            }
        }
        (kept, gone)
    }

    /// A press that shows nothing here is one all the same, as in the file: what it is for there has it,
    /// or the slide's first object where that didn't come in.
    fn keep_empty_presses(&mut self, clicks: &Clicks, made: &HashMap<&str, Vec<std::ops::Range<usize>>>) {
        let used: HashSet<u16> =
            self.objects.iter().flat_map(|object| &object.moments).map(|moment| moment.click).collect();
        let mut meant: HashMap<usize, usize> = HashMap::new();
        for effect in &clicks.effects {
            if let Some(at) = made.get(effect.shape).and_then(|objects| objects.first()).map(|first| first.start) {
                meant.entry(effect.click).or_insert(at);
            }
        }
        let empty = (1..=clicks.presses).filter_map(|press| Some((press, u16::try_from(press).ok()?)));
        for (press, click) in empty.filter(|(_, click)| !used.contains(click)).take(MOST_OF_ONE) {
            let Some(object) = self.objects.get_mut(meant.get(&press).copied().unwrap_or(0)) else { return };
            object.moments.push(Moment {
                click,
                leaves: false,
                part: MomentPart::Nothing,
                effect: BuildEffect::Dissolve,
                direction: Direction::default(),
                seconds: 0.0,
                after: 0.0,
            });
        }
    }

    /// What of this object is meant by a part of its shape; `None` where it has none of that. A shape
    /// may have become its form and a text object with its words, or one text object with both.
    fn part_here(&self, at: usize, part: Part) -> Option<MomentPart> {
        let object = &self.objects[at];
        let words = matches!(object.kind, ObjectKind::Text { .. });
        match part {
            Part::Whole => Some(MomentPart::Whole),
            Part::Ground if !words => Some(MomentPart::Whole),
            // (A box without a look of its own has none: that press shows nothing.)
            Part::Ground => (object.fill.is_some() || object.gradient.is_some() || object.stroke.is_some())
                .then_some(MomentPart::Ground),
            Part::Paragraphs([from, to]) => {
                let here = self.paragraphs.get(&at).filter(|_| words)?;
                let to = (to as usize + 1).min(here.len());
                let mut named = here.get(from as usize..to)?.iter().flatten();
                let [first, last] = *named.next()?;
                Some(MomentPart::Paragraphs(first, named.next_back().map_or(last, |[_, last]| *last)))
            }
            Part::Piece => None,
        }
    }
}

#[cfg(test)]
mod tests;
