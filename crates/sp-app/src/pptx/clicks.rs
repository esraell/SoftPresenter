//! What a slide's animation does, press by press, as the file says it: what comes, goes or changes,
//! at which press and how long after it; and its moments on the objects the shapes became
//! ([`SlideCx::follow_clicks`]).
//!
//! In the file each press is a step of the slide's main sequence. In a step lie groups, which wait as
//! long as what is before them takes, so "after the previous" is worked out there already; and in the
//! groups the effects, each with a wait of its own.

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
    /// Moves it, or changes its size, colour or turn.
    Changes,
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
        let gone = (does == Does::Comes).then(|| gone_after(effect)).flatten();
        for (shape, part) in targets {
            if self.effects.len() >= MOST_EFFECTS {
                self.cut_short = true;
                return;
            }
            let preset = [number("presetID"), number("presetSubtype")];
            let made = Effect { shape, part, does, click, after, seconds: takes, preset, repeats };
            let away = Effect { does: Does::Leaves, seconds: 0.0, preset: [1, 0], repeats: false, ..made.clone() };
            self.effects.push(made);
            match gone {
                Some(Gone::AtTheEnd) => self.effects.push(Effect { after: (after + takes).min(LONGEST), ..away }),
                Some(Gone::AtTheNextPress) => self.effects.push(Effect { click: click + 1, after: 0.0, ..away }),
                None => {}
            }
        }
    }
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
        for effect in clicks.effects.iter().filter(|_| !clicks.cut_short) {
            let Some(objects) = made.get(effect.shape) else { continue };
            changed |=
                matches!(effect.does, Does::Changes | Does::Halts) || (effect.repeats && effect.does != Does::Starts);
            if matches!(effect.does, Does::Changes | Does::Halts) {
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
                let (look, direction, seconds) = match effect.does {
                    Does::Starts => (BuildEffect::Dissolve, Direction::default(), 0.0),
                    _ => effect.ours(),
                };
                of_this.push(Moment {
                    click: u16::try_from(effect.click).unwrap_or(u16::MAX),
                    leaves: effect.does == Does::Leaves,
                    part,
                    effect: look,
                    direction,
                    seconds: seconds as f32,
                    after: effect.after as f32,
                });
            }
        }
        // (Films alone on their slide keep their own clicks, which older versions know too.)
        if !self.video_clicks.values().any(|alone| *alone) {
            for (at, moments) in moments {
                let object = &mut self.objects[at];
                (object.moments, object.build_in) = (moments, None);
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
