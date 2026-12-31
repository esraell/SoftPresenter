// How a layout's parts are worked out here (which shapes a rule is about, what fits a row, rows or a
// circle) was written with LibreOffice's oox/source/drawingml/diagram/ (diagramlayoutatoms.cxx,
// layoutatomvisitors.cxx) at hand, which is under the Mozilla Public License, v. 2.0
// (http://mozilla.org/MPL/2.0/). See NOTICE.md.

//! Lays a diagram out as its own layout part says, when the file has no drawing of it.
//!
//! The file still holds which shapes the diagram has, in what order, and which words are in each (its
//! "pres" points). The layout part says of each by its name how the shapes in it are placed (in a row,
//! in rows, on a circle, each where it is told) and how large they are against each other. What is laid
//! out is written as the drawing the file could have held, and read as one is.
//!
//! The layout is a file somebody else made: how deep it goes, how many shapes and how many steps and
//! rounds of measuring are bounded, and what doesn't come out right is not laid out (there is
//! then no drawing, and the points come in boxes).

mod tree;

use super::colours::PartColours;
use super::*;

/// The most shapes, how deep they and the layout's parts may nest, and the most steps in all.
const MOST_SHAPES: usize = 400;
const MOST_NESTED: usize = 40;
const MOST_STEPS: usize = 1_000_000;
/// How many steps go by before it is asked again whether the reading is to stop.
const STEPS_BETWEEN: usize = 4096;
/// What each of a shape's rules counts as: they are copied for it, and followed more than once.
const RULE_STEPS: usize = 10;
/// The most attributes an element of a layout has, and how long they are: they are read again and again.
const MOST_ATTRIBUTES: usize = 40;
const LONGEST_ATTRIBUTE: usize = 1_000;
/// The most times the whole is laid out again with smaller letters.
const MOST_ROUNDS: usize = 60;
/// The largest letters a diagram has, in points, and the smallest we show.
const LARGEST: f64 = 65.0;
const SMALLEST: f64 = 5.0;
/// Millimetres, the layout's unit, in EMU.
const MM: f64 = 36_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Doc,
    Node,
    Assistant,
    Before,
    After,
    Shape,
}

/// A point of the data.
struct Point<'a> {
    kind: Kind,
    node: Node<'a, 'a>,
    /// What is set for it, and whether that is a size of its letters.
    set: Option<Node<'a, 'a>>,
    sized: bool,
    /// Its words, when it has any, and how many bytes they may be when they are written.
    words: Option<Node<'a, 'a>>,
    long: usize,
    /// The points under it, in order, and the one it is under, with its place there.
    under: Vec<usize>,
    above: Option<usize>,
    place: usize,
    /// The points of the ways to it from the one above, and to the next beside it.
    before: Option<usize>,
    after: Option<usize>,
}

/// The data's points and how they hang together.
struct Points<'a> {
    all: Vec<Point<'a>>,
    root: usize,
    /// Of a shape's point: the shapes in it, the point it stands for, and those whose words it shows.
    inside: HashMap<usize, Vec<usize>>,
    stands_for: HashMap<usize, usize>,
    shows: HashMap<usize, Vec<usize>>,
    /// The place of each point in reading order.
    order: HashMap<usize, usize>,
    /// The steps so far, and the most there may be.
    steps: &'a Cell<usize>,
    most: usize,
    counts: &'a Counts<'a>,
}

impl<'a> Points<'a> {
    fn read(data: &'a Document<'a>, steps: &'a Cell<usize>, most: usize, counts: &'a Counts<'a>) -> Option<Points<'a>> {
        let list = |name| children(data.root_element(), name);
        let mut all = Vec::new();
        let mut by_id: HashMap<&str, usize> = HashMap::new();
        for node in list("ptLst").flat_map(|list| children(list, "pt")) {
            let kind = match node.attribute("type").unwrap_or("node") {
                "doc" => Kind::Doc,
                "node" => Kind::Node,
                "asst" => Kind::Assistant,
                "parTrans" => Kind::Before,
                "sibTrans" => Kind::After,
                "pres" => Kind::Shape,
                _ => continue,
            };
            by_id.insert(node.attribute("modelId")?, all.len());
            let set = child(node, "prSet");
            let words = child(node, "t").filter(|words| kind != Kind::Shape && has_letters(*words));
            all.push(Point {
                kind,
                node,
                set,
                sized: set.and_then(|set| flag(set, "custT")) == Some(true),
                words,
                long: words.map_or(0, written),
                under: vec![],
                above: None,
                place: 0,
                before: None,
                after: None,
            });
        }
        let root = all.iter().position(|point| point.kind == Kind::Doc)?;
        let mut links: Vec<(f64, Node)> = list("cxnLst")
            .flat_map(|list| children(list, "cxn"))
            .map(|link| (num(link, "srcOrd").unwrap_or(0.0), link))
            .collect();
        links.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut inside: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut shows: HashMap<usize, Vec<usize>> = HashMap::new();
        // (Each point's words are in a shape once, however often the file says so.)
        let mut said: HashSet<(usize, usize)> = HashSet::new();
        for (_, link) in links {
            let point = |name| link.attribute(name).and_then(|id| by_id.get(id)).copied();
            let (Some(from), Some(to)) = (point("srcId"), point("destId")) else { continue };
            match link.attribute("type").unwrap_or("parOf") {
                "parOf" if all[to].above.is_none() && to != root && to != from => {
                    let (before, after) = (point("parTransId"), point("sibTransId"));
                    all[to].place = all[from].under.len();
                    all[from].under.push(to);
                    (all[to].above, all[to].before, all[to].after) = (Some(from), before, after);
                    for way in [before, after].into_iter().flatten() {
                        all[way].above = Some(from);
                    }
                }
                "presParOf" => inside.entry(from).or_default().push(to),
                "presOf" if said.insert((from, to)) => shows.entry(to).or_default().push(from),
                _ => {}
            }
        }
        let stands_for = all
            .iter()
            .enumerate()
            .filter(|(_, point)| point.kind == Kind::Shape)
            .filter_map(|(at, point)| {
                let id = point.set?.attribute("presAssocID")?;
                Some((at, *by_id.get(id)?))
            })
            .collect();
        let mut points = Points { all, root, inside, stands_for, shows, order: HashMap::new(), steps, most, counts };
        let in_order = points.along(root, "desOrSelf");
        points.order = in_order.into_iter().enumerate().map(|(place, point)| (point, place)).collect();
        let order = &points.order;
        points.shows.values_mut().for_each(|shown| shown.sort_by_key(|point| order.get(point).copied().unwrap_or(0)));
        Some(points)
    }

    /// Counts so many steps, and whether there may be more. (Once there may not, all that was found out
    /// may be wrong, and is left.)
    fn goes_on(&self, steps: usize) -> bool {
        let before = self.steps.get();
        let now = before.saturating_add(steps);
        self.steps.set(now);
        if before / STEPS_BETWEEN != now / STEPS_BETWEEN {
            self.counts.goes_on();
        }
        now < self.most && self.counts.halted.get().is_none()
    }

    /// The points under one, each between the ways to it and from it.
    fn below(&self, point: usize) -> Vec<usize> {
        if !self.goes_on(self.all[point].under.len()) {
            return Vec::new();
        }
        let under = self.all[point].under.iter();
        under.flat_map(|at| [self.all[*at].before, Some(*at), self.all[*at].after]).flatten().collect()
    }

    /// How far under the whole a point is.
    fn depth(&self, point: usize) -> usize {
        std::iter::successors(Some(point), |at| self.all[*at].above).take(MOST_NESTED * 4).count()
    }

    fn along(&self, from: usize, axis: &str) -> Vec<usize> {
        let beside = || self.all[from].above.map(|above| self.below(above)).unwrap_or_default();
        let place = |all: &[usize]| all.iter().position(|at| *at == from).unwrap_or(all.len());
        let deep = |found: &mut Vec<usize>| {
            let mut seen: HashSet<usize> = HashSet::new();
            let mut next: Vec<usize> = self.below(from).into_iter().rev().collect();
            while let Some(at) = next.pop() {
                if seen.insert(at) {
                    found.push(at);
                    next.extend(self.below(at).into_iter().rev());
                }
            }
        };
        let mut found = Vec::new();
        match axis {
            "self" => found.push(from),
            "ch" => found = self.below(from),
            "des" => deep(&mut found),
            "desOrSelf" => {
                found.push(from);
                deep(&mut found);
            }
            "par" => found.extend(self.all[from].above),
            "ancst" | "ancstOrSelf" => {
                let start = if axis == "ancst" { self.all[from].above } else { Some(from) };
                found.extend(std::iter::successors(start, |at| self.all[*at].above).take(MOST_NESTED));
            }
            "followSib" | "follow" => {
                let all = beside();
                let place = place(&all);
                found.extend(all.into_iter().skip(place + 1));
            }
            "precedSib" | "preced" => {
                let all = beside();
                let place = place(&all);
                found.extend(all[..place].iter().rev());
            }
            "root" => found.push(self.root),
            _ => {}
        }
        self.goes_on(1);
        found
    }

    fn is_of(&self, point: usize, wanted: &str) -> bool {
        let kind = self.all[point].kind;
        match wanted {
            "node" | "norm" => matches!(kind, Kind::Node | Kind::Assistant),
            "nonNorm" => kind != Kind::Node,
            "nonAsst" => kind == Kind::Node,
            "asst" => kind == Kind::Assistant,
            "doc" => kind == Kind::Doc,
            "parTrans" => kind == Kind::Before,
            "sibTrans" => kind == Kind::After,
            _ => true,
        }
    }

    /// The points an element of the layout names, from this one on.
    fn named(&self, element: Node, from: usize) -> Vec<usize> {
        let list =
            |name: &str| -> Vec<&str> { element.attribute(name).unwrap_or("").split_whitespace().take(8).collect() };
        let (axes, kinds, starts, counts) = (list("axis"), list("ptType"), list("st"), list("cnt"));
        let mut points = vec![from];
        for (nth, axis) in axes.iter().enumerate() {
            let wanted = kinds.get(nth).copied().unwrap_or("all");
            let whole = |list: &[&str], usual: usize| {
                list.get(nth).and_then(|n| n.parse::<i64>().ok()).map_or(usual, |n| n.clamp(0, 100_000) as usize)
            };
            let (start, count) = (whole(&starts, 1).max(1), whole(&counts, 0));
            let most = if count == 0 { usize::MAX } else { count };
            let mut next = Vec::new();
            for point in points {
                let along = self.along(point, axis);
                next.extend(along.into_iter().filter(|at| self.is_of(*at, wanted)).skip(start - 1).take(most));
                if !self.goes_on(1) || next.len() > self.most {
                    return Vec::new();
                }
            }
            points = next;
        }
        points
    }

    /// A setting of the diagram as it holds for this shape: the shape's own, or that of one around it.
    fn setting(&self, mut shape: usize, name: &str, around: &HashMap<usize, usize>) -> &'a str {
        for _ in 0..MOST_NESTED {
            // (Once there may be no more steps, whichever is next is as good as any.)
            let mut own = self.all[shape].set.into_iter().flat_map(|set| set.children());
            let own = own.find(|n| !self.goes_on(1) || is(*n, "presLayoutVars"));
            let mut own = own.into_iter().flat_map(|own| own.children());
            if let Some(value) = own.find(|n| !self.goes_on(1) || is(*n, name)) {
                self.goes_on(value.attributes().len());
                let usual = match name {
                    "dir" => "norm",
                    "hierBranch" => "std",
                    _ => "",
                };
                return value.attribute("val").unwrap_or(usual);
            }
            match around.get(&shape) {
                Some(next) => shape = *next,
                None => break,
            }
        }
        match name {
            "dir" => "norm",
            "hierBranch" => "std",
            "orgChart" | "bulletEnabled" => "0",
            "chMax" | "chPref" => "-1",
            _ => "none",
        }
    }
}

/// How a shape's children are placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Row,
    Rows,
    Circle,
    Each,
    Words,
    Joint,
    /// The boxes under a point of a tree, and a point's own box with those.
    Under,
    Root,
    /// Layers over each other, each as wide as the triangle around them is there.
    Layers,
    Nothing,
}

/// A rule of the layout about sizes: this much of a thing is that much of another.
#[derive(Clone, Copy)]
struct Rule<'a> {
    what: &'a str,
    whose: &'a str,
    named: &'a str,
    kind: &'a str,
    of: &'a str,
    of_whose: &'a str,
    of_named: &'a str,
    of_kind: &'a str,
    how: &'a str,
    value: Option<f64>,
    part: f64,
}

/// A shape on a circle: its middle, seen from the circle's, and its size.
type OnRing = (usize, (f64, f64), (f64, f64));

/// A shape to be laid out.
struct Shape<'a> {
    point: usize,
    stands_for: usize,
    name: &'a str,
    way: Way,
    params: HashMap<&'a str, &'a str>,
    rules: Vec<Rule<'a>>,
    /// What may be made to fit: (what, whose, named, endless).
    may: Vec<(&'a str, &'a str, &'a str, bool)>,
    /// Whether it is as high as its words are.
    grows: bool,
    form: Option<Node<'a, 'a>>,
    /// Whether the first of those in it is before the others, not behind them.
    first_before: bool,
    kids: Vec<usize>,
    /// All numbers known of it, by the layout's names: lengths in millimetres, letters and margins in
    /// points, as they stand in the layout.
    known: HashMap<&'a str, f64>,
    x: f64,
    y: f64,
    turn: f64,
    /// Its letters' largest size, and which others have the same.
    most: f64,
    alike: usize,
    /// How high its words need it.
    need: f64,
    /// Whether nothing says how wide and how high it is: it is as large as what is in it.
    loose: (bool, bool),
    /// How much wider and higher somebody made it, and how far it was moved, in parts of its own size.
    made: (f64, f64),
    moved: (f64, f64),
    words: Option<Object>,
    /// Whether somebody gave its letters a size.
    given: bool,
    /// How slanted a layer's sides are, against its shorter side.
    slant: Option<f64>,
    /// Through where a line of a tree goes.
    line: Vec<(f64, f64)>,
}

impl Shape<'_> {
    fn size(&self) -> (f64, f64) {
        let of = |what| self.known.get(what).copied().unwrap_or(0.0);
        (of("w"), of("h"))
    }

    /// Where its words stand when this room for them is turned with it on a ring, and how far they are
    /// turned in it: by quarters, so that they lean as little as may be, or as the layout says.
    fn words_stand(&self, room: [f64; 4]) -> ([f64; 4], f64) {
        if self.turn == 0.0 {
            return (room, 0.0);
        }
        let quarters = match self.params.get("autoTxRot") {
            Some(&"none") => 0.0,
            Some(&"grav") if self.turn > 90.0 && self.turn < 270.0 => 2.0,
            Some(&"grav") => 0.0,
            _ => (self.turn / 90.0).round(),
        };
        let [x, y, w, h] = room;
        let (middle_x, middle_y) = (self.x + self.size().0 / 2.0, self.y + self.size().1 / 2.0);
        let (dx, dy) = (x + w / 2.0 - middle_x, y + h / 2.0 - middle_y);
        let (sin, cos) = self.turn.to_radians().sin_cos();
        let (to_x, to_y) = (middle_x + dx * cos - dy * sin, middle_y + dx * sin + dy * cos);
        let (w, h) = if quarters % 2.0 == 0.0 { (w, h) } else { (h, w) };
        ([to_x - w / 2.0, to_y - h / 2.0, w, h], -90.0 * quarters)
    }

    fn grows(&self) -> bool {
        self.grows
    }
}

/// The layout with its shapes, while they are laid out.
struct Layout<'a> {
    points: Points<'a>,
    shapes: Vec<Shape<'a>>,
    around: HashMap<usize, usize>,
    loops: HashMap<&'a str, Node<'a, 'a>>,
}

fn way_of(name: &str) -> Option<Way> {
    Some(match name {
        "lin" => Way::Row,
        "snake" => Way::Rows,
        "cycle" => Way::Circle,
        "composite" => Way::Each,
        "tx" => Way::Words,
        "conn" => Way::Joint,
        "hierChild" => Way::Under,
        "hierRoot" => Way::Root,
        "pyra" => Way::Layers,
        "sp" => Way::Nothing,
        _ => return None,
    })
}

impl<'a> Layout<'a> {
    /// Whether a choice of the layout holds for this point, in this shape.
    fn holds(&self, choice: Node<'a, 'a>, point: usize, shape: usize) -> bool {
        let points = &self.points;
        let wanted = choice.attribute("val").unwrap_or("");
        let how = choice.attribute("op").unwrap_or("equ");
        let of = choice.attribute("func").unwrap_or("cnt");
        if of == "var" {
            let is = points.setting(shape, choice.attribute("arg").unwrap_or(""), &self.around);
            let same = is == wanted || (matches!(is, "" | "1" | "true") && matches!(wanted, "1" | "true"));
            return if how == "neq" { !same } else { same };
        }
        let named = points.named(choice, point);
        let place = |point: usize| {
            let beside = points.all[point].above.map_or(0, |above| points.all[above].under.len());
            let place = points.all[point].place;
            (place as f64 + 1.0, beside as f64 - place as f64)
        };
        let first = named.first().copied().unwrap_or(point);
        let number = match of {
            "cnt" => named.len() as f64,
            "pos" => place(first).0,
            "revPos" => place(first).1,
            "posEven" => f64::from(place(first).0 % 2.0 == 0.0),
            "posOdd" => f64::from(place(first).0 % 2.0 == 1.0),
            "depth" => points.depth(first) as f64 - 1.0,
            "maxDepth" => {
                // How many levels there are.
                let depths = named.iter().filter(|at| points.is_of(**at, "node")).map(|at| points.depth(*at));
                match (depths.clone().min(), depths.max()) {
                    (Some(first), Some(last)) => (last - first + 1) as f64,
                    _ => 0.0,
                }
            }
            _ => return false,
        };
        let wanted: f64 = wanted.parse().unwrap_or(0.0);
        match how {
            "neq" => number != wanted,
            "gt" => number > wanted,
            "lt" => number < wanted,
            "gte" => number >= wanted,
            "lte" => number <= wanted,
            _ => number == wanted,
        }
    }

    /// The branch of a choice that holds.
    fn branch(&self, choice: Node<'a, 'a>, point: usize, shape: usize) -> Option<Node<'a, 'a>> {
        let holds = |n: &Node<'a, 'a>| is(*n, "else") || (is(*n, "if") && self.holds(*n, point, shape));
        self.elements(choice).find(holds)
    }

    /// The elements in one of the layout, each counted, as long as there may be more steps.
    fn elements<'s>(&'s self, of: Node<'a, 'a>) -> impl Iterator<Item = Node<'a, 'a>> + use<'s, 'a> {
        of.children().take_while(|_| self.points.goes_on(1)).filter(Node::is_element)
    }

    /// What a layout node says of its own shape, the choices made.
    fn said(&self, of: Node<'a, 'a>, point: usize, shape: usize, depth: usize, found: &mut Vec<Node<'a, 'a>>) {
        if depth > MOST_NESTED {
            return;
        }
        for element in self.elements(of) {
            match element.tag_name().name() {
                "choose" => {
                    if let Some(branch) = self.branch(element, point, shape) {
                        self.said(branch, point, shape, depth + 1, found);
                    }
                }
                "layoutNode" | "forEach" => {}
                _ => found.push(element),
            }
        }
    }

    /// The layout node of this name directly in another, for a shape that stands for `inner`. With
    /// `any`, whichever branch it is in.
    fn find(
        &self,
        of: Node<'a, 'a>,
        name: &str,
        at: (usize, usize),
        shape: usize,
        any: bool,
        depth: usize,
    ) -> Option<Node<'a, 'a>> {
        let (point, inner) = at;
        if depth > MOST_NESTED {
            return None;
        }
        for element in self.elements(of) {
            let found = match element.tag_name().name() {
                "layoutNode" if element.attribute("name") == Some(name) => Some(element),
                "choose" if any => self.elements(element).find_map(|b| self.find(b, name, at, shape, any, depth + 1)),
                "choose" => {
                    self.branch(element, point, shape).and_then(|b| self.find(b, name, at, shape, any, depth + 1))
                }
                "forEach" => {
                    let from = element.attribute("ref").filter(|name| !name.is_empty());
                    let body = from.and_then(|name| self.loops.get(name)).copied().unwrap_or(element);
                    self.find(body, name, (inner, inner), shape, any, depth + 1)
                }
                _ => None,
            };
            if found.is_some() {
                return found;
            }
        }
        None
    }

    /// Reads the shape of a point, and those in it.
    fn shape(&mut self, point: usize, node: Node<'a, 'a>, depth: usize) -> Option<usize> {
        if depth > MOST_NESTED || self.shapes.len() >= MOST_SHAPES {
            return None;
        }
        let stands_for = self.points.stands_for.get(&point).copied().unwrap_or(self.points.root);
        let mut said = Vec::new();
        self.said(node, stands_for, point, 0, &mut said);
        // What is in these is copied for the shape, or looked through for it: as much as there is room for.
        let held = said.iter().filter(|n| matches!(n.tag_name().name(), "alg" | "constrLst" | "ruleLst" | "shape"));
        let held = held.map(|n| n.descendants().len()).fold(0, usize::saturating_add);
        if !self.points.goes_on(held.saturating_mul(RULE_STEPS)) {
            return None;
        }
        #[cfg(test)]
        HELD.with(|all| all.set(all.get() + held));
        let placing = said.iter().find(|n| is(**n, "alg"));
        let way = placing.map_or(Some(Way::Nothing), |alg| way_of(alg.attribute("type").unwrap_or("")));
        let way = way?;
        let params = placing
            .into_iter()
            .flat_map(|alg| children(*alg, "param"))
            .filter_map(|param| Some((param.attribute("type")?, param.attribute("val")?)))
            .collect();
        let text = |n: Node<'a, 'a>, name: &str, usual: &'a str| n.attribute(name).unwrap_or(usual);
        let rules = said
            .iter()
            .filter(|n| is(**n, "constrLst"))
            .flat_map(|list| children(*list, "constr"))
            .map(|n| Rule {
                what: text(n, "type", ""),
                whose: text(n, "for", "self"),
                named: text(n, "forName", ""),
                kind: text(n, "ptType", "all"),
                of: text(n, "refType", "none"),
                of_whose: text(n, "refFor", "self"),
                of_named: text(n, "refForName", ""),
                of_kind: text(n, "refPtType", "all"),
                how: text(n, "op", "none"),
                value: if n.attribute("val") == Some("INF") { Some(f64::INFINITY) } else { num(n, "val") },
                part: num(n, "fact").unwrap_or(1.0),
            })
            .collect();
        let may: Vec<(&str, &str, &str, bool)> = said
            .iter()
            .filter(|n| is(**n, "ruleLst"))
            .flat_map(|list| children(*list, "rule"))
            .map(|n| {
                (text(n, "type", ""), text(n, "for", "self"), text(n, "forName", ""), n.attribute("val") == Some("INF"))
            })
            .collect();
        let set = self.points.all[point].set;
        let custom = |name: &str, usual: f64| set.and_then(|set| num(set, name)).map_or(usual, |part| part / 100_000.0);
        let at = self.shapes.len();
        self.shapes.push(Shape {
            point,
            stands_for,
            name: node.attribute("name").unwrap_or(""),
            way,
            params,
            rules,
            grows: may.iter().any(|(what, whose, _, endless)| *what == "h" && *whose == "self" && *endless),
            may,
            first_before: node.attribute("chOrder") == Some("t"),
            form: said.iter().copied().find(|n| is(*n, "shape")),
            kids: vec![],
            known: HashMap::new(),
            x: 0.0,
            y: 0.0,
            turn: 0.0,
            most: LARGEST,
            alike: at,
            need: 0.0,
            loose: (false, false),
            made: (custom("custScaleX", 1.0), custom("custScaleY", 1.0)),
            moved: (custom("custLinFactNeighborX", 0.0), custom("custLinFactNeighborY", 0.0)),
            words: None,
            given: self.given(point),
            slant: None,
            line: vec![],
        });
        for inner in self.points.inside.get(&point).cloned().unwrap_or_default() {
            if self.around.insert(inner, point).is_some() || !self.points.goes_on(1) {
                return None;
            }
            let name = self.points.all[inner].set?.attribute("presName")?;
            let its = self.points.stands_for.get(&inner).copied().unwrap_or(stands_for);
            let find = |any| self.find(node, name, (stands_for, its), point, any, 0);
            let Some(kid) = find(false).or_else(|| find(true)) else {
                // (A space the layout doesn't have any more.)
                if self.points.shows.contains_key(&inner) || self.points.inside.contains_key(&inner) {
                    return None;
                }
                continue;
            };
            let kid = self.shape(inner, kid, depth + 1)?;
            self.shapes[at].kids.push(kid);
        }
        Some(at)
    }

    /// Counts the shapes a walk through them looks at.
    fn looks_at(&self, shapes: usize) {
        #[cfg(test)]
        LOOKED_AT.with(|looked| looked.set(looked.get() + shapes));
        self.points.goes_on(shapes);
    }

    fn all_in(&self, shape: usize) -> Vec<usize> {
        let mut found = Vec::new();
        let mut next: Vec<usize> = self.shapes[shape].kids.iter().rev().copied().collect();
        while let Some(at) = next.pop() {
            found.push(at);
            next.extend(self.shapes[at].kids.iter().rev());
        }
        self.looks_at(found.len());
        found
    }

    /// The shapes as they are drawn, with the one that is behind all others first.
    fn as_drawn(&self) -> Vec<usize> {
        let mut order: Vec<(f64, usize)> = Vec::new();
        for (nth, at) in self.behind_first().into_iter().enumerate() {
            let moved = self.shapes[at].form.and_then(|form| num(form, "zOrderOff")).unwrap_or(0.0);
            // (One moved comes to stand before or behind the one that has its new place.)
            let half = if moved == 0.0 { 0.0 } else { 0.5 * moved.signum() };
            order.push((nth as f64 + moved + half, at));
        }
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        order.into_iter().map(|(_, at)| at).collect()
    }

    /// Whether a shape without words is drawn over the middle of another one's words.
    fn covers_words(&self) -> bool {
        let order = self.as_drawn();
        let drawn = |form: Node| {
            let named = form.attribute("type").is_some_and(|name| !name.is_empty() && name != "none");
            named && flag(form, "hideGeom") != Some(true)
        };
        order.iter().enumerate().any(|(nth, under)| {
            let under = &self.shapes[*under];
            let middle = (under.x + under.size().0 / 2.0, under.y + under.size().1 / 2.0);
            let covers = |over: &usize| {
                let over = &self.shapes[*over];
                let (w, h) = over.size();
                let around = |at: f64, from: f64, long: f64| at > from && at < from + long;
                let plain = over.words.is_none() && over.line.is_empty() && over.form.is_some_and(drawn);
                plain && around(middle.0, over.x, w) && around(middle.1, over.y, h)
            };
            under.words.is_some() && order[nth + 1..].iter().any(covers)
        })
    }

    /// All shapes, each before what it stands on.
    fn behind_first(&self) -> Vec<usize> {
        let (mut found, mut next) = (Vec::new(), vec![(0, false)]);
        while let Some((at, turned)) = next.pop() {
            let Some(shape) = self.shapes.get(at) else { break };
            found.push(at);
            let turned = turned || shape.first_before;
            let kids = shape.kids.iter().map(|kid| (*kid, turned));
            if turned { next.extend(kids) } else { next.extend(kids.rev()) }
        }
        found
    }

    /// The shapes a rule of this one is about.
    fn meant(&self, shape: usize, whose: &str, named: &str, kind: &str) -> Vec<usize> {
        let among = match whose {
            "ch" => {
                self.looks_at(self.shapes[shape].kids.len());
                self.shapes[shape].kids.clone()
            }
            "des" => self.all_in(shape),
            _ => return vec![shape],
        };
        let is = |at: &usize| {
            let its = &self.shapes[*at];
            (named.is_empty() || its.name == named) && (kind == "all" || self.points.is_of(its.stands_for, kind))
        };
        among.into_iter().filter(is).collect()
    }

    fn known(&self, shape: usize, what: &str) -> Option<f64> {
        let it = &self.shapes[shape];
        match what {
            "primFontSz" => Some(it.known.get(what).copied().unwrap_or(LARGEST).min(it.most)),
            "secFontSz" => Some(it.known.get(what).copied().unwrap_or(self.known(shape, "primFontSz")? * 0.78)),
            "l" | "r" | "t" | "b" => {
                let across = matches!(what, "l" | "r");
                let [start, end, middle] = if across { ["l", "r", "ctrX"] } else { ["t", "b", "ctrY"] };
                let long = if across { it.size().0 } else { it.size().1 };
                let of = |what: &str| it.known.get(what).copied();
                let from = of(start).or_else(|| of(end).map(|at| at - long));
                let from = from.or_else(|| of(middle).map(|at| at - long / 2.0)).unwrap_or(0.0);
                Some(of(what).unwrap_or(if what == start { from } else { from + long }))
            }
            _ => it.known.get(what).copied(),
        }
    }

    /// Follows the rules of a shape about itself and those in it.
    ///
    /// With `after`, what is in them has its places already: only where they stand is said again, and
    /// how large those are that hold nothing and go by one as high as its words.
    fn follow(&mut self, shape: usize, after: bool) {
        let rules = self.shapes[shape].rules.clone();
        // What letters give a size to: a bound by a size that itself comes from letters is left.
        let mut by_letters: HashSet<(usize, &str)> = HashSet::new();
        for rule in rules {
            if !self.points.goes_on(0) {
                return;
            }
            let value = if rule.of == "none" {
                rule.value.map(|value| value * rule.part)
            } else {
                let from = self.meant(shape, rule.of_whose, rule.of_named, rule.of_kind);
                from.iter().find_map(|at| self.known(*at, rule.of)).map(|value| value * rule.part)
            };
            if rule.what == "primFontSz" && rule.how == "equ" {
                let all = self.meant(shape, rule.whose, rule.named, rule.kind);
                for at in &all {
                    self.shapes[*at].alike = all[0];
                }
            }
            let side = matches!(rule.what, "w" | "h");
            let by_words = || {
                let from = self.meant(shape, rule.of_whose, rule.of_named, rule.of_kind);
                from.first().is_some_and(|at| self.shapes[*at].grows())
            };
            if after && (rule.whose == "self" || side && !by_words()) {
                continue;
            }
            if rule.what == "h" && rule.value == Some(f64::INFINITY) {
                for at in self.meant(shape, rule.whose, rule.named, rule.kind) {
                    self.points.goes_on(self.shapes[at].may.len());
                    self.shapes[at].may.retain(|may| may.0 != "h");
                    self.shapes[at].may.push(("h", "self", "", true));
                    self.shapes[at].grows = true;
                }
            }
            let margin = rule.what.ends_with("Marg");
            let place = matches!(rule.what, "l" | "t");
            // (A size said without a number is as large as it needs to be; a margin or a place is none.)
            let Some(value) = value.or((margin || place).then_some(0.0)).filter(|value| value.is_finite()) else {
                continue;
            };
            for at in self.meant(shape, rule.whose, rule.named, rule.kind) {
                if !self.points.goes_on(1) {
                    return;
                }
                let itself = at == shape;
                if after && side && !self.shapes[at].kids.is_empty() {
                    continue;
                }
                let letters = rule.of.ends_with("FontSz");
                if letters {
                    by_letters.insert((at, rule.what));
                } else if by_letters.contains(&(at, rule.what)) && matches!(rule.how, "lte" | "gte") {
                    continue;
                }
                if itself && rule.of == "none" && matches!(rule.what, "w" | "h") {
                    // (Only says what the other side is measured by, or nothing.)
                    continue;
                }
                let grown = if rule.what == "h" && self.shapes[at].grows() { self.shapes[at].need } else { 0.0 };
                let now = self.shapes[at].known.get(rule.what).copied();
                let value = match (rule.how, now) {
                    ("lte", Some(now)) => now.min(value),
                    ("gte", Some(now)) => now.max(value),
                    _ => value,
                };
                let made = match rule.what {
                    "w" if at != shape && !after => self.shapes[at].made.0,
                    "h" if at != shape && !after => self.shapes[at].made.1,
                    _ => 1.0,
                };
                let value = value * made;
                self.shapes[at].known.insert(rule.what, value.max(if grown > 0.0 { grown } else { f64::MIN }));
            }
        }
    }

    /// Gives a shape's children their sizes and places, and theirs theirs. False when that can't be done.
    fn place(&mut self, shape: usize, depth: usize) -> bool {
        let own = &self.shapes[shape];
        if !self.points.goes_on(1 + own.kids.len() + own.rules.len() + own.may.len()) || depth > MOST_NESTED {
            return false;
        }
        let ratio = self.shapes[shape].params.get("ar").and_then(|ar| ar.parse::<f64>().ok());
        if let Some(ratio) = ratio.filter(|ratio| *ratio > 0.01 && *ratio < 100.0) {
            let (w, h) = self.shapes[shape].size();
            let (to_w, to_h) = (w.min(h * ratio), h.min(w / ratio));
            self.resize(shape, to_w, to_h);
        }
        self.follow(shape, false);
        let (w, h) = self.shapes[shape].size();
        let kids = self.shapes[shape].kids.clone();
        if self.shapes[shape].way == Way::Layers && !self.in_layers(shape, &kids) {
            return false;
        }
        let in_a_row = self.shapes[shape].way == Way::Row;
        let mut sized: HashSet<(usize, &str)> = HashSet::new();
        for kid in &kids {
            let its = &mut self.shapes[*kid];
            let given = (its.known.contains_key("w"), its.known.contains_key("h"));
            sized.extend([("w", given.0), ("h", given.1)].iter().filter(|side| side.1).map(|side| (*kid, side.0)));
            its.loose = (its.loose.0 || in_a_row && !given.0, its.loose.1 || in_a_row && !given.1);
            its.known.entry("w").or_insert(w);
            its.known.entry("h").or_insert(h);
        }
        // Once more, for what is measured by something said later.
        self.follow(shape, false);
        // One with both its sides given is as wide, or as high, as they are apart.
        if self.shapes[shape].way == Way::Each {
            for kid in &kids {
                for (side, [start, end, off]) in [("w", ["l", "r", "rOff"]), ("h", ["t", "b", "bOff"])] {
                    let its = &self.shapes[*kid].known;
                    if !sized.contains(&(*kid, side))
                        && let (Some(from), Some(to)) = (its.get(start), its.get(end))
                    {
                        let long = to + its.get(off).copied().unwrap_or(0.0) - from;
                        self.shapes[*kid].known.insert(side, long.max(0.0));
                    }
                }
            }
        }
        for kid in &kids {
            if !self.place(*kid, depth + 1) {
                return false;
            }
        }
        self.follow(shape, true);
        let done = match self.shapes[shape].way {
            Way::Row => self.in_a_row(shape, &kids, depth),
            Way::Rows => self.in_rows(shape, &kids, depth),
            Way::Circle => self.on_a_circle(shape, &kids, depth),
            Way::Each => {
                self.each_in_its_place(&kids);
                true
            }
            Way::Under => {
                self.side_by_side(shape);
                true
            }
            Way::Root => self.box_and_under(shape),
            // (What is in a joint has its place with it.)
            Way::Joint | Way::Layers => true,
            Way::Words | Way::Nothing => kids.is_empty(),
        };
        let tree = |shape: &Shape| matches!(shape.way, Way::Under | Way::Root);
        if done && tree(&self.shapes[shape]) {
            self.looks_at(self.shapes.len());
            let around = self.shapes.iter().any(|around| tree(around) && around.kids.contains(&shape));
            return around || self.fit_tree(shape, (w, h));
        }
        if done && self.shapes[shape].grows() && !kids.is_empty() {
            let ends = kids.iter().map(|kid| self.shapes[*kid].y + self.shapes[*kid].size().1);
            let high = ends.fold(0.0, f64::max);
            self.shapes[shape].need = high;
            self.shapes[shape].known.insert("h", high);
        }
        done
    }

    fn resize(&mut self, shape: usize, w: f64, h: f64) {
        self.shapes[shape].known.insert("w", w);
        self.shapes[shape].known.insert("h", h);
    }

    /// Gives a shape another size and lays out what is in it anew.
    fn resized(&mut self, shape: usize, w: f64, h: f64, depth: usize) -> bool {
        let (old_w, old_h) = self.shapes[shape].size();
        let part = |new: f64, old: f64| if old.abs() > 1e-9 { new / old } else { 1.0 };
        let (across, down) = (part(w, old_w), part(h, old_h));
        for inner in self.all_in(shape) {
            let grows = self.shapes[inner].grows();
            // (One has some ten of them. More are counted.)
            self.points.goes_on(self.shapes[inner].known.len() / 16);
            for (what, value) in &mut self.shapes[inner].known {
                match *what {
                    "w" | "l" | "r" | "ctrX" | "lOff" | "rOff" | "ctrXOff" => *value *= across,
                    "h" | "userH" if !grows => *value *= down,
                    "t" | "b" | "ctrY" | "tOff" | "bOff" | "ctrYOff" => *value *= down,
                    _ => {}
                }
            }
        }
        self.shapes[shape].loose = (false, false);
        self.resize(shape, w, h);
        self.place(shape, depth + 1)
    }

    /// Gives the layers of a pyramid their sizes and places. (Those with more beside them are left to the
    /// boxes.)
    fn in_layers(&mut self, shape: usize, kids: &[usize]) -> bool {
        let param = |name: &str| self.shapes[shape].params.get(name).copied().unwrap_or("");
        let (layer, beside) = (param("pyraLvlNode"), param("pyraAcctTxNode"));
        // (The first is always at the top: where the layout says otherwise we can't tell.)
        let standing = match (param("linDir"), param("txDir")) {
            ("fromB", "fromT") => true,
            ("fromT", "fromT" | "") => false,
            _ => return false,
        };
        let (w, h) = self.shapes[shape].size();
        let (count, high) = (kids.len() as f64, h / kids.len().max(1) as f64);
        let inset = w / 2.0 / count;
        for (nth, kid) in kids.iter().enumerate() {
            let from_tip = if standing { nth + 1 } else { kids.len() - nth };
            let wide = w * from_tip as f64 / count;
            let inner = self.shapes[*kid].kids.clone();
            let named = |name: &str| inner.iter().copied().find(|at| self.shapes[*at].name == name);
            let (Some(own), None) = (named(layer), named(beside)) else { return false };
            // (What the layout says of the layer itself only stands for these.)
            self.shapes[*kid].rules.retain(|rule| rule.named != layer);
            self.resize(*kid, wide, high);
            self.resize(own, wide, high);
            self.shapes[own].slant = Some(inset / wide.min(high));
            self.shapes[own].known.extend([("ctrX", wide / 2.0), ("ctrY", high / 2.0)]);
            let its = &mut self.shapes[*kid];
            (its.x, its.y) = ((w - wide) / 2.0, nth as f64 * high);
        }
        true
    }

    fn each_in_its_place(&mut self, kids: &[usize]) {
        for kid in kids {
            let its = &self.shapes[*kid].known;
            let of = |what: &str| its.get(what).copied();
            let (w, h) = self.shapes[*kid].size();
            let along = |start: &str, end: &str, middle: &str, off: [&str; 3], long: f64| {
                let moved = |name: &str| of(name).unwrap_or(0.0);
                match (of(start), of(end), of(middle)) {
                    (Some(start), ..) => start + moved(off[0]),
                    (_, Some(end), _) => end - long + moved(off[1]),
                    (_, _, Some(middle)) => middle - long / 2.0 + moved(off[2]),
                    _ => 0.0,
                }
            };
            let x = along("l", "r", "ctrX", ["lOff", "rOff", "ctrXOff"], w);
            let y = along("t", "b", "ctrY", ["tOff", "bOff", "ctrYOff"], h);
            let its = &mut self.shapes[*kid];
            (its.x, its.y) = (x, y);
        }
    }

    /// Whether the height of a shape comes from the size of its letters.
    fn high_by_letters(&self, shape: usize) -> bool {
        self.shapes[shape].grows() || self.all_in(shape).iter().any(|at| self.shapes[*at].grows())
    }

    /// Whether one side of a shape in this one is measured by its other.
    fn keeps_its_form(&self, shape: usize, kid: usize) -> bool {
        let sides = |rule: &Rule| matches!((rule.what, rule.of), ("w", "h") | ("h", "w"));
        let own = |rule: &Rule| sides(rule) && rule.whose == "self" && rule.of_whose == "self";
        let its = &self.shapes[kid];
        self.points.goes_on(self.shapes[shape].rules.len() + its.rules.len());
        // (Unless its words say how high it is.)
        let own = !its.grows() && its.rules.iter().any(own);
        let given = self.shapes[shape].rules.iter().filter(|rule| sides(rule) && rule.of_whose != "self");
        let mut given = given.filter(|rule| self.meant(shape, rule.whose, rule.named, rule.kind).contains(&kid));
        let same = given.any(|rule| self.meant(shape, rule.of_whose, rule.of_named, rule.of_kind).contains(&kid));
        own || same || its.params.contains_key("ar")
    }

    fn in_a_row(&mut self, shape: usize, kids: &[usize], depth: usize) -> bool {
        let (whole_w, whole_h) = self.shapes[shape].size();
        let param = |name: &str| self.shapes[shape].params.get(name).copied().unwrap_or("");
        let (to, across_at, down_at) = (param("linDir"), param("horzAlign"), param("vertAlign"));
        let (each_across, each_down) = (param("nodeHorzAlign"), param("nodeVertAlign"));
        let down = matches!(to, "fromT" | "fromB");
        let loose = self.shapes[shape].loose;
        for kid in kids {
            // (What holds nothing and has no size of its own doesn't make its row larger.)
            let its = &mut self.shapes[*kid];
            if its.way == Way::Nothing && its.kids.is_empty() {
                for (loose, side) in [(loose.0 && its.loose.0, "w"), (loose.1 && its.loose.1, "h")] {
                    if loose {
                        its.known.insert(side, 0.0);
                    }
                }
            }
        }
        let long = |layout: &Self, kid: usize| {
            let (w, h) = layout.shapes[kid].size();
            if down { h } else { w }
        };
        let sum = |layout: &Self| kids.iter().map(|kid| long(layout, *kid)).sum::<f64>();
        let (whole, wide) = if down { (whole_h, whole_w) } else { (whole_w, whole_h) };
        let mut total = sum(self);
        let letters = down && kids.iter().any(|kid| self.high_by_letters(*kid));
        let (loose_long, loose_wide) = if down { (loose.1, loose.0) } else { loose };
        let widest = kids.iter().map(|kid| if down { self.shapes[*kid].size().0 } else { self.shapes[*kid].size().1 });
        let wide = if loose_wide { widest.fold(0.0, f64::max) } else { wide };
        let whole = if loose_long { total } else { whole };
        if loose_long || loose_wide {
            let (w, h) = if down { (wide, whole) } else { (whole, wide) };
            self.resize(shape, w, h);
        }
        if total > whole * 1.001 && !letters && whole > 0.0 {
            let side = if down { "h" } else { "w" };
            // Only what the layout says may be made to fit, and what goes by it.
            let mut may: Vec<usize> = Vec::new();
            for (what, whose, named, _) in self.shapes[shape].may.clone() {
                if what == side && whose == "ch" {
                    may.extend(self.meant(shape, whose, named, "all"));
                }
            }
            let by = |rule: &&Rule| rule.what == side && rule.of == side && rule.whose == "ch" && rule.of_whose == "ch";
            let by: Vec<Rule> = self.shapes[shape].rules.iter().filter(by).copied().collect();
            for rule in by {
                if self.meant(shape, "ch", rule.of_named, rule.of_kind).iter().any(|at| may.contains(at)) {
                    may.extend(self.meant(shape, "ch", rule.named, rule.kind));
                }
            }
            let mut fitted: Vec<usize> = kids.iter().filter(|kid| may.contains(kid)).copied().collect();
            let mut most = fitted.iter().map(|kid| long(self, *kid)).sum::<f64>();
            if most <= 0.0 || whole - (total - most) <= 0.0 {
                (fitted, most) = (kids.to_vec(), total);
            }
            let part = (whole - (total - most)) / most;
            for kid in fitted {
                let (w, h) = self.shapes[kid].size();
                let (w, h) = match (self.keeps_its_form(shape, kid), down) {
                    (true, _) => (w * part, h * part),
                    (_, true) => (w, h * part),
                    _ => (w * part, h),
                };
                if !self.resized(kid, w, h, depth) {
                    return false;
                }
            }
            total = sum(self);
        }
        // Nor more than all of it the other way.
        let deepest = kids.iter().map(|kid| if down { self.shapes[*kid].size().0 } else { self.shapes[*kid].size().1 });
        let deepest = deepest.fold(0.0, f64::max);
        if !loose_wide && deepest > wide * 1.001 && (down || !kids.iter().any(|kid| self.high_by_letters(*kid))) {
            for kid in kids {
                let (w, h) = self.shapes[*kid].size();
                let part = wide / deepest;
                let (w, h) = if down { (w * part, h) } else { (w, h * part) };
                if !self.resized(*kid, w, h, depth) {
                    return false;
                }
            }
        }
        let at = |how: &str, room: f64| match how {
            "l" | "t" => 0.0,
            "r" | "b" => room,
            _ => room / 2.0,
        };
        let mut from = at(if down { down_at } else { across_at }, whole - total);
        let backwards = matches!(to, "fromR" | "fromB");
        for nth in 0..kids.len() {
            let kid = kids[if backwards { kids.len() - 1 - nth } else { nth }];
            let (w, h) = self.shapes[kid].size();
            let how = if down { each_across } else { each_down };
            let mut cross = at(how, wide - if down { w } else { h });
            let (start, end) = self.filled(kid, down);
            match how {
                "l" | "t" => cross -= start,
                "r" | "b" => cross += end,
                _ => {}
            }
            let its = &mut self.shapes[kid];
            (its.x, its.y) = if down { (cross, from) } else { (from, cross) };
            from += if down { h } else { w };
        }
        for nth in 1..kids.len().saturating_sub(1) {
            if self.shapes[kids[nth]].way == Way::Joint {
                let ends = [
                    self.end_of(kids[nth], "srcNode", kids[nth - 1]),
                    self.end_of(kids[nth], "dstNode", kids[nth + 1]),
                ];
                if !self.join(kids[nth], ends[0], ends[1], f64::MAX) {
                    return false;
                }
            }
        }
        true
    }

    /// How much room a shape that is only a row of others has left before the first and after the last of
    /// them, across or down.
    fn filled(&self, shape: usize, across: bool) -> (f64, f64) {
        let it = &self.shapes[shape];
        if it.way != Way::Row || it.kids.is_empty() || it.form.is_some_and(|form| form.has_attribute("type")) {
            return (0.0, 0.0);
        }
        let side = |(w, h): (f64, f64)| if across { w } else { h };
        let starts = it.kids.iter().map(|kid| if across { self.shapes[*kid].x } else { self.shapes[*kid].y });
        let ends = starts.clone().zip(&it.kids).map(|(at, kid)| at + side(self.shapes[*kid].size()));
        (starts.fold(f64::MAX, f64::min), side(it.size()) - ends.fold(f64::MIN, f64::max))
    }

    /// The end of a joint in this shape beside it: all of it, or the shape in it the joint names.
    fn end_of(&self, joint: usize, which: &str, beside: usize) -> (f64, f64, f64, f64) {
        let named = self.shapes[joint].params.get(which);
        let inner = named.and_then(|name| self.all_in(beside).into_iter().find(|at| self.shapes[*at].name == *name));
        let Some(inner) = inner else { return self.middle_of(beside) };
        let (mut x, mut y, w, h) = self.middle_of(inner);
        let mut at = inner;
        for _ in 0..MOST_NESTED {
            let Some(outer) =
                self.all_in(beside).into_iter().chain([beside]).find(|o| self.shapes[*o].kids.contains(&at))
            else {
                break;
            };
            (x, y) = (x + self.shapes[outer].x, y + self.shapes[outer].y);
            at = outer;
        }
        (x, y, w, h)
    }

    /// The middle of a shape and its size.
    fn middle_of(&self, shape: usize) -> (f64, f64, f64, f64) {
        let it = &self.shapes[shape];
        let (w, h) = it.size();
        (it.x + w / 2.0, it.y + h / 2.0, w, h)
    }

    fn in_rows(&mut self, shape: usize, kids: &[usize], depth: usize) -> bool {
        let (whole_w, whole_h) = self.shapes[shape].size();
        let is_gap = |kid: &&usize| matches!(self.shapes[**kid].way, Way::Nothing | Way::Joint);
        let (gaps, items): (Vec<usize>, Vec<usize>) = kids.iter().partition(is_gap);
        let Some(first) = items.first() else { return true };
        if gaps.iter().any(|gap| self.shapes[*gap].way == Way::Joint) {
            return false;
        }
        let (w, h) = self.shapes[*first].size();
        if w <= 0.0 || h <= 0.0 || items.iter().any(|item| (self.shapes[*item].size().0 - w).abs() > w * 0.01) {
            return false;
        }
        let down = self.shapes[shape].params.get("flowDir") == Some(&"col");
        let param = |name: &str| self.shapes[shape].params.get(name).copied().unwrap_or("");
        let (from_right, from_bottom) = (param("grDir").ends_with('R'), param("grDir").starts_with('b'));
        let (turning, middle) = (param("contDir") == "revDir", param("off") != "off");
        let own = self.shapes[shape].known.get("sp").copied();
        let gap = gaps.first().map(|gap| self.shapes[*gap].size()).map(|(gw, gh)| if down { gh } else { gw });
        let (beside, between) = (gap.or(own).unwrap_or(0.0) / w, own.or(gap).unwrap_or(0.0) / w);
        let count = items.len();
        // As many beside each other as leave them largest.
        let size = |columns: usize| {
            let rows = count.div_ceil(columns);
            let (across, deep) = if down { (rows, columns) } else { (columns, rows) };
            let (gap_x, gap_y) = if down { (between, beside) } else { (beside, between) };
            let need_w = across as f64 + (across - 1) as f64 * gap_x;
            let need_h = deep as f64 * h / w + (deep - 1) as f64 * gap_y;
            (whole_w / need_w).min(whole_h / need_h)
        };
        let columns = (1..=count).fold(1, |best, n| if size(n) > size(best) * 1.0001 { n } else { best });
        let new_w = size(columns).min(w);
        let new_h = new_w * h / w;
        for item in &items {
            if !self.resized(*item, new_w, new_h, depth) {
                return false;
            }
        }
        let rows = count.div_ceil(columns);
        let (step, next) = if down { (new_h, new_w) } else { (new_w, new_h) };
        let (room, deep) = if down { (whole_h, whole_w) } else { (whole_w, whole_h) };
        let (beside, mut between) = (beside * new_w, between * new_w);
        if !down && self.shapes[*first].params.contains_key("ar") {
            between *= BETWEEN_ROWS;
        }
        let used = |n: usize, long: f64, gap: f64| n as f64 * long + n.saturating_sub(1) as f64 * gap;
        for (nth, item) in items.iter().enumerate() {
            let (row, column) = (nth / columns, nth % columns);
            let here = columns.min(count - row * columns);
            let wide = used(if middle { here } else { columns }, step, beside);
            let column = if turning && row % 2 == 1 { here - 1 - column } else { column };
            let along = (room - wide) / 2.0 + column as f64 * (step + beside);
            let across = (deep - used(rows, next, between)) / 2.0 + row as f64 * (next + between);
            let (x, y) = if down { (across, along) } else { (along, across) };
            let its = &mut self.shapes[*item];
            its.x = if from_right { whole_w - x - new_w } else { x };
            its.y = if from_bottom { whole_h - y - new_h } else { y };
        }
        for gap in gaps {
            self.resize(gap, 0.0, 0.0);
        }
        true
    }

    fn on_a_circle(&mut self, shape: usize, kids: &[usize], depth: usize) -> bool {
        let (whole_w, whole_h) = self.shapes[shape].size();
        let (joints, mut items): (Vec<usize>, Vec<usize>) =
            kids.iter().partition(|kid| self.shapes[**kid].way == Way::Joint);
        let param = |name: &str| self.shapes[shape].params.get(name).copied().unwrap_or("");
        let number = |name: &str, usual: f64| param(name).parse::<f64>().unwrap_or(usual);
        // Whether each is turned as far as its place is round the ring.
        let turned = param("rotPath") == "alongPath";
        let (start, span) = (number("stAng", 0.0), number("spanAng", 360.0).clamp(-360.0, 360.0));
        let centre = (param("ctrShpMap") == "fNode" && !items.is_empty()).then(|| items.remove(0));
        items.retain(|item| self.shapes[*item].way != Way::Nothing);
        let count = items.len();
        if count == 0 {
            return centre.is_none_or(|kid| {
                let (w, h) = self.shapes[kid].size();
                (self.shapes[kid].x, self.shapes[kid].y) = ((whole_w - w) / 2.0, (whole_h - h) / 2.0);
                true
            });
        }
        let step = if span.abs() >= 360.0 { span / count as f64 } else { span / (count.max(2) - 1) as f64 };
        let sizes: Vec<(f64, f64)> = items.iter().map(|item| self.shapes[*item].size()).collect();
        // (What is turned has the room of the circle around it: so the pictures in the files show it.)
        let long = |(w, h): &(f64, f64)| if turned { w.hypot(*h) } else { w.max(*h) };
        let large = sizes.iter().map(long).fold(0.0, f64::max);
        let known = |what: &str| self.shapes[shape].known.get(what).copied();
        let gap = known("sibSp").or(known("sp")).unwrap_or(0.0);
        let chord = 2.0 * (step.to_radians() / 2.0).sin().abs();
        let mut radius = if count > 1 && chord > 0.001 { (large + gap) / chord } else { 0.0 };
        if let Some(across) = known("diam").filter(|across| turned && count == 2 && *across > 0.0) {
            radius = across / 2.0;
        }
        if let Some(centre) = centre {
            let (w, h) = self.shapes[centre].size();
            radius = radius.max((w.max(h) + large) / 2.0 + known("sp").unwrap_or(0.0));
        }
        let place = |nth: f64| {
            let angle = (start + step * nth).to_radians();
            (radius * angle.sin(), -radius * angle.cos())
        };
        let mut all: Vec<OnRing> =
            items.iter().enumerate().map(|(nth, item)| (*item, place(nth as f64), sizes[nth])).collect();
        all.extend(centre.map(|centre| (centre, (0.0, 0.0), self.shapes[centre].size())));
        let edge = |of: fn(&OnRing) -> f64, pick: fn(f64, f64) -> f64| all.iter().map(of).reduce(pick).unwrap_or(0.0);
        let (left, right) =
            (edge(|(_, at, s)| at.0 - s.0 / 2.0, f64::min), edge(|(_, at, s)| at.0 + s.0 / 2.0, f64::max));
        let (top, bottom) =
            (edge(|(_, at, s)| at.1 - s.1 / 2.0, f64::min), edge(|(_, at, s)| at.1 + s.1 / 2.0, f64::max));
        if right <= left || bottom <= top {
            return false;
        }
        let part = (whole_w / (right - left)).min(whole_h / (bottom - top));
        let (from_x, from_y) = ((whole_w - (right - left) * part) / 2.0, (whole_h - (bottom - top) * part) / 2.0);
        for (item, at, (w, h)) in all {
            if !self.resized(item, w * part, h * part, depth) {
                return false;
            }
            let its = &mut self.shapes[item];
            its.x = from_x + (at.0 - w / 2.0 - left) * part;
            its.y = from_y + (at.1 - h / 2.0 - top) * part;
        }
        if turned {
            for (nth, item) in items.iter().enumerate() {
                self.shapes[*item].turn = (start + step * nth as f64).rem_euclid(360.0);
            }
        }
        let mut ends = Vec::new();
        for (nth, joint) in joints.iter().enumerate() {
            let (w, h) = self.shapes[*joint].size();
            let part = if nth < count { part } else { 0.0 };
            self.resize(*joint, w * part, h * part);
            let next = items[(nth + 1) % count];
            ends.push((self.end_of(*joint, "srcNode", items[nth % count]), self.end_of(*joint, "dstNode", next)));
        }
        ends.truncate(count);
        // All as long as the shortest, where the layout says so.
        let alike = self.shapes[shape].rules.iter().any(|rule| rule.what == "connDist" && rule.how == "equ");
        let shortest = ends.iter().map(|(from, to)| self.between(*from, *to).1).fold(f64::MAX, f64::min);
        let most = if alike { shortest } else { f64::MAX };
        joints.iter().zip(ends).all(|(joint, (from, to))| self.join(*joint, from, to, most))
    }

    /// Where the room between two shapes begins, on the way from the first one's middle, and how long it
    /// is. Each is given by its middle and size.
    fn between(&self, from: (f64, f64, f64, f64), to: (f64, f64, f64, f64)) -> (f64, f64) {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let far = dx.hypot(dy).max(1e-9);
        self.looks_at(self.shapes.len());
        let round = self.shapes.iter().any(|shape| shape.form.and_then(|f| f.attribute("type")) == Some("ellipse"));
        let reach = |(_, _, w, h): (f64, f64, f64, f64)| {
            let (across, down) = ((dx / far).abs(), (dy / far).abs());
            let to_side = |half: f64, part: f64| if part > 1e-6 { half / part } else { f64::MAX };
            if round { w.min(h) / 2.0 } else { to_side(w / 2.0, across).min(to_side(h / 2.0, down)) }
        };
        (reach(from), (far - reach(to) - reach(from)).max(0.0))
    }

    /// Puts an arrow between two shapes, each given by its middle and size, over `most` of the room there.
    fn join(&mut self, joint: usize, from: (f64, f64, f64, f64), to: (f64, f64, f64, f64), most: f64) -> bool {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let far = dx.hypot(dy);
        if far <= 0.0 {
            return false;
        }
        let (begin, whole) = self.between(from, to);
        let free = whole.min(most);
        let begin = begin + (whole - free) / 2.0;
        self.shapes[joint].known.insert("connDist", free);
        if !self.points.goes_on(self.shapes[joint].rules.len()) {
            return false;
        }
        self.follow(joint, false);
        let known = |what: &str| self.shapes[joint].known.get(what).copied();
        let part_of_width = self.shapes[joint].rules.iter().find(|rule| rule.what == "h" && rule.of == "w");
        let (w, h) = self.shapes[joint].size();
        let high = part_of_width.map_or(h, |rule| w * rule.part);
        let (begins, ends) = (known("begPad"), known("endPad"));
        let long = match (begins, ends) {
            (None, None) => w.min(free * 0.8),
            _ => free - begins.unwrap_or(0.0) - ends.unwrap_or(0.0),
        };
        let long = long.max(0.0);
        let middle = begin + begins.unwrap_or((free - long) / 2.0) + long / 2.0;
        let (x, y) = (from.0 + dx / far * middle, from.1 + dy / far * middle);
        self.resize(joint, long, high);
        for inner in self.all_in(joint) {
            self.resize(inner, 0.0, 0.0);
        }
        let its = &mut self.shapes[joint];
        (its.x, its.y, its.turn) = (x - long / 2.0, y - high / 2.0, dy.atan2(dx).to_degrees());
        true
    }

    /// Lays the whole out in a frame of this size, with the letters as large as they may be now.
    fn whole(&mut self, root: usize, (w, h): (f64, f64)) -> bool {
        self.looks_at(self.shapes.len());
        for shape in &mut self.shapes {
            shape.known.clear();
            (shape.x, shape.y, shape.turn, shape.loose) = (0.0, 0.0, 0.0, (false, false));
        }
        self.resize(root, w, h);
        if !self.place(root, 0) {
            return false;
        }
        // (The whole may have kept its own form in the frame.)
        let (own_w, own_h) = self.shapes[root].size();
        if self.shapes[root].params.contains_key("ar") {
            (self.shapes[root].x, self.shapes[root].y) = ((w - own_w) / 2.0, (h - own_h) / 2.0);
        }
        for shape in &mut self.shapes {
            let (w, h) = shape.size();
            (shape.x, shape.y) = (shape.x + shape.moved.0 * w, shape.y + shape.moved.1 * h);
        }
        // From places in the shape around to places in the frame. (One is read after the one it is in.)
        for at in 0..self.shapes.len() {
            let (x, y) = (self.shapes[at].x, self.shapes[at].y);
            for kid in self.shapes[at].kids.clone() {
                self.shapes[kid].x += x;
                self.shapes[kid].y += y;
            }
        }
        self.draw_lines();
        let sound = |shape: &Shape| {
            let (w, h) = shape.size();
            [shape.x, shape.y, w, h, shape.turn].iter().all(|n| n.is_finite() && n.abs() < 1e6)
        };
        self.shapes.iter().all(sound)
    }

    /// How large its letters are, and what the ones under its first are against them.
    fn letters(&self, shape: usize) -> (f64, f64) {
        let first = self.known(shape, "primFontSz").unwrap_or(LARGEST);
        (first, self.known(shape, "secFontSz").unwrap_or(first * 0.78).min(first) / first.max(1.0))
    }

    /// The margins of its words, in points: left, top, right, bottom.
    fn margins(&self, shape: usize) -> [f64; 4] {
        let (size, _) = self.letters(shape);
        let of = |what: &str, usual: f64| self.shapes[shape].known.get(what).copied().unwrap_or(size * usual);
        [of("lMarg", 0.56), of("tMarg", 0.32), of("rMarg", 0.56), of("bMarg", 0.32)].map(|m| m.clamp(0.0, 1e4))
    }
}

/// How far the layout turns a form, in degrees.
fn tilt_of(form: Option<Node>) -> f64 {
    form.and_then(|form| num(form, "rot")).unwrap_or(0.0).rem_euclid(360.0)
}

/// The part of a form its words may stand in.
fn room_in(form: &str, tilt: f64, [x, y, w, h]: [f64; 4]) -> [f64; 4] {
    let short = w.min(h);
    let (dx, dy) = match form {
        "ellipse" => (w * 0.1464, h * 0.1464),
        // (Its point, and as much above and below its shaft.)
        "rightArrow" => return [x, y + h / 4.0, (w - short / 4.0).max(0.0), h / 2.0],
        // (A quarter of a circle, whose middle is at one of the corners.)
        "pieWedge" => {
            let (more_x, more_y) = (w * 0.2929, h * 0.2929);
            let left = if (45.0..225.0).contains(&tilt) { x } else { x + more_x };
            let top = if (135.0..315.0).contains(&tilt) { y } else { y + more_y };
            return [left, top, w - more_x, h - more_y];
        }
        // (Its shaft, and as far into its point.)
        "downArrow" => return [x + w / 4.0, y, w / 2.0, (h - short / 4.0).max(0.0)],
        "pentagon" => return [x + w * 0.19, y + h * 0.24, w * 0.62, h * 0.76],
        "chevron" => ((h / 2.0).min(w * 0.4), 0.0),
        "roundRect" => (short * 0.0488, short * 0.0488),
        _ => (0.0, 0.0),
    };
    [x + dx, y + dy, w - 2.0 * dx, h - 2.0 * dy]
}

/// Writes an element as it is, but for the names of its namespaces.
fn copy(node: Node, without: &[&str], out: &mut String) {
    let escaped = |text: &str| {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\n', "&#10;")
    };
    if node.is_text() {
        *out += &escaped(node.text().unwrap_or(""));
    }
    if !node.is_element() {
        return;
    }
    let name = node.tag_name().name();
    *out += &format!("<{name}");
    for attribute in node.attributes().filter(|a| !without.contains(&a.name())) {
        let linked = matches!(attribute.namespace(), Some(R_NS | R_NS_STRICT));
        if linked || attribute.namespace().is_none() {
            let before = if linked { "r:" } else { "" };
            *out += &format!(" {before}{}=\"{}\"", attribute.name(), escaped(attribute.value()));
        }
    }
    *out += ">";
    node.children().filter(|n| !is(*n, "extLst")).for_each(|inner| copy(inner, without, out));
    *out += &format!("</{name}>");
}

/// The parts of the file a diagram is written in, but for its drawing.
pub(in crate::pptx) struct DiagramParts<'a> {
    pub(in crate::pptx) data: &'a Document<'a>,
    pub(in crate::pptx) layout: &'a Document<'a>,
    pub(in crate::pptx) colours: Option<&'a Document<'a>>,
    pub(in crate::pptx) style: Option<&'a Document<'a>>,
}

/// The layouts whose pictures were set beside PowerPoint's own and are right.
const PROVEN: [&str; 8] =
    ["default", "orgChart1", "hierarchy4", "vProcess5", "hProcess9", "vList5", "hList3", "radial3"];
/// How much of the room the layout leaves between rows is there when what is in them keeps its form. The
/// layout doesn't say so: it is between what PowerPoint's own pictures of two such layouts show (0.55 of
/// it in PictureStrips and 0.77 in bList2), and in both of them the room beside each other is all there.
const BETWEEN_ROWS: f64 = 0.66;

#[cfg(test)]
thread_local! {
    /// How many shapes were looked at in walks through them, for the tests that count work.
    pub(super) static LOOKED_AT: Cell<usize> = const { Cell::new(0) };
    /// How many rules, and what else a layout says of its shapes, were copied for them.
    pub(super) static HELD: Cell<usize> = const { Cell::new(0) };
}

/// The letters of what is laid out (of a first line; those under it are smaller) are at least this large, in points, but for those somebody gave a
/// smaller size: the boxes show them larger. (A tree may have letters down to the smallest: in boxes
/// nobody sees who is under whom.)
const LARGE_ENOUGH: f64 = 10.0;
/// And at least this large in one that isn't marked.
const EASY_ENOUGH: f64 = 12.0;
/// How the name of a shape begins in what is written, its number behind it: one with words of its own,
/// and one without.
pub(in crate::pptx) const WORDED: &str = "worded ";
pub(in crate::pptx) const PLAIN: &str = "plain ";

/// The size words are measured at first.
const MEASURED_AT: f64 = 20.0;

impl SlideCx<'_, '_> {
    /// A diagram laid out in a frame of this size (in EMU), as the drawing the file could have held; and
    /// whether its layout is one that comes out right. `None` where we can't follow it.
    pub(in crate::pptx) fn diagram_laid_out(
        &mut self,
        of: &DiagramParts,
        parts: &Parts,
        frame: (f64, f64),
    ) -> Option<(String, bool)> {
        let (steps, counts) = (Cell::new(0), self.reader.counts);
        let before = counts.now.get().laid_out;
        let most = counts.most.laid_out.saturating_sub(before).min(MOST_STEPS);
        // (One that used up its steps may have been left half done.)
        let drawing = self.laid_out_within(of, parts, frame, &steps, most);
        let drawing = drawing.filter(|_| steps.get() < most && counts.halted.get().is_none());
        counts.now.set(Amounts { laid_out: before.saturating_add(steps.get()), ..counts.now.get() });
        drawing
    }

    /// The same, in at most so many steps, which it counts.
    fn laid_out_within(
        &mut self,
        of: &DiagramParts,
        parts: &Parts,
        (wide, high): (f64, f64),
        steps: &Cell<usize>,
        most: usize,
    ) -> Option<(String, bool)> {
        let definition = of.layout.root_element();
        let name = definition.attribute("uniqueId").and_then(|id| id.rsplit('/').next()).unwrap_or("");
        let proven = PROVEN.contains(&name.split('#').next().unwrap_or(""));
        let points = Points::read(of.data, steps, most, self.reader.counts)?;
        // (Which way it goes the layout asks itself. Lines that begin on the right we don't place.)
        if of.data.descendants().any(|n| is(n, "pPr") && flag(n, "rtl") == Some(true)) {
            return None;
        }
        let backwards = of.data.descendants().any(|n| is(n, "dir") && n.attribute("val") == Some("rev"));
        let inner: HashSet<usize> = points.inside.values().flatten().copied().collect();
        let mut tops = (0..points.all.len()).filter(|at| points.all[*at].kind == Kind::Shape && !inner.contains(at));
        let (top, None) = (tops.next()?, tops.next()) else {
            return None;
        };
        let node = child(definition, "layoutNode")?;
        let long = |n: Node| {
            n.attributes().len() > MOST_ATTRIBUTES || n.attributes().any(|a| a.value().len() > LONGEST_ATTRIBUTE)
        };
        if node.descendants().any(long) {
            return None;
        }
        let loops =
            node.descendants().filter(|n| is(*n, "forEach")).filter_map(|n| Some((n.attribute("name")?, n))).collect();
        let mut layout = Layout { points, shapes: vec![], around: HashMap::new(), loops };
        let root = layout.shape(top, node, 0);
        let root = root?;
        // Every point with words has a shape that shows them.
        let shown: HashSet<usize> = layout
            .shapes
            .iter()
            .filter(|shape| shape.way == Way::Words)
            .flat_map(|shape| layout.points.shows.get(&shape.point).into_iter().flatten())
            .copied()
            .collect();
        let all = &layout.points.all;
        if (0..all.len()).any(|at| all[at].words.is_some() && !shown.contains(&at)) {
            return None;
        }
        // (Which column is the first of a tree's two we know only from left to right.)
        if backwards && layout.shapes.iter().any(|shape| shape.params.contains_key("secLinDir")) {
            return None;
        }
        let frame = (wide / MM, high / MM);
        let mut done = false;
        for round in 0..MOST_ROUNDS {
            if !layout.whole(root, frame) {
                return None;
            }
            if round == 0 {
                for at in 0..layout.shapes.len() {
                    let long = layout.long(at)?;
                    if !self.reader.counts.may_write(long) {
                        return None;
                    }
                    let body = layout.body(at, MEASURED_AT, [0.0; 4]);
                    let Some(body) = body else { continue };
                    let written = format!("<sp>{body}</sp>");
                    let read = parse(&written)?;
                    layout.shapes[at].words = self
                        .text(&[read.root_element()], None, parts, SlideRect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 })
                        .map(|words| words.object);
                }
            }
            if self.words_fit(&mut layout, frame)? {
                done = true;
                break;
            }
        }
        let worded = layout.shapes.iter().enumerate().filter(|(_, shape)| shape.words.is_some());
        let smallest = worded.clone().map(|(at, _)| layout.letters(at).0).fold(LARGEST, f64::min);
        let tree = layout.shapes.iter().any(|shape| matches!(shape.way, Way::Root | Way::Under));
        if !done || smallest < if tree { SMALLEST } else { LARGE_ENOUGH } {
            return None;
        }
        // (One moved by hand may have gone where we can't tell it to be right.)
        let moved_out = layout.shapes.iter().any(|shape| {
            let (w, h) = shape.size();
            let out = |at: f64, long: f64, whole: f64| at < -whole * 0.1 || at + long > whole * 1.1;
            shape.moved != (0.0, 0.0) && (out(shape.x, w, frame.0) || out(shape.y, h, frame.1))
        });
        if moved_out {
            return None;
        }
        // Words that turn with their form are left to the boxes.
        let turned = |shape: &Shape| {
            let turned = tilt_of(shape.form) != 0.0;
            if turned && shape.turn != 0.0 {
                return true;
            }
            shape.words.is_some() && turned && matches!(shape.params.get("autoTxRot"), Some(&"none" | &"grav"))
        };
        if layout.shapes.iter().any(turned) {
            return None;
        }
        if layout.covers_words() {
            return None;
        }
        // What has words is in the frame, stands upright, and not over other words.
        let boxes: Vec<[f64; 4]> = worded
            .map(|(_, shape)| {
                let (w, h) = shape.size();
                let form = shape.form.and_then(|form| form.attribute("type")).unwrap_or("");
                let room = room_in(form, tilt_of(shape.form), [shape.x, shape.y, w, h]);
                let (room, turn) = shape.words_stand(room);
                // (What leans has at least the largest square there is in it, whichever way it leans.)
                let [x, y, wide, high] = room;
                let short = wide.min(high) / 2f64.sqrt();
                let leans = (shape.turn + turn) % 90.0 != 0.0;
                if leans { [x + (wide - short) / 2.0, y + (high - short) / 2.0, short, short] } else { room }
            })
            .collect();
        let inside = |[x, y, w, h]: &[f64; 4]| {
            let (more_x, more_y) = (frame.0 * 0.02, frame.1 * 0.02);
            *w > 1.0
                && *h > 1.0
                && *x >= -more_x
                && *y >= -more_y
                && x + w <= frame.0 + more_x
                && y + h <= frame.1 + more_y
        };
        let over = |a: &[f64; 4], b: &[f64; 4]| {
            let shared = |at: usize| (a[at] + a[at + 2]).min(b[at] + b[at + 2]) - a[at].max(b[at]);
            shared(0) > a[2].min(b[2]) * 0.35 && shared(1) > a[3].min(b[3]) * 0.35
        };
        let clash = |(nth, a): (usize, &[f64; 4])| boxes[..nth].iter().any(|b| over(a, b));
        if boxes.is_empty() || !boxes.iter().all(inside) || (!proven && boxes.iter().enumerate().any(clash)) {
            return None;
        }
        // (Points under points under a point: we don't draw each further in.)
        let proven = proven && !backwards && !layout.has_deep_lists() && smallest >= EASY_ENOUGH;
        Some((self.drawing_of(&layout, of)?, proven))
    }

    /// Whether the words of all shapes fit theirs. If not, those that don't are made smaller, or their
    /// shape higher, for the next round.
    fn words_fit(&self, layout: &mut Layout, frame: (f64, f64)) -> Option<bool> {
        let units = |mm: f64| self.geometry.units(mm * MM);
        let (mut smaller, mut higher) = (Vec::new(), Vec::new());
        // (The margins get smaller with the letters: not all of it is taken at once.)
        let step = |share: f32| f64::from(share).sqrt().clamp(0.8, 0.985);
        for at in 0..layout.shapes.len() {
            // (Letters somebody gave a size keep it, and only make their shape higher.)
            let given = layout.shapes[at].given;
            if given && !layout.shapes[at].grows() {
                continue;
            }
            let Some(mut object) = layout.shapes[at].words.clone() else { continue };
            let (size, _) = layout.letters(at);
            let (w, h) = layout.shapes[at].size();
            let form = layout.shapes[at].form.and_then(|form| form.attribute("type")).unwrap_or("");
            let ([.., w_in, h_in], _) = layout.shapes[at].words_stand(room_in(form, 0.0, [0.0, 0.0, w, h]));
            if !given {
                tables::resize_words(&mut object, (size / MEASURED_AT) as f32);
            }
            object.frame = Some(SlideRect { x: 0.0, y: 0.0, w: units(w_in).max(1.0), h: units(h_in).max(1.0) });
            if let ObjectKind::Text { style, .. } = &mut object.kind {
                style.margins = Some(layout.margins(at).map(|margin| self.geometry.points(margin)));
            }
            if layout.shapes[at].grows() {
                let share = self.reader.share_that_fits_across(&object)?;
                if share < 0.99 && !given {
                    smaller.push((at, size * step(share)));
                    continue;
                }
                let need = f64::from(self.reader.height_of(&object)?) / f64::from(units(1.0));
                if need > h * 1.002 {
                    higher.push((layout.shapes[at].name, need));
                }
            } else {
                match self.reader.share_that_fits(&object, 0.3)? {
                    Some(share) if share > 0.99 => {}
                    share => smaller.push((at, size * step(share.unwrap_or(0.3)))),
                }
            }
        }
        if smaller.is_empty() && higher.is_empty() {
            let ends = layout.shapes.iter().map(|shape| shape.y + shape.size().1).fold(0.0, f64::max);
            let starts = layout.shapes.iter().map(|shape| shape.y).fold(0.0, f64::min);
            if ends - starts <= frame.1 * 1.01 || !layout.shapes.iter().any(Shape::grows) {
                return Some(true);
            }
            // All of it is too high: it is as high as its letters are large.
            for at in 0..layout.shapes.len() {
                let size = layout.letters(at).0;
                if layout.shapes[at].words.is_some() {
                    smaller.push((at, size * 0.94));
                }
            }
        }
        if smaller.is_empty() {
            for (name, need) in higher {
                let same = layout.shapes.iter_mut().filter(|shape| shape.name == name);
                same.for_each(|shape| shape.need = shape.need.max(need));
            }
            return Some(false);
        }
        for (at, size) in smaller {
            if size < SMALLEST {
                return None;
            }
            let alike = layout.shapes[at].alike;
            let same = layout.shapes.iter_mut().filter(|shape| shape.alike == alike);
            same.for_each(|shape| shape.most = shape.most.min(size));
        }
        layout.shapes.iter_mut().for_each(|shape| shape.need = 0.0);
        Some(false)
    }

    /// The shapes laid out, written as a diagram's drawing is. `None` when that is more than a deck may hold.
    fn drawing_of(&self, layout: &Layout, of: &DiagramParts) -> Option<String> {
        let given = PartColours::read(of.colours, &self.colours());
        let read = |style: Node| {
            let idx = ["lnRef", "fillRef", "effectRef", "fontRef"].map(|name| {
                let found = child(style, name)?.attribute("idx")?;
                Some(found.chars().take(16).filter(char::is_ascii_alphanumeric).collect::<String>())
            });
            (idx, child(style, "fontRef").and_then(|font| self.colours().inside(font)))
        };
        let styles: HashMap<&str, ([Option<String>; 4], Option<Rgba>)> = of
            .style
            .into_iter()
            .flat_map(|style| children(style.root_element(), "styleLbl"))
            .filter_map(|part| Some((part.attribute("name")?, read(child(part, "style")?))))
            .collect();
        let mut out = format!("<drawing xmlns:r=\"{R_NS}\"><spTree>");
        for at in layout.as_drawn() {
            let shape = &layout.shapes[at];
            let line = (!shape.line.is_empty()).then(|| {
                let [xs, ys] = [|p: &(f64, f64)| p.0, |p: &(f64, f64)| p.1].map(|of| shape.line.iter().map(of));
                let (left, top) = (xs.clone().fold(f64::MAX, f64::min), ys.clone().fold(f64::MAX, f64::min));
                [left, top, xs.fold(f64::MIN, f64::max) - left, ys.fold(f64::MIN, f64::max) - top]
            });
            let place = line.unwrap_or([shape.x, shape.y, shape.size().0, shape.size().1]);
            let [_, _, w, h] = place;
            let form = shape.form.and_then(|form| form.attribute("type")).unwrap_or("");
            let hidden = shape.form.and_then(|form| flag(form, "hideGeom")) == Some(true);
            let drawn = !form.is_empty() && form != "none" && !hidden && (line.is_some() || w > 0.0 && h > 0.0);
            let (size, _) = layout.letters(at);
            let point = layout.points.all[shape.point].node;
            let own = child(point, "spPr");
            let long = layout.long(at)?.saturating_add(own.map_or(0, written));
            if !self.reader.counts.may_write(long) {
                return None;
            }
            let body = shape.words.as_ref().and_then(|_| layout.body(at, size, layout.margins(at)));
            if !drawn && body.is_none() {
                continue;
            }
            let set = layout.points.all[shape.point].set;
            let part = set.and_then(|set| set.attribute("presStyleLbl")).unwrap_or("node1");
            let count = |name| set.and_then(|set| num(set, name)).unwrap_or(0.0).max(0.0) as usize;
            let (nth, all) = (count("presStyleIdx"), count("presStyleCnt"));
            let xfrm = |[x, y, w, h]: [f64; 4], turn: f64| {
                let [x, y, w, h] = [x, y, w, h].map(|n| (n * MM).round());
                let turn = (turn * 60_000.0).round();
                format!(" rot=\"{turn}\"><off x=\"{x}\" y=\"{y}\"/><ext cx=\"{w}\" cy=\"{h}\"/>")
            };
            // (A form turned by a quarter stands in the same place, its sides the other way round.)
            let tilt = tilt_of(shape.form);
            let on_side = (tilt - 90.0).abs() < 0.1 || (tilt - 270.0).abs() < 0.1;
            let stands = if on_side { [place[0] + (w - h) / 2.0, place[1] + (h - w) / 2.0, h, w] } else { place };
            let name = match (drawn, &body) {
                (true, Some(_)) => format!("{WORDED}{at}"),
                (true, None) => format!("{PLAIN}{at}"),
                _ => String::new(),
            };
            out += &format!(
                "<sp><nvSpPr><cNvPr id=\"0\" name=\"{name}\"/><cNvSpPr/></nvSpPr><spPr><xfrm{}</xfrm>",
                xfrm(stands, shape.turn + tilt)
            );
            if !drawn {
                out += "<noFill/><ln><noFill/></ln>";
            } else if let Some(own) = own {
                own.children().filter(|n| n.is_element() && !is(*n, "xfrm")).for_each(|n| copy(n, &[], &mut out));
            }
            if line.is_some() {
                let at = |(x, y): &(f64, f64)| {
                    let (x, y) = (((x - place[0]) * MM).round(), ((y - place[1]) * MM).round());
                    format!("<pt x=\"{x}\" y=\"{y}\"/>")
                };
                let points: Vec<String> = shape.line.iter().map(at).collect();
                out += "<custGeom><avLst/><pathLst><path fill=\"none\">";
                out += &format!("<moveTo>{}</moveTo>", points[0]);
                points[1..].iter().for_each(|point| out += &format!("<lnTo>{point}</lnTo>"));
                out += "</path></pathLst></custGeom>";
            } else if own.is_none_or(|own| child(own, "prstGeom").or_else(|| child(own, "custGeom")).is_none())
                || !drawn
            {
                let form = match form {
                    "conn" => match (shape.params.get("begSty"), shape.params.get("endSty")) {
                        (Some(&"arr"), Some(&"noArr")) => "leftArrow",
                        (Some(&"arr"), _) => "leftRightArrow",
                        _ => "rightArrow",
                    },
                    "" | "none" => "rect",
                    form => form,
                };
                let form: String = form.chars().filter(char::is_ascii_alphanumeric).collect();
                out += &format!("<prstGeom prst=\"{form}\"><avLst>");
                let adjusted = shape.form.and_then(|form| child(form, "adjLst"));
                let adjusted: Vec<Node> =
                    adjusted.into_iter().flat_map(|list| children(list, "adj")).take(16).collect();
                if shape.way == Way::Joint {
                    out += "<gd name=\"adj1\" fmla=\"val 60000\"/><gd name=\"adj2\" fmla=\"val 50000\"/>";
                }
                if let Some(slant) = shape.slant {
                    out += &format!("<gd name=\"adj\" fmla=\"val {}\"/>", (slant * 100_000.0).round());
                }
                for adjust in &adjusted {
                    let (Some(nth), Some(value)) = (num(*adjust, "idx"), num(*adjust, "val")) else { continue };
                    let nth = if form == "roundRect" { String::new() } else { format!("{nth}") };
                    out += &format!("<gd name=\"adj{nth}\" fmla=\"val {}\"/>", (value * 100_000.0).round());
                }
                out += "</avLst></prstGeom>";
            }
            out += "</spPr>";
            let style = styles.get(part);
            let idx = |nth: usize, usual: &str| {
                style.and_then(|(idx, _)| idx[nth].clone()).unwrap_or_else(|| usual.to_owned())
            };
            let colour = |colour: Option<Rgba>| {
                colour.map_or(String::new(), |c| {
                    let clear = f64::from(c.a) / 255.0 * 100_000.0;
                    format!("<srgbClr val=\"{:02X}{:02X}{:02X}\"><alpha val=\"{clear:.0}\"/></srgbClr>", c.r, c.g, c.b)
                })
            };
            // (A part the colours don't name has those of the usual shape.)
            let theirs = |of: &dyn Fn(&str) -> Option<Rgba>| {
                of(part).or_else(|| of("node1")).or_else(|| self.theme.colors.get("accent1").copied())
            };
            let line_colour = theirs(&|part| given.line(part, nth, all));
            let fill_colour = theirs(&|part| given.fill(part, nth, all));
            let its_words = given.words(part, nth, all).or_else(|| style.and_then(|(_, letters)| *letters));
            if drawn {
                out += &format!(
                    "<style><lnRef idx=\"{}\">{}</lnRef><fillRef idx=\"{}\">{}</fillRef><effectRef idx=\"{}\">{}</effectRef>",
                    idx(0, if line.is_some() { "1" } else { "0" }),
                    colour(line_colour),
                    idx(1, "1"),
                    colour(fill_colour),
                    idx(2, "0"),
                    colour(fill_colour),
                );
            } else {
                out += "<style>";
            }
            out += &format!("<fontRef idx=\"{}\">{}</fontRef></style>", idx(3, "minor"), colour(its_words));
            if let Some(body) = body {
                out += &body;
                let (stand, turn) = shape.words_stand(room_in(form, tilt, place));
                out += &format!("<txXfrm{}</txXfrm>", xfrm(stand, turn - tilt));
            }
            out += "</sp>";
        }
        Some(out + "</spTree></drawing>")
    }
}

/// The room before a line with a dot of this depth, by the size of its letters.
fn hang(size: f64, depth: usize) -> String {
    let step = match size {
        size if size < 10.0 => 57_150,
        size if size < 15.0 => 114_300,
        size if size < 20.0 => 171_450,
        size if size < 28.0 => 228_600,
        _ => 285_750,
    };
    format!(" lvl=\"{}\" marL=\"{}\" indent=\"-{step}\"", depth.min(9) - 1, step * depth.min(9))
}

/// How many bytes an element may have, at the most, when [`copy`] and [`Layout::body`] write it.
fn written(node: Node) -> usize {
    let escaped = |text: &str| -> usize {
        let long = |byte: u8| match byte {
            b'"' => 6,
            b'&' | b'\n' => 5,
            b'<' | b'>' => 4,
            _ => 1,
        };
        text.bytes().map(long).sum()
    };
    let one = |n: Node| {
        if n.is_text() {
            return escaped(n.text().unwrap_or(""));
        }
        let name = n.tag_name().name();
        // (A paragraph and a run get looks they don't have in the file.)
        let more = match name {
            "p" => 500,
            "r" | "br" | "fld" => 400,
            _ => 0,
        };
        let attributes = n.attributes().map(|a| a.name().len() + 6 + escaped(a.value()));
        more + 2 * name.len() + 5 + attributes.sum::<usize>()
    };
    node.descendants().map(one).fold(0, usize::saturating_add)
}

/// Whether there are words in this part.
fn has_letters(node: Node) -> bool {
    node.descendants().any(|n| is(n, "t") && n.text().is_some_and(|text| !text.trim().is_empty()))
}

impl Layout<'_> {
    /// Whether somebody gave the letters of this point a size.
    fn sized(&self, point: usize) -> bool {
        self.points.all[point].sized
    }

    /// How many bytes the words of a shape may be when they are written. `None` when there may be no more
    /// steps.
    fn long(&self, shape: usize) -> Option<usize> {
        let shown = self.points.shows.get(&self.shapes[shape].point).map_or(&[][..], Vec::as_slice);
        let long = shown.iter().map(|at| self.points.all[*at].long).fold(400, usize::saturating_add);
        self.points.goes_on(shown.len()).then_some(long)
    }

    /// Whether somebody gave the letters of the shape of this point a size.
    fn given(&self, point: usize) -> bool {
        self.sized(point) || self.points.shows.get(&point).is_some_and(|shown| shown.iter().any(|at| self.sized(*at)))
    }

    /// Whether one shape's words are a list with more than one depth.
    fn has_deep_lists(&self) -> bool {
        self.shapes.iter().filter(|shape| shape.words.is_some()).any(|shape| {
            let shown = self.points.shows.get(&shape.point).into_iter().flatten();
            let worded = |at: &&usize| self.points.all[**at].words.is_some();
            let mut depths: Vec<usize> = shown.filter(worded).map(|at| self.points.depth(*at)).collect();
            depths.sort_unstable();
            depths.dedup();
            depths.len() > 2
        })
    }

    /// The words of a shape as they are written in a drawing, at this size and with these margins, both
    /// in points. `None` when it has none.
    fn body(&self, shape: usize, size: f64, margins: [f64; 4]) -> Option<String> {
        let it = &self.shapes[shape];
        let shown = self.points.shows.get(&it.point).filter(|_| it.way == Way::Words)?;
        let shown: Vec<usize> = shown.iter().copied().filter(|at| self.points.all[*at].kind != Kind::Shape).collect();
        let words = |at: &usize| self.points.all[*at].words;
        if !shown.iter().any(|at| words(at).is_some()) {
            return None;
        }
        let param = |name: &str| it.params.get(name).copied();
        let bullets_from = param("stBulletLvl").and_then(|n| n.parse::<usize>().ok()).unwrap_or(2);
        let top = shown.iter().map(|at| self.points.depth(*at)).min().unwrap_or(0);
        let level = |at: usize| self.points.depth(at) - top + 1;
        let dotted = shown.iter().any(|at| words(at).is_some() && bullets_from > 0 && level(*at) >= bullets_from);
        let side = match (dotted, param("shpTxLTRAlignCh"), param("parTxLTRAlign")) {
            (true, Some(side), _) | (false, _, Some(side)) => side,
            (true, ..) => "l",
            _ => "ctr",
        };
        let side = if matches!(side, "l" | "r" | "ctr") { side } else { "ctr" };
        let anchor = match param(if dotted { "txAnchorVertCh" } else { "txAnchorVert" }).or(param("txAnchorVert")) {
            Some("t") => "t",
            Some("b") => "b",
            Some("mid") => "ctr",
            _ if dotted => "t",
            _ => "ctr",
        };
        let [left, above, right, below] = margins.map(|margin| (margin * EMU_PER_POINT).round());
        let mut out = format!(
            "<txBody><bodyPr lIns=\"{left}\" tIns=\"{above}\" rIns=\"{right}\" bIns=\"{below}\" anchor=\"{anchor}\"><normAutofit/></bodyPr>"
        );
        let (_, second) = self.letters(shape);
        for at in shown {
            let Some(words) = words(&at) else { continue };
            let level = level(at);
            let given = self.sized(it.point) || self.sized(at);
            let dot = bullets_from > 0 && level >= bullets_from;
            let size = if level > 1 && level >= bullets_from.max(2) { size * second } else { size };
            let size = (size * 100.0).floor();
            for paragraph in children(words, "p") {
                let after = if dot { 15_000 } else { 35_000 };
                let hang = if dot { hang(size / 100.0, level - bullets_from + 1) } else { String::new() };
                let mark = if dot { "<buChar char=\"\u{2022}\"/>" } else { "<buNone/>" };
                out += &format!(
                    "<p><pPr{hang} algn=\"{side}\"><lnSpc><spcPct val=\"90000\"/></lnSpc><spcBef><spcPct val=\"0\"/></spcBef>\
                     <spcAft><spcPct val=\"{after}\"/></spcAft>{mark}</pPr>"
                );
                for run in paragraph.children().filter(|n| is(*n, "r") || is(*n, "br") || is(*n, "fld")) {
                    let name = run.tag_name().name();
                    let kind: String =
                        run.attribute("type").unwrap_or("").chars().filter(char::is_ascii_alphanumeric).collect();
                    out += &if kind.is_empty() { format!("<{name}>") } else { format!("<{name} type=\"{kind}\">") };
                    let look = child(run, "rPr");
                    let own = look.and_then(|look| num(look, "sz")).filter(|_| given);
                    out += &format!("<rPr sz=\"{}\"", own.unwrap_or(size));
                    let mut copied = String::new();
                    if let Some(look) = look {
                        copy(look, &["sz"], &mut copied);
                    }
                    out += copied.strip_prefix("<rPr").unwrap_or("></rPr>");
                    if let Some(text) = child(run, "t") {
                        copy(text, &[], &mut out);
                    }
                    out += &format!("</{name}>");
                }
                out += "</p>";
            }
        }
        out += "</txBody>";
        debug_assert!(self.long(shape).is_none_or(|long| out.len() <= long), "{} bytes", out.len());
        Some(out)
    }
}
